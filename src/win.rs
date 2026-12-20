// Windows integration: window/process lookup (cached), clipboard bridge, hotkey polling, single
// instance, the "bring the button back" event, the native context menu and the UIA composer tracker.
use std::ffi::{c_void, OsString};
use std::os::windows::ffi::OsStringExt;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomationElement, TreeScope_Descendants, UIA_ControlTypePropertyId, UIA_EditControlTypeId};

type HWNDRaw = isize;
type BOOL = i32;
type HANDLE = *mut c_void;
type HDC = *mut c_void;
type HLOCAL = *mut c_void;

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(hwnd: isize, attribute: u32, value: *const u32, size: u32) -> i32;
}

pub fn title_theme(hwnd: isize, dark: bool) {
    unsafe { DwmSetWindowAttribute(hwnd, 20, &(dark as u32), 4); }
}

#[link(name = "user32")]
extern "system" {
    fn SetWindowRgn(hwnd: isize, region: HANDLE, redraw: BOOL) -> i32;
    fn MonitorFromWindow(hwnd: isize, flags: u32) -> isize;
    fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> BOOL;
    fn GetForegroundWindow() -> HWNDRaw;
    fn SetForegroundWindow(hwnd: HWNDRaw) -> BOOL;
    fn BringWindowToTop(hwnd: HWNDRaw) -> BOOL;
    fn GetWindowThreadProcessId(hwnd: HWNDRaw, pid: *mut u32) -> u32;
    fn GetWindowTextW(hwnd: HWNDRaw, buf: *mut u16, max: i32) -> i32;
    fn GetWindowTextLengthW(hwnd: HWNDRaw) -> i32;
    fn IsWindowVisible(hwnd: HWNDRaw) -> BOOL;
    fn IsIconic(hwnd: HWNDRaw) -> BOOL;
    fn IsWindow(hwnd: HWNDRaw) -> BOOL;
    fn GetWindowRect(hwnd: HWNDRaw, rect: *mut Rect) -> BOOL;
    fn EnumWindows(cb: extern "system" fn(HWNDRaw, isize) -> BOOL, lparam: isize) -> BOOL;
    fn GetSystemMetrics(idx: i32) -> i32;
    fn OpenClipboard(hwnd: HWNDRaw) -> BOOL;
    fn CloseClipboard() -> BOOL;
    fn EmptyClipboard() -> BOOL;
    fn GetClipboardData(fmt: u32) -> HANDLE;
    fn SetClipboardData(fmt: u32, mem: HANDLE) -> HANDLE;
    fn GetClipboardSequenceNumber() -> u32;
    fn CountClipboardFormats() -> i32;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
    fn IsClipboardFormatAvailable(fmt: u32) -> BOOL;
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn AttachThreadInput(attach: u32, to: u32, on: BOOL) -> BOOL;
    fn GetCursorPos(pt: *mut Point) -> BOOL;
    fn GetWindowLongPtrW(hwnd: HWNDRaw, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: HWNDRaw, index: i32, value: isize) -> isize;
    fn SetWindowPos(hwnd: HWNDRaw, after: HWNDRaw, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> BOOL;
    fn GetDC(hwnd: HWNDRaw) -> HDC;
    fn SystemParametersInfoW(action: u32, param: u32, pv: *mut c_void, winini: u32) -> BOOL;
    fn ReleaseDC(hwnd: HWNDRaw, hdc: HDC) -> i32;
    fn SetProcessDPIAware() -> BOOL;
    fn MessageBoxW(hwnd: HWNDRaw, text: *const u16, caption: *const u16, ty: u32) -> i32;
    fn SetMenuInfo(menu: isize, info: *const MenuInfo) -> BOOL;
    fn CreatePopupMenu() -> isize;
    fn AppendMenuW(menu: isize, flags: u32, id: usize, data: usize) -> BOOL;
    fn TrackPopupMenu(menu: isize, flags: u32, x: i32, y: i32, reserved: i32, hwnd: HWNDRaw, rect: *const c_void) -> BOOL;
    fn DestroyMenu(menu: isize) -> BOOL;
    fn PostMessageW(hwnd: HWNDRaw, msg: u32, wparam: usize, lparam: isize) -> BOOL;
    fn RegisterClassW(wc: *const WndClassW) -> u16;
    fn CreateWindowExW(ex_style: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: HWNDRaw, menu: isize, inst: isize, param: *mut c_void) -> HWNDRaw;
    fn DefWindowProcW(hwnd: HWNDRaw, msg: u32, wparam: usize, lparam: isize) -> isize;
}

#[link(name = "ole32")]
extern "system" {
    /// Clones a clipboard handle into memory we own, so the original content survives while we
    /// temporarily put our own text on the clipboard.
    fn OleDuplicateData(hsrc: HANDLE, cfformat: u32, uiflags: u32) -> HANDLE;
}

/// GMEM_MOVEABLE: the duplicated clipboard handles must be movable to be handed to SetClipboardData.
const GMEM_MOVEABLE: u32 = 0x0002;

#[repr(C)]
struct WndClassW {
    style: u32,
    wnd_proc: Option<extern "system" fn(HWNDRaw, u32, usize, isize) -> isize>,
    cls_extra: i32,
    wnd_extra: i32,
    instance: isize,
    icon: isize,
    cursor: isize,
    background: isize,
    menu_name: *const u16,
    class_name: *const u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn OpenProcess(access: u32, inherit: BOOL, pid: u32) -> HANDLE;
    fn CloseHandle(h: HANDLE) -> BOOL;
    fn QueryFullProcessImageNameW(h: HANDLE, flags: u32, buf: *mut u16, size: *mut u32) -> BOOL;
    fn GlobalAlloc(flags: u32, bytes: usize) -> HLOCAL;
    fn GlobalLock(mem: HLOCAL) -> *mut c_void;
    fn GlobalUnlock(mem: HLOCAL) -> BOOL;
    fn GlobalFree(mem: HLOCAL) -> HLOCAL;
    fn GlobalSize(mem: HLOCAL) -> usize;
    fn CreateMutexW(attrs: *mut c_void, initial: BOOL, name: *const u16) -> HANDLE;
    fn OpenMutexW(access: u32, inherit: BOOL, name: *const u16) -> HANDLE;
    fn CreateEventW(attrs: *mut c_void, manual_reset: BOOL, initial: BOOL, name: *const u16) -> HANDLE;
    fn OpenEventW(access: u32, inherit: BOOL, name: *const u16) -> HANDLE;
    fn SetEvent(h: HANDLE) -> BOOL;
    fn WaitForSingleObject(h: HANDLE, ms: u32) -> u32;
    fn GetLastError() -> u32;
    fn Sleep(ms: u32);
}

#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(uperiod: u32) -> u32;
    fn timeEndPeriod(uperiod: u32) -> u32;
}

/// Temporarily raise the system timer resolution to 1 ms so the follow tick can run at ~120 Hz
/// while the Codex window is being dragged; always paired back to the default when movement stops.
pub fn follow_hz_precise(on: bool) {
    unsafe {
        if on {
            timeBeginPeriod(1);
        } else {
            timeEndPeriod(1);
        }
    }
}

#[link(name = "gdi32")]
extern "system" {
    fn GetDeviceCaps(hdc: HDC, index: i32) -> i32;
    fn FillRgn(hdc: HDC, region: HANDLE, brush: HANDLE) -> BOOL;
    fn CreateSolidBrush(color: u32) -> HANDLE;
    fn DeleteObject(obj: HANDLE) -> BOOL;
    fn SelectObject(hdc: HDC, obj: HANDLE) -> HANDLE;
    fn FillRect(hdc: HDC, rect: *const Rect, brush: HANDLE) -> i32;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn SetTextColor(hdc: HDC, color: u32) -> u32;
    fn DrawTextW(hdc: HDC, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
    fn CreateFontW(cy: i32, cx: i32, esc: i32, orient: i32, weight: u32, italic: u32, underline: u32, strike: u32, charset: u32, out_prec: u32, clip_prec: u32, quality: u32, pitch: u32, face: *const u16) -> HANDLE;
    fn CreateRoundRectRgn(left: i32, top: i32, right: i32, bottom: i32, ew: i32, eh: i32) -> HANDLE;

}

// Fonts live for exactly one popup, including all of its owner-draw callbacks.
struct MenuFonts {
    body: HANDLE,
    caption: HANDLE,
    icons: HANDLE,
    scale: f32,
}

impl MenuFonts {
    fn new() -> Self {
        let scale = dpi_scale();
        let font = |name: &str, size: f32| {
            let face: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe { CreateFontW(-(size * scale).round() as i32, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) }
        };
        Self { body: font("Microsoft YaHei UI", 14.0), caption: font("Microsoft YaHei UI", 12.0),
            icons: font("Segoe MDL2 Assets", 15.0), scale }
    }
}

impl Drop for MenuFonts {
    fn drop(&mut self) {
        for font in [self.body, self.caption, self.icons] {
            if !font.is_null() { unsafe { DeleteObject(font); } }
        }
    }
}

// COLORREF is 0x00BBGGRR (note the B/R swap versus RGB hex).
#[inline]
fn cref(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

#[repr(C)]
struct MenuInfo {
    size: u32,
    mask: u32,
    style: u32,
    max_height: u32,
    background: HANDLE,
    help_id: u32,
    data: usize,
}

#[repr(C)]
struct MeasureItemStruct {
    ctl_type: u32,
    ctl_id: u32,
    item_id: u32,
    item_width: u32,
    item_height: u32,
    item_data: usize,
}

#[repr(C)]
struct DrawItemStruct {
    ctl_type: u32,
    ctl_id: u32,
    item_id: u32,
    item_action: u32,
    item_state: u32,
    hwnd_item: isize,
    hdc: HDC,
    rc_item: Rect,
    item_data: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuKind {
    Title,
    Style,
    Action,
    Separator,
    Quit,
}

/// One owner-drawn menu row. Allocated on the stack scope of `show_context_menu`; the pointer is
/// passed to Windows as the menu item's `dwItemData` and comes back in measure/draw messages.
struct MenuItem<'a> {
    fonts: &'a MenuFonts,
    symbol: u16,
    text: Vec<u16>,
    kind: MenuKind,
    checked: bool,
    enabled: bool,
    colors: &'static crate::ui::theme::Palette,
}

const ODT_MENU: u32 = 1;
const ODS_SELECTED: u32 = 0x0001;
const MF_OWNERDRAW: u32 = 0x0100;
const WM_MEASUREITEM: u32 = 0x002C;
const WM_DRAWITEM: u32 = 0x002B;
const DT_VCENTER: u32 = 0x0004;
const DT_SINGLELINE: u32 = 0x0020;
const DT_NOPREFIX: u32 = 0x0800;

/// Measure an owner-drawn row. Separators are drawn as a hairline inside a normal row, so the
/// whole menu stays one continuous surface (no gaps between three "shacks").
unsafe fn measure_menu_item(mi: &mut MeasureItemStruct) {
    if mi.ctl_type != ODT_MENU || mi.item_data == 0 {
        return;
    }
    let it = &*(mi.item_data as *const MenuItem);
    let height = match it.kind {
        MenuKind::Separator => 11.0,
        MenuKind::Title => 32.0,
        _ => 35.0,
    };
    mi.item_height = (height * it.fonts.scale).round() as u32;
    mi.item_width = (188.0 * it.fonts.scale).round() as u32;
}

unsafe fn draw_menu_item(di: &DrawItemStruct) {
    if di.ctl_type != ODT_MENU || di.item_data == 0 || di.hdc.is_null() { return; }
    let it = &*(di.item_data as *const MenuItem);
    let (hdc, rc) = (di.hdc, di.rc_item);
    let selected = it.enabled && (di.item_state & ODS_SELECTED) != 0;
    let px = |v: f32| (v * it.fonts.scale).round() as i32;
    let colors = it.colors;
    let rgb = |c: egui::Color32| cref(c.r(), c.g(), c.b());
    let fill = |rect: Rect, color: egui::Color32| {
        let brush = CreateSolidBrush(rgb(color));
        FillRect(hdc, &rect, brush);
        DeleteObject(brush);
    };
    fill(rc, colors.card);
    let cy = rc.top + rc.h() / 2;
    if it.kind == MenuKind::Separator {
        fill(Rect { top: cy, bottom: cy + 1, left: rc.left + px(14.0), right: rc.right - px(14.0) }, colors.border);
        return;
    }
    if selected {
        let region = CreateRoundRectRgn(rc.left + px(5.0), rc.top + 1, rc.right - px(5.0), rc.bottom, px(12.0), px(12.0));
        let brush = CreateSolidBrush(rgb(colors.sel_bg));
        FillRgn(hdc, region, brush);
        DeleteObject(brush);
        DeleteObject(region);
    }
    let ink = match it.kind {
        MenuKind::Title => colors.hint,
        MenuKind::Quit => crate::ui::theme::mix(crate::ui::DANGER, colors.fg, 0.25),
        _ if it.checked => colors.accent,
        _ => colors.fg,
    };
    SetBkMode(hdc, 1);
    let draw = |font, text: &[u16], left: i32, color| {
        let old = SelectObject(hdc, font);
        SetTextColor(hdc, rgb(color));
        let mut bounds = Rect { left, ..rc };
        DrawTextW(hdc, text.as_ptr(), -1, &mut bounds, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        SelectObject(hdc, old);
    };
    let title = it.kind == MenuKind::Title;
    let inset = if it.symbol != 0 { 42.0 } else { 16.0 };
    draw(if title { it.fonts.caption } else { it.fonts.body }, &it.text, rc.left + px(inset), ink);
    if it.symbol != 0 {
        draw(it.fonts.icons, &[it.symbol, 0], rc.left + px(16.0), ink);
    }
    if it.checked {
        draw(it.fonts.icons, &[0xe73e, 0], rc.right - px(32.0), colors.accent);
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Rect {
    pub fn w(&self) -> i32 {
        self.right - self.left
    }
    pub fn h(&self) -> i32 {
        self.bottom - self.top
    }
}
#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn enable_dpi_awareness() {
    unsafe { SetProcessDPIAware() };
}

pub fn dpi_scale() -> f32 {
    unsafe {
        let dc = GetDC(0);
        if dc.is_null() {
            return 1.0;
        }
        let dpi = GetDeviceCaps(dc, 88); // LOGPIXELSX
        ReleaseDC(0, dc);
        if dpi >= 96 { dpi as f32 / 96.0 } else { 1.0 }
    }
}

pub fn virtual_screen() -> Rect {
    unsafe {
        let (x, y) = (GetSystemMetrics(76), GetSystemMetrics(77));
        Rect { left: x, top: y, right: x + GetSystemMetrics(78), bottom: y + GetSystemMetrics(79) }
    }
}

pub fn work_area() -> Rect {
    let mut r = Rect::default();
    let ok = unsafe { SystemParametersInfoW(0x0030, 0, &mut r as *mut Rect as *mut c_void, 0) };
    if ok != 0 && r.w() > 0 && r.h() > 0 { r } else { virtual_screen() }
}

pub fn window_rect(hwnd: isize) -> Option<Rect> {
    let mut r = Rect::default();
    (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then_some(r)
}

pub fn window_title(hwnd: isize) -> String {
    unsafe {
        let n = GetWindowTextLengthW(hwnd);
        if n <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (n + 1) as usize];
        let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), n + 1);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

// ---------------------------------------------------------------- process / window lookup
// Reuse process names across follow ticks, with expiry even on continuous cache hits.
static EXE_CACHE: Mutex<Vec<(u32, Arc<str>, Instant)>> = Mutex::new(Vec::new());
const EXE_TTL: Duration = Duration::from_secs(3);

/// Cached executable name (lowercased) for a pid, or an empty string when the process is gone.
/// Cloning an Arc<str> is a refcount bump instead of a string allocation.
pub fn process_exe(pid: u32) -> Arc<str> {
    let now = Instant::now();
    {
        let mut c = lock(&EXE_CACHE);
        if let Some((_, exe, _)) = c.iter().find(|(p, _, t)| *p == pid && now.duration_since(*t) < EXE_TTL) {
            return exe.clone();
        }
        c.retain(|(_, _, t)| now.duration_since(*t) < EXE_TTL);
        if c.len() >= 96 {
            c.remove(0);
        }
    }
    let exe: Arc<str> = unsafe {
        let h = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
        if h.is_null() {
            Arc::from("")
        } else {
            let mut buf = vec![0u16; 1024];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(h);
            if ok == 0 {
                Arc::from("")
            } else {
                let name = OsString::from_wide(&buf[..size as usize])
                    .to_string_lossy()
                    .rsplit('\\')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                Arc::from(name)
            }
        }
    };
    lock(&EXE_CACHE).push((pid, exe.clone(), now));
    exe
}

#[derive(Clone, Debug, Default)]
pub struct FgInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub exe: Arc<str>,
}

pub fn foreground_info() -> FgInfo {
    let (hwnd, pid) = foreground_hwnd();
    if hwnd == 0 {
        return FgInfo::default();
    }
    FgInfo { hwnd, pid, exe: process_exe(pid) }
}

/// Cheap foreground check for the background ticker (no process lookup).
pub fn foreground_hwnd() -> (isize, u32) {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0u32;
        if hwnd != 0 {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        (hwnd, pid)
    }
}

pub fn is_allowed(exe: &str, allowlist: &str) -> bool {
    let exe = exe.trim();
    !exe.is_empty() && allowlist.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .any(|entry| entry.eq_ignore_ascii_case(exe))
}

struct FindCtx<'a> {
    allow: &'a str,
    exclude_pid: u32,
    best: Option<(isize, Rect)>,
    best_area: i64,
}
extern "system" fn enum_find_main(hwnd: isize, lp: isize) -> BOOL {
    let ctx = unsafe { &mut *(lp as *mut FindCtx) };
    unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        // Size first: the rect read is cheap, and it lets us skip the process lookup for the
        // many small helper windows that can never win the "main window" comparison.
        let Some(r) = window_rect(hwnd) else { return 1 };
        if r.w() < 320 || r.h() < 240 {
            return 1;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == ctx.exclude_pid || !is_allowed(&process_exe(pid), ctx.allow) {
            return 1;
        }
        let area = r.w() as i64 * r.h() as i64;
        if area > ctx.best_area {
            ctx.best_area = area;
            ctx.best = Some((hwnd, r));
        }
    }
    1
}

struct MainCache {
    hwnd: isize,
    pid: u32,
    checked: Option<Instant>,
}
static MAIN_CACHE: Mutex<MainCache> = Mutex::new(MainCache { hwnd: 0, pid: 0, checked: None });

/// Largest visible, non-minimized top-level window of an allowlisted process. Cached hot path.
pub fn find_main_window(allow: &str, exclude_pid: u32) -> Option<(isize, Rect)> {
    let now = Instant::now();
    let cached = {
        let c = lock(&MAIN_CACHE);
        (c.hwnd != 0 && c.checked.map(|t| now.duration_since(t) < Duration::from_secs(2)).unwrap_or(false)).then_some((c.hwnd, c.pid))
    };
    if let Some((h, pid)) = cached {
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(h, &mut owner); }
        if owner == pid && pid != exclude_pid && is_allowed(&process_exe(pid), allow)
            && unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 }
        {
            if let Some(r) = window_rect(h).filter(|r| r.w() >= 320 && r.h() >= 240) {
                return Some((h, r));
            }
        }
    }
    let mut ctx = FindCtx { allow, exclude_pid, best: None, best_area: 0 };
    unsafe { EnumWindows(enum_find_main, &mut ctx as *mut _ as isize) };
    let (hwnd, pid) = match ctx.best {
        Some((h, _)) => {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, &mut pid) };
            (h, pid)
        }
        None => (0, 0),
    };
    *lock(&MAIN_CACHE) = MainCache { hwnd, pid, checked: Some(now) };
    ctx.best
}

/// First visible top-level window of a pid whose title starts with a prefix (finds our own viewports).
pub fn find_own_window(pid: u32, prefix: &str) -> Option<isize> {
    struct Ctx<'a> {
        pid: u32,
        prefix: &'a str,
        found: Option<isize>,
    }
    extern "system" fn cb(hwnd: isize, lp: isize) -> BOOL {
        let ctx = unsafe { &mut *(lp as *mut Ctx) };
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == ctx.pid && IsWindowVisible(hwnd) != 0 && window_title(hwnd).starts_with(ctx.prefix) {
                ctx.found = Some(hwnd);
                return 0;
            }
        }
        1
    }
    let mut ctx = Ctx { pid, prefix, found: None };
    unsafe { EnumWindows(cb, &mut ctx as *mut Ctx as isize) };
    ctx.found
}

#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

pub fn monitor_work_area(hwnd: isize) -> Rect {
    let mut info = MonitorInfo {
        size: std::mem::size_of::<MonitorInfo>() as u32,
        monitor: Rect::default(), work: Rect::default(), flags: 0,
    };
    let monitor = unsafe { MonitorFromWindow(hwnd, 2) };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 { info.work } else { work_area() }
}

/// Clip drawing and hit testing even when the compositor ignores alpha.
pub fn round_window(hwnd: isize, width: i32, height: i32, scale: f32) -> bool {
    // DWM anti-aliases the silhouette. Older Windows versions need a binary region.
    if unsafe { DwmSetWindowAttribute(hwnd, 33, &2, 4) } == 0 {
        unsafe { DwmSetWindowAttribute(hwnd, 34, &0xffff_fffe, 4); }
        return true;
    }
    let diameter = (16.0 * scale).round() as i32;
    unsafe {
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
        if region.is_null() {
            return false;
        }
        if SetWindowRgn(hwnd, region, 1) == 0 {
            DeleteObject(region);
            return false;
        }
        // Windows owns the region after a successful SetWindowRgn.
        true
    }
}

pub fn resize_overlay(hwnd: isize, width: i32, height: i32) {
    unsafe { SetWindowPos(hwnd, 0, 0, 0, width, height, 0x0002 | 0x0004 | 0x0010) };
}

pub fn move_overlay(hwnd: isize, x: i32, y: i32) {
    // The UI thread owns the animated width. Following must only change position.
    unsafe { SetWindowPos(hwnd, -1, x, y, 0, 0, 0x0001 | 0x0010 | 0x4000) };
}

pub fn apply_tool_window(hwnd: isize) {
    unsafe {
        const GWL_EXSTYLE: i32 = -20;
        const WS_EX_NOACTIVATE: isize = 0x0800_0000;
        const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
        const WS_EX_TOPMOST: isize = 0x0000_0008;
        const WS_EX_APPWINDOW: isize = 0x0004_0000;
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new = (ex | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) & !WS_EX_APPWINDOW;
        if new != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
            SetWindowPos(hwnd, -1, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0004 | 0x0010 | 0x0020);
        }
    }
}

pub fn move_window(hwnd: isize, x: i32, y: i32, w: i32, h: i32) {
    unsafe { SetWindowPos(hwnd, -1, x, y, w, h, 0x0010 | 0x0040 | 0x4000) }; // TOPMOST | NOACTIVATE | SHOWWINDOW | ASYNCWINDOWPOS
}

// ---------------------------------------------------------------- input
fn async_down(vk: i32) -> bool {
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

/// Virtual key for a configured hotkey name (0 = disabled).
pub fn hotkey_vk(name: &str) -> i32 {
    match name {
        "ctrl+shift+x" => 0x58,
        "ctrl+shift+f9" => 0x78,
        _ => 0,
    }
}

/// True while Ctrl + Shift + `vk` are all held.
pub fn hotkey_down(vk: i32) -> bool {
    vk != 0 && (async_down(0xA2) || async_down(0xA3)) && (async_down(0xA0) || async_down(0xA1)) && async_down(vk)
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = Point { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

pub fn try_set_foreground(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    unsafe {
        let fg = GetForegroundWindow();
        let cur = GetCurrentThreadId();
        let mut attached: Vec<u32> = Vec::new();
        for t in [GetWindowThreadProcessId(fg, ptr::null_mut()), GetWindowThreadProcessId(hwnd, ptr::null_mut())] {
            if t != 0 && t != cur && AttachThreadInput(cur, t, 1) != 0 {
                attached.push(t);
            }
        }
        BringWindowToTop(hwnd);
        let ok = SetForegroundWindow(hwnd) != 0;
        for t in attached {
            AttachThreadInput(cur, t, 0);
        }
        ok && GetForegroundWindow() == hwnd
    }
}

// ---------------------------------------------------------------- clipboard
fn sleep_ms(ms: u32) {
    unsafe { Sleep(ms) }
}

const UNICODE_TEXT: u32 = 13;

struct Clipboard;

impl Clipboard {
    fn open() -> Option<Self> {
        for _ in 0..8 {
            if unsafe { OpenClipboard(0) } != 0 {
                return Some(Self);
            }
            sleep_ms(8);
        }
        None
    }

    fn text(&self) -> Option<String> {
        unsafe {
            let handle = GetClipboardData(UNICODE_TEXT);
            if handle.is_null() { return None; }
            let data = GlobalLock(handle) as *const u16;
            if data.is_null() { return None; }
            let units = std::slice::from_raw_parts(data, GlobalSize(handle) / 2);
            let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]);
            GlobalUnlock(handle);
            Some(text)
        }
    }

    fn set_text(&self, text: &str) -> bool {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
            if mem.is_null() { return false; }
            let dst = GlobalLock(mem) as *mut u16;
            if !dst.is_null() {
                ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                GlobalUnlock(mem);
                if EmptyClipboard() != 0 && !SetClipboardData(UNICODE_TEXT, mem).is_null() {
                    return true;
                }
            }
            GlobalFree(mem);
            false
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe { CloseClipboard(); }
    }
}

pub fn set_clipboard_text(text: &str) -> bool {
    Clipboard::open().is_some_and(|clip| clip.set_text(text))
}

/// A short-lived transaction for a single copy or paste. Only duplicate HGLOBAL formats.
/// Windows synthesizes CF_BITMAP from DIB and ANSI text from Unicode on demand.
struct ClipSnapshot {
    handles: Vec<(u32, HANDLE)>,
    sequence: u32,
    changed: bool,
}

impl ClipSnapshot {
    fn capture() -> Option<Self> {
        let _clip = Clipboard::open()?;
        let mut snapshot = Self { handles: Vec::new(), sequence: 0, changed: false };
        let registered = |name: &str| {
            let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe { RegisterClipboardFormatW(name.as_ptr()) }
        };
        let formats = [UNICODE_TEXT, 15, 8, 17, registered("PNG"), registered("HTML Format"),
            registered("Rich Text Format"), registered("Preferred DropEffect")];
        unsafe {
            for format in formats {
                if format == 0 || IsClipboardFormatAvailable(format) == 0 { continue; }
                let source = GetClipboardData(format);
                if source.is_null() { return None; }
                let copy = OleDuplicateData(source, format, GMEM_MOVEABLE);
                if copy.is_null() { return None; }
                snapshot.handles.push((format, copy));
            }
            if snapshot.handles.is_empty() && CountClipboardFormats() > 0 { return None; }
            snapshot.sequence = GetClipboardSequenceNumber();
        }
        Some(snapshot)
    }

    fn unchanged(&self) -> bool {
        self.sequence == unsafe { GetClipboardSequenceNumber() }
    }

    fn mark_changed(&mut self) {
        self.changed = true;
        self.sequence = unsafe { GetClipboardSequenceNumber() };
    }
}

impl Drop for ClipSnapshot {
    fn drop(&mut self) {
        let locked = self.changed.then(Clipboard::open).flatten();
        unsafe {
            let restore = locked.is_some() && self.unchanged() && EmptyClipboard() != 0;
            for (format, handle) in self.handles.drain(..) {
                if !restore || SetClipboardData(format, handle).is_null() {
                    GlobalFree(handle);
                }
            }
        }
    }
}

// Submit a complete chord together so other input cannot interleave between key transitions.
fn send_ctrl(vk: u16) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |code, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(code), dwFlags: flags, ..Default::default() } },
    };
    let down = KEYBD_EVENT_FLAGS(0);
    let keys = [key(0x11, down), key(vk, down), key(vk, KEYEVENTF_KEYUP), key(0x11, KEYEVENTF_KEYUP)];
    let size = std::mem::size_of::<INPUT>() as i32;
    let sent = unsafe { SendInput(&keys, size) };
    if sent > 0 && sent < 4 {
        unsafe { SendInput(&keys[2..], size); }
    }
    sent == 4
}

fn fg_matches(hwnd: isize, restrict: bool, allowlist: &str) -> bool {
    let fg = foreground_info();
    fg.hwnd != 0 && fg.hwnd == hwnd && (!restrict || is_allowed(&fg.exe, allowlist))
}

/// A copy must advance the clipboard sequence. Otherwise the editor may be empty or unfocused.
fn grab(hwnd: isize, restrict: bool, allowlist: &str, snapshot: &mut ClipSnapshot) -> Option<String> {
    if !fg_matches(hwnd, restrict, allowlist) || !snapshot.unchanged() { return None; }
    if !send_ctrl(0x41) { return None; }
    sleep_ms(35);
    if !fg_matches(hwnd, restrict, allowlist) || !snapshot.unchanged() { return None; }
    if !send_ctrl(0x43) { return None; }
    let deadline = Instant::now() + Duration::from_millis(1100);
    while snapshot.unchanged() {
        if Instant::now() >= deadline { return None; }
        sleep_ms(12);
    }
    let clip = Clipboard::open()?;
    let text = clip.text()?;
    snapshot.mark_changed();
    fg_matches(hwnd, restrict, allowlist).then_some(text)
}

pub fn ctrl_copy(hwnd: isize, restrict: bool, allowlist: &str) -> Option<String> {
    grab(hwnd, restrict, allowlist, &mut ClipSnapshot::capture()?)
}

fn same_draft(a: &str, b: &str) -> bool {
    a == b || a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

/// Verify ownership after CloseClipboard: Windows may synthesize extra text formats on close,
/// advancing the sequence even though the clipboard still contains our result.
pub fn write_and_verify(hwnd: isize, result: &str, restrict: bool, allowlist: &str, original: &str) -> Result<(), &'static str> {
    let mut snapshot = ClipSnapshot::capture().ok_or("剪贴板正忙")?;
    let current = grab(hwnd, restrict, allowlist, &mut snapshot).ok_or("无法读取当前草稿")?;
    if !same_draft(&current, original) { return Err("草稿已修改"); }
    {
        let clip = Clipboard::open().ok_or("剪贴板正忙")?;
        if !snapshot.unchanged() || !clip.set_text(result) { return Err("无法暂存结果"); }
    }
    {
        let clip = Clipboard::open().ok_or("剪贴板正忙")?;
        if clip.text().as_deref() != Some(result) { return Err("剪贴板内容已变化"); }
        snapshot.mark_changed();
    }
    if !fg_matches(hwnd, restrict, allowlist) || !snapshot.unchanged() { return Err("输入焦点已变化"); }
    if !send_ctrl(0x56) { return Err("无法粘贴结果"); }
    sleep_ms(240);
    let got = grab(hwnd, restrict, allowlist, &mut snapshot).ok_or("请检查写回结果")?;
    if same_draft(got.trim(), result.trim()) { Ok(()) } else { Err("写回校验不一致") }
}

// ---------------------------------------------------------------- single instance + wake event
/// Per-profile suffix derived from %LOCALAPPDATA%, so isolated profiles (tests, portable runs)
/// never collide with the user's running copy.
fn instance_name(kind: &str) -> Vec<u16> {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_default().to_ascii_lowercase();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in base.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("Local\\xQcPrompt.{kind}.{h:016x}").encode_utf16().chain(std::iter::once(0)).collect()
}

/// Probe whether a named mutex is currently held. OpenMutexW never creates the object.
fn named_mutex_exists(name: &str) -> bool {
    unsafe {
        let n = name.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let h = OpenMutexW(0x0010_0000, 0, n.as_ptr()); // SYNCHRONIZE
        if h.is_null() {
            return false;
        }
        CloseHandle(h);
        true
    }
}

/// True only when the legacy build actually holds the untagged mutex. Probing must not create or
/// hold the legacy name itself — otherwise our own process would look like a legacy instance and
/// every later launch would refuse to wake us.
pub fn legacy_running() -> bool {
    named_mutex_exists("Local\\xQcPrompt.SingleInstance")
}
pub fn already_running() -> bool {
    unsafe {
        let n = instance_name("SingleInstance");
        let h = CreateMutexW(ptr::null_mut(), 0, n.as_ptr());
        !h.is_null() && GetLastError() == 183
    }
}
pub fn create_show_event() -> isize {
    let n = instance_name("ShowEvent");
    unsafe { CreateEventW(ptr::null_mut(), 0, 0, n.as_ptr()) as isize }
}
/// Second instance: wake the running instance so it brings the button back on screen.
pub fn signal_show() -> bool {
    let n = instance_name("ShowEvent");
    unsafe {
        let h = OpenEventW(0x0002, 0, n.as_ptr());
        if h.is_null() {
            return false;
        }
        let ok = SetEvent(h) != 0;
        CloseHandle(h);
        ok
    }
}
pub fn show_event_fired(ev: isize) -> bool {
    ev != 0 && unsafe { WaitForSingleObject(ev as HANDLE, 0) == 0 }
}

// ---------------------------------------------------------------- native context menu
pub const MENU_OPTIMIZE: usize = 101;
pub const MENU_SETTINGS: usize = 102;
pub const MENU_FOLLOW: usize = 103;
pub const MENU_COPY_RESULT: usize = 105;
pub const MENU_QUIT: usize = 109;
pub const MENU_STYLE_BASE: usize = 120;

const MF_GRAYED: u32 = 0x0001;

/// Hidden, ordinary (non-NOACTIVATE) top-level window used only as the popup-menu owner: Windows
/// dismisses a popup on outside click / Esc only when its owner can become foreground.
fn menu_owner() -> isize {
    static OWNER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
    unsafe {
        let cur = OWNER.load(std::sync::atomic::Ordering::Relaxed);
        if cur != 0 && IsWindow(cur) != 0 {
            return cur;
        }
        extern "system" fn proc(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize {
            unsafe {
                match msg {
                    WM_MEASUREITEM => {
                        measure_menu_item(&mut *(lp as *mut MeasureItemStruct));
                        1
                    }
                    WM_DRAWITEM => {
                        draw_menu_item(&*(lp as *const DrawItemStruct));
                        1
                    }
                    _ => DefWindowProcW(hwnd, msg, wp, lp),
                }
            }
        }
        let class: Vec<u16> = "xQcPromptMenuOwner".encode_utf16().chain(std::iter::once(0)).collect();
        let wc = WndClassW {
            style: 0,
            wnd_proc: Some(proc),
            cls_extra: 0,
            wnd_extra: 0,
            instance: 0,
            icon: 0,
            cursor: 0,
            background: 0,
            menu_name: ptr::null(),
            class_name: class.as_ptr(),
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(0x80, class.as_ptr(), class.as_ptr(), 0x8000_0000, 0, 0, 1, 1, 0, 0, 0, ptr::null_mut());
        if h != 0 {
            OWNER.store(h, std::sync::atomic::Ordering::Relaxed);
        }
        h
    }
}

/// Show the right-click menu at the cursor. Blocks until dismissed; 0 means "closed without picking".
pub fn show_context_menu(styles: &[(&str, &'static str)], current_style: &str, follow: bool, colors: &'static crate::ui::theme::Palette, has_result: bool) -> usize {
    unsafe {
        let menu = CreatePopupMenu();
        let owner = menu_owner();
        if menu == 0 || owner == 0 {
            if menu != 0 {
                DestroyMenu(menu);
            }
            return 0;
        }
        // Owner-drawn rows. Each MenuItem is boxed so its address is stable while Windows holds
        // the pointer as itemData; the boxes stay alive in this Vec until TrackPopupMenu returns.
        let bg = colors.card;
        let background = CreateSolidBrush(cref(bg.r(), bg.g(), bg.b()));
        SetMenuInfo(menu, &MenuInfo {
            size: std::mem::size_of::<MenuInfo>() as u32,
            mask: 2, // MIM_BACKGROUND
            background, style: 0, max_height: 0, help_id: 0, data: 0,
        });
        let fonts = MenuFonts::new();
        let mut rows = Vec::new();
        let mut append = | kind: MenuKind, checked: bool, enabled: bool, id: usize, text: &str| {
            let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let symbol = match id {
                MENU_OPTIMIZE => 0xe70f, MENU_SETTINGS => 0xe713,
                MENU_COPY_RESULT => 0xe8c8, MENU_FOLLOW => 0xe718,
                MENU_QUIT => 0xe7e8, _ => 0,
            };
            let item = Box::new(MenuItem { fonts: &fonts, symbol, text: w, kind, checked, enabled, colors });
            let data = &*item as *const MenuItem as usize;
            rows.push(item);
            let flags = MF_OWNERDRAW | if enabled { 0 } else { MF_GRAYED };
            AppendMenuW(menu, flags, id, data);
        };

        append(MenuKind::Title, false, false, 0, "改写风格");
        for (i, (sid, name)) in styles.iter().enumerate() {
            append(MenuKind::Style, *sid == current_style, true, MENU_STYLE_BASE + i, name);
        }
        append(MenuKind::Separator, false, false, 0, "");
        append(MenuKind::Action, false, true, MENU_OPTIMIZE, "改写当前草稿");
        append(MenuKind::Action, false, true, MENU_SETTINGS, "设置");
        if has_result {
            append(MenuKind::Action, false, true, MENU_COPY_RESULT, "复制上次改写结果");
        }
        append(MenuKind::Action, follow, true, MENU_FOLLOW, "跟随输入框");
        append(MenuKind::Separator, false, false, 0, "");
        append(MenuKind::Quit, false, true, MENU_QUIT, "退出");

        let (x, y) = cursor_pos();
        // Classic TrackPopupMenu requirement: owner must be foreground for outside-click / Esc dismissal.
        let prev = GetForegroundWindow();
        let fg_tid = if prev != 0 { GetWindowThreadProcessId(prev, ptr::null_mut()) } else { 0 };
        let cur_tid = GetCurrentThreadId();
        if fg_tid != 0 && fg_tid != cur_tid {
            AttachThreadInput(cur_tid, fg_tid, 1);
        }
        SetForegroundWindow(owner);
        if fg_tid != 0 && fg_tid != cur_tid {
            AttachThreadInput(cur_tid, fg_tid, 0);
        }
        let cmd = TrackPopupMenu(menu, 0x0100 | 0x0002 | 0x0080, x, y, 0, owner, ptr::null()) as usize; // RETURNCMD|RIGHTBUTTON|NONOTIFY
        PostMessageW(owner, 0, 0, 0);
        DestroyMenu(menu);
        DeleteObject(background);
        if prev != 0 && GetForegroundWindow() != prev {
            SetForegroundWindow(prev);
        }
        cmd
    }
}

pub fn message_box(text: &str, caption: &str) {
    let t: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let c: Vec<u16> = caption.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { MessageBoxW(0, t.as_ptr(), c.as_ptr(), 0x40) };
}

// ---------------------------------------------------------------- UIA composer tracker
/// Locates the Codex/ChatGPT composer edit control and caches the element, so follow updates only
/// read the cached bounding rectangle. Lives in the background ticker thread (COM STA).
pub struct ComposerTracker {
    uia: Option<IUIAutomation>,
    hwnd: isize,
    /// Rounded composer box (edit + bottom toolbar); the pill is anchored to its bottom bar.
    outer: Option<IUIAutomationElement>,
    last_try: Option<Instant>,
}

fn element_rect(el: &IUIAutomationElement) -> Option<[i32; 4]> {
    let r = unsafe { el.CurrentBoundingRectangle().ok()? };
    (r.right - r.left >= 40 && r.bottom - r.top >= 8).then_some([r.left, r.top, r.right, r.bottom])
}

impl ComposerTracker {
    pub fn new() -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let uia = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
            ComposerTracker { uia, hwnd: 0, outer: None, last_try: None }
        }
    }

    /// Find the closest ancestor that is the rounded composer box (edit + bottom toolbar):
    /// slightly wider than the edit and taller by the toolbar padding — not the whole scroll pane.
    fn outer_of(&self, edit: &IUIAutomationElement, er: [i32; 4]) -> Option<IUIAutomationElement> {
        let uia = self.uia.as_ref()?;
        let walker = unsafe { uia.ControlViewWalker().ok()? };
        let ew = er[2] - er[0];
        let eh = er[3] - er[1];
        let mut cur = edit.clone();
        for _ in 0..4 {
            let Ok(p) = (unsafe { walker.GetParentElement(&cur) }) else { break };
            if let Some(r) = element_rect(&p) {
                let w = r[2] - r[0];
                let h = r[3] - r[1];
                if w >= ew && w <= ew + 240 && h >= eh && h <= eh + 240 && r[3] > er[3] && r[0] <= er[0] {
                    return Some(p);
                }
            }
            cur = p;
        }
        None
    }

    fn locate(&self, hwnd: isize) -> Option<IUIAutomationElement> {
        let uia = self.uia.as_ref()?;
        unsafe {
            let root = uia.ElementFromHandle(HWND(hwnd as *mut c_void)).ok()?;
            let var = VARIANT::from(UIA_EditControlTypeId.0);
            let cond = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &var).ok()?;
            let arr = root.FindAll(TreeScope_Descendants, &cond).ok()?;
            let mut best: Option<IUIAutomationElement> = None;
            let mut best_area = 0i64;
            for i in 0..arr.Length().unwrap_or(0).clamp(0, 64) {
                let Ok(el) = arr.GetElement(i) else { continue };
                let class = el.CurrentClassName().map(|b| b.to_string()).unwrap_or_default();
                let Some(r) = element_rect(&el) else { continue };
                if class.contains("ProseMirror") {
                    let er = r;
                    return Some(self.outer_of(&el, er).unwrap_or(el));
                }
                let area = (r[2] - r[0]) as i64 * (r[3] - r[1]) as i64;
                if class.to_ascii_lowercase().contains("edit") && area > best_area {
                    best_area = area;
                    best = Some(el);
                }
            }
            best.and_then(|el| {
                let r = element_rect(&el)?;
                Some(self.outer_of(&el, r).unwrap_or(el))
            })
        }
    }

    /// Returns the rounded composer box rect (edit + bottom toolbar) in screen pixels.
    pub fn poll(&mut self, hwnd: isize) -> Option<[i32; 4]> {
        self.uia.as_ref()?;
        if hwnd != self.hwnd {
            self.hwnd = hwnd;
            self.outer = None;
            self.last_try = None;
        }
        if let Some(el) = self.outer.as_ref() {
            if let Some(r) = element_rect(el) {
                return Some(r);
            }
            self.outer = None;
        }
        if self.last_try.map(|t| t.elapsed() < Duration::from_millis(600)).unwrap_or(false) {
            return None;
        }
        self.last_try = Some(Instant::now());
        let el = self.locate(hwnd)?;
        let r = element_rect(&el);
        self.outer = Some(el);
        r
    }
}

pub fn current_pid() -> u32 {
    unsafe { GetCurrentProcessId() }
}

pub fn window_exists(hwnd: isize) -> bool {
    hwnd != 0 && unsafe { IsWindow(hwnd) != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_probe_never_creates_the_mutex() {
        let name = format!("Local\\xQcPrompt.probe_test_{}", current_pid());
        let w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        assert!(!named_mutex_exists(&name));
        assert!(!named_mutex_exists(&name), "probing created the mutex");
        unsafe {
            let h = CreateMutexW(ptr::null_mut(), 0, w.as_ptr());
            assert!(!h.is_null());
            assert!(named_mutex_exists(&name));
            CloseHandle(h);
        }
        assert!(!named_mutex_exists(&name));
    }
}
