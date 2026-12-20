// App state, the background ticker (hotkey / wake event / follow placement), the optimize pipeline
// and the eframe viewports (pill, toast, settings). The UI thread sleeps when nothing happens.
use crate::config::{self, Config};
use crate::llm;
use crate::prompts;
use crate::ui::{self, DANGER, HINT, INFO, OKC, WARN};
use crate::win;
use eframe::egui;
use egui::{Color32, Sense, ViewportBuilder, ViewportCommand, ViewportId};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const BTN_TITLE: &str = "xQcPromptOverlay";
pub const TOAST_TITLE: &str = "xQcPromptToast";
pub const SETTINGS_TITLE: &str = "xQc 提示词助手 设置";
/// Reserve enough room for the entire control when placing the compact badge.
pub const BTN_LOGICAL: [f32; 2] = [ui::PILL_EXPANDED_W, 28.0];
pub const SETTINGS_LOGICAL: [f32; 2] = [900.0, 660.0];

static FRAMES: AtomicU64 = AtomicU64::new(0);

/// UI frames rendered since launch (diagnostics: an idle pill should render ~0 frames).
pub fn frames() -> u64 {
    FRAMES.load(Ordering::Relaxed)
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
pub fn toast_vid(gen: u64) -> ViewportId {
    ViewportId::from_hash_of(("toast", gen))
}
pub fn settings_vid(gen: u64) -> ViewportId {
    ViewportId::from_hash_of(("settings", gen))
}

#[derive(Clone)]
pub enum Cmd {
    CloseSettings,
    Quit,
}

/// Configuration the background ticker needs (kept in sync after every save / style change).
pub struct TickerCfg {
    pub follow: bool,
    pub allowlist: String,
}
pub struct Follow {
    pub seq: u64,
    pub pos: Option<[i32; 2]>,
    pub lost: bool,
}

/// Shared with the ticker thread: it polls the hotkey and wake event, and computes the follow
/// target (cached window lookup + UIA composer rect) off the UI thread, waking the UI only when
/// something actually changed.
pub struct Ticker {
    pub show: AtomicBool,
    pub hotkey_down: AtomicBool,
    pub force: AtomicBool,
    /// Virtual key of the configured hotkey (0 = none), read lock-free on every tick.
    pub hotkey_vk: AtomicI32,
    pub cfg: Mutex<TickerCfg>,
    pub follow: Mutex<Follow>,
    pub last_fg: AtomicIsize,
    /// The pill's top-level HWND (0 until discovered). The ticker moves it directly with
    /// SetWindowPos at ~120 Hz while Codex is dragged, so following adds no UI round-trip latency.
    pub btn_hwnd: AtomicIsize,
    /// True while the user is dragging the pill itself (the ticker must not fight the drag).
    pub dragging: AtomicBool,
    pub pid: u32,
    pub scale: f32,
}

/// State shared between the root viewports and the deferred toast / settings windows.
#[derive(Default)]
pub struct Shared {
    pub pending_cfg: Option<Config>,
    pub cmds: Vec<Cmd>,
    pub toast: Option<(String, Color32)>,
}

pub struct SettingsUi {
    pub cfg: Config,
    pub tab: u8,
    pub edit_style: String,
    pub model_list: Vec<String>,
    pub chosen_model: String,
    pub status: String,
    pub status_kind: Color32,
    /// Running connection test: (generation, started, timeout seconds).
    pub test: Option<(u64, Instant, f64)>,
    pub test_gen: u64,
    pub fetch_gen: u64,
    pub fetch_running: bool,
    pub quit_requested: bool,
}

impl SettingsUi {
    pub fn new(cfg: Config) -> Self {
        // Dev-only screenshot hooks (`--shot`): pick a page and seed the status banner look.
        let shot_tab = std::env::var("XQCPROMPT_SHOT_TAB").ok().and_then(|v| v.parse::<u8>().ok()).filter(|t| *t < 5).unwrap_or(0);
        let status = std::env::var("XQCPROMPT_SHOT_STATUS").unwrap_or_default();
        let status_kind = match std::env::var("XQCPROMPT_SHOT_KIND").unwrap_or_default().as_str() {
            "ok" => OKC,
            "warn" => WARN,
            "danger" => DANGER,
            "info" => INFO,
            _ => HINT,
        };
        SettingsUi {
            edit_style: cfg.style.clone(),
            chosen_model: cfg.model.clone(),
            cfg,
            tab: shot_tab,
            model_list: Vec::new(),
            status,
            status_kind,
            test: None,
            test_gen: 0,
            fetch_gen: 0,
            fetch_running: false,
            quit_requested: false,
        }
    }
}

// Bound work per network chunk. Count characters only when the UI actually displays the toast.
const PREVIEW_CHARS: usize = 150;

fn update_preview(pending: &mut String, text: &str) {
    let end = text.floor_char_boundary((PREVIEW_CHARS + 1) * 4);
    pending.clear();
    pending.push_str(&text[..end]);
}

struct Busy {
    hwnd: isize,
    original: String,
    title: String,
    cancel: llm::CancelToken,
    writeback: String,
    started: Instant,
    timeout: f64,
    rx: Receiver<Result<String, String>>,
    /// Only the visible prefix crosses the thread boundary.
    partial: Arc<Mutex<String>>,
    last_preview: Instant,
}

struct Preview {
    hwnd: isize,
    original: String,
    title: String,
    result: Arc<str>,
    notice: String,
}

enum PreviewAction {
    Close,
    Copy,
    Replace,
}

impl Preview {
    fn show(&self, ctx: &egui::Context) -> Option<PreviewAction> {
        use ui::widgets::{button, Btn};
        let mut action = None;
        let viewport = ViewportBuilder::default()
            .with_title("改写预览")
            .with_minimize_button(false)
            .with_inner_size([620.0, 460.0])
            .with_min_inner_size([400.0, 280.0])
            .with_always_on_top();
        ctx.show_viewport_immediate(ViewportId::from_hash_of("draft_preview"), viewport, |ctx, _| {
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                action = Some(PreviewAction::Close);
            }
            egui::TopBottomPanel::bottom("preview_actions")
                .frame(egui::Frame::none().fill(ui::theme::palette(ctx).card).inner_margin(16.0))
                .show(ctx, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.notice.is_empty() && button(ui, "replace", "替换草稿", Btn::Primary, 100.0, 34.0).clicked() {
                            action = Some(PreviewAction::Replace);
                        }
                        if button(ui, "copy", "复制结果", Btn::Secondary, 100.0, 34.0).clicked() {
                            action = Some(PreviewAction::Copy);
                        }
                        if button(ui, "close", "关闭", Btn::Ghost, 70.0, 34.0).clicked() {
                            action = Some(PreviewAction::Close);
                        }
                    });
                });
            egui::CentralPanel::default().frame(egui::Frame::none().fill(ui::theme::palette(ctx).bg).inner_margin(20.0)).show(ctx, |ui| {
                if !self.notice.is_empty() {
                    ui::widgets::status_banner(ui, &self.notice, WARN);
                    ui.add_space(12.0);
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.collapsing("查看原始草稿", |ui| { ui.label(&self.original); });
                    ui.add_space(12.0);
                    ui.heading("改写结果");
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(self.result.as_ref()).size(15.0).color(ui::theme::palette(ctx).fg));
                });
            });
        });
        action
    }
}

struct ToastState {
    /// Logical width / height of the toast viewport, auto-fitted to the message.
    w: f32,
    h: f32,
    until: Instant,
}

#[derive(Default)]
pub struct RunOpts {
    pub selftest: bool,
    pub selftest_busy: bool,
    pub open_settings: bool,
    pub shot_dir: Option<PathBuf>,
}

pub struct App {
    cfg: Config,
    shared: Arc<Mutex<Shared>>,
    ticker: Arc<Ticker>,
    btn_hwnd: Option<isize>,
    toast_hwnd: Option<isize>,
    toast_clip: Option<(isize, i32, i32)>,
    overlay_width: i32,
    success_until: Option<Instant>,
    settings_hwnd: Option<isize>,
    pos: [i32; 2],
    scale: f32,
    dragging: Option<(i32, i32, i32, i32)>,
    busy: Option<Busy>,
    preview: Option<Preview>,
    last_result: Option<Arc<str>>,
    title_dark: Option<bool>,
    toast: Option<ToastState>,
    toast_open: bool,
    toast_gen: u64,
    toast_sized: (f32, f32),
    settings: Option<Arc<Mutex<SettingsUi>>>,
    settings_gen: u64,
    settings_placed: bool,
    open_settings_start: bool,
    follow_seq: u64,
    last_click: Instant,
    started: Instant,
    ctx: egui::Context,
    fonts_set: bool,
    // dev-only hooks (`--selftest`, `--shot`)
    opts: RunOpts,
    selftest_phase: u8,
    selftest_bucket: usize,
    shot_stage: u8,
    shot_force: u8,
}

impl App {
    pub fn new(cfg: Config, opts: RunOpts, show_event: isize, ctx: &egui::Context) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let ticker = Arc::new(Ticker {
            show: AtomicBool::new(false),
            hotkey_down: AtomicBool::new(false),
            force: AtomicBool::new(true),
            hotkey_vk: AtomicI32::new(win::hotkey_vk(&cfg.hotkey)),
            cfg: Mutex::new(TickerCfg { follow: cfg.follow, allowlist: cfg.allowlist.clone() }),
            follow: Mutex::new(Follow { seq: 0, pos: None, lost: false }),
            last_fg: AtomicIsize::new(0),
            btn_hwnd: AtomicIsize::new(0),
            dragging: AtomicBool::new(false),
            pid: win::current_pid(),
            scale: win::dpi_scale(),
        });
        spawn_ticker(ctx.clone(), ticker.clone(), show_event);
        let scale = ticker.scale;
        let pos = initial_pos(&cfg, scale);
        App {
            open_settings_start: opts.open_settings,
            opts,
            cfg,
            shared,
            ticker,
            btn_hwnd: None,
            toast_hwnd: None,
            toast_clip: None,
            overlay_width: 0,
            success_until: None,
            settings_hwnd: None,
            pos,
            scale,
            dragging: None,
            busy: None,
            preview: None,
            last_result: None,
            title_dark: None,
            toast: None,
            toast_open: false,
            toast_gen: 0,
            toast_sized: (0.0, 0.0),
            settings: None,
            settings_gen: 0,
            settings_placed: false,
            follow_seq: 0,
            last_click: Instant::now() - Duration::from_secs(1),
            started: Instant::now(),
            ctx: ctx.clone(),
            fonts_set: false,
            selftest_phase: 0,
            selftest_bucket: usize::MAX,
            shot_stage: 0,
            shot_force: 0,
        }
    }

    fn persist(&self) {
        if let Err(error) = config::save_config(&self.cfg) {
            win::message_box(&format!("无法保存设置，当前更改仅本次有效。\n{error}"), SETTINGS_TITLE);
        }
    }

    /// Push the current config to the ticker and ask it to recompute the follow target now.
    fn sync_ticker(&self) {
        {
            let mut c = lock(&self.ticker.cfg);
            c.follow = self.cfg.follow;
            c.allowlist = self.cfg.allowlist.clone();
        }
        self.ticker.hotkey_vk.store(win::hotkey_vk(&self.cfg.hotkey), Ordering::Relaxed);
        self.ticker.force.store(true, Ordering::SeqCst);
    }

    fn adopt_cfg(&mut self, cfg: Config) {
        self.cfg = cfg;
        self.sync_ticker();
        self.show_toast("设置已保存", OKC, 2200);
    }

    fn show_toast(&mut self, text: &str, kind: Color32, ms: u64) {
        let text = text.trim();
        let (w, h) = ui::toast_size(&self.ctx, text);
        self.toast = Some(ToastState { w, h, until: Instant::now() + Duration::from_millis(ms) });
        lock(&self.shared).toast = Some((text.to_string(), kind));
        // Root must repaint too: it owns toast sizing/placement and the deferred viewport.
        self.ctx.request_repaint();
        if self.toast_open {
            self.ctx.request_repaint_of(toast_vid(self.toast_gen));
        }
    }

    fn start_error(&mut self, msg: &str, kind: Color32) {
        self.show_toast(msg, kind, 5200);
    }

    fn toggle_follow(&mut self, on: bool) {
        if on == self.cfg.follow {
            return;
        }
        self.cfg.follow = on;
        if on {
            self.cfg.pos = None;
            self.show_toast("已开启输入框跟随", OKC, 2800);
        } else {
            if let Some(r) = self.btn_hwnd.and_then(win::window_rect) {
                self.pos = [r.left, r.top];
            }
            self.cfg.pos = Some(self.pos);
            self.show_toast("已固定位置，可拖动调整", INFO, 2800);
        }
        self.persist();
        self.sync_ticker();
    }

    fn open_settings(&mut self) {
        if let Some(h) = self.settings_hwnd.filter(|h| win::window_exists(*h)) {
            win::try_set_foreground(h);
            return;
        }
        if self.settings.is_some() {
            // already open: bring it forward instead of spawning a second settings window
            self.ctx.request_repaint_of(settings_vid(self.settings_gen));
            return;
        }
        if self.settings_gen == 0 {
            ui::theme::install_settings_styles(&self.ctx);
        }
        self.title_dark = None;
        self.settings_gen += 1;
        self.settings = Some(Arc::new(Mutex::new(SettingsUi::new(self.cfg.clone()))));
        self.settings_placed = false;
        self.ctx.request_repaint();
    }

    fn foreground_target(&mut self) -> Option<win::FgInfo> {
        let mut fg = win::foreground_info();
        if fg.pid == win::current_pid() {
            let last = self.ticker.last_fg.load(Ordering::Relaxed);
            if last != 0 && win::try_set_foreground(last) {
                std::thread::sleep(Duration::from_millis(60));
                fg = win::foreground_info();
            }
        }
        (fg.hwnd != 0 && fg.pid != win::current_pid()).then_some(fg)
    }

    fn optimize(&mut self) {
        if self.preview.is_some() {
            self.ctx.send_viewport_cmd_to(ViewportId::from_hash_of("draft_preview"), ViewportCommand::Focus);
            return;
        }
        if let Some(b) = &self.busy {
            let waited = b.started.elapsed().as_secs();
            self.show_toast(&format!("上一轮改写还在进行中（已等待 {waited} 秒）… 点悬浮按钮可取消"), INFO, 2200);
            return;
        }
        self.success_until = None;
        let cfg = self.cfg.clone().cleaned();
        if cfg.model.is_empty() || (!config::is_local_url(&cfg.base_url) && cfg.api_key.is_empty()) {
            self.show_toast("先配置 API：右键按钮 → 打开设置，填好 API 地址、Key 和模型。", WARN, 4200);
            self.open_settings();
            return;
        }
        if let Err(e) = config::build_url(&cfg.protocol, &cfg.base_url) {
            self.start_error(&e, DANGER);
            self.open_settings();
            return;
        }
        let Some(fg) = self.foreground_target() else {
            self.start_error("没找到可改写的输入框：先点一下 Codex 输入框，再按按钮或快捷键。", DANGER);
            return;
        };
        if cfg.restrict && !win::is_allowed(&fg.exe, &cfg.allowlist) {
            self.start_error(
                &format!("当前前台是 {}，不是 Codex/ChatGPT。请先把光标点进 Codex 输入框再按。", if fg.exe.is_empty() { "未知程序" } else { &fg.exe }),
                DANGER,
            );
            return;
        }
        let Some(text) = win::ctrl_copy(fg.hwnd, cfg.restrict, &cfg.allowlist) else {
            self.start_error("没能读到输入框里的文字：请确认光标在 Codex 输入框里，再点一次。", DANGER);
            return;
        };
        if text.trim().is_empty() {
            self.start_error("输入框是空的，先写一句需求再点悬浮按钮。", WARN);
            return;
        }
        let sid = &cfg.style;
        let req_timeout = cfg.timeout as f64;
        let (args, check) = crate::rewrite_args(&cfg, text.clone());
        let (tx, rx) = mpsc::channel();
        let cancel = llm::CancelToken::new();
        let partial = Arc::new(Mutex::new(String::new()));
        crate::log_line(&format!(
            "REQ rewrite style={sid} model={} effort={} draft_chars={} timeout={req_timeout:.0}s",
            args.model,
            if args.reasoning_effort.is_empty() { "default" } else { &args.reasoning_effort },
            text.chars().count()
        ));
        let ctx = self.ctx.clone();
        let token = cancel.clone();
        let preview_enabled = cfg.stream_preview;
        let pending = partial.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let mut on_text = |text: &str| {
                if preview_enabled {
                    update_preview(&mut lock(&pending), text);
                }
            };
            let out = crate::voice::rewrite(args, check, |request| {
                llm::rewrite_streaming_cancelable(request, &token, &mut on_text)
            });
            if token.is_cancelled() { return; }
            match &out {
                Ok(s) => crate::log_line(&format!("REQ rewrite done ok chars={} took={:.1}s", s.chars().count(), started.elapsed().as_secs_f64())),
                Err(e) => crate::log_line(&format!("REQ rewrite done err={e} took={:.1}s", started.elapsed().as_secs_f64())),
            }
            let _ = tx.send(out);
            ctx.request_repaint();
        });
        self.busy = Some(Busy { hwnd: fg.hwnd, title: win::window_title(fg.hwnd), original: text, cancel, writeback: cfg.writeback, started: Instant::now(), timeout: req_timeout, rx, partial, last_preview: Instant::now() });
        self.ctx.request_repaint();
    }

    fn cancel_busy(&mut self) {
        if let Some(busy) = self.busy.take() {
            busy.cancel.cancel();
            // the clipboard was already restored right after reading the draft; late results are ignored
            self.show_toast("已取消写回，正在停止请求", INFO, 1600);
        }
    }

    fn finish(&mut self, reply: Result<String, String>) {
        let Some(busy) = self.busy.take() else { return };
        let payload = match reply {
            Ok(text) => text,
            Err(error) => {
                busy.cancel.cancel();
                self.start_error(&format!("改写失败：{error}"), DANGER);
                return;
            }
        };
        let result = payload.trim();
        if result.is_empty() {
            self.start_error("改写失败：模型返回了空内容，请再试一次或换个模型。", DANGER);
            return;
        }
        self.toast = None;
        let result = Arc::<str>::from(result);
        self.last_result = Some(result.clone());
        self.preview = Some(Preview {
            hwnd: busy.hwnd,
            original: busy.original,
            title: busy.title,
            result,
            notice: String::new(),
        });
        match busy.writeback.as_str() {
            "preview" => (),
            "copy" => self.resolve_preview(PreviewAction::Copy, false),
            _ => self.resolve_preview(PreviewAction::Replace, false),
        }
    }

    fn resolve_preview(&mut self, action: PreviewAction, explicit: bool) {
        let Some(mut preview) = self.preview.take() else { return };
        let message = match action {
            PreviewAction::Close => return,
            PreviewAction::Copy => {
                if !win::set_clipboard_text(&preview.result) {
                    preview.notice = "复制失败，请稍后重试".into();
                    self.preview = Some(preview);
                    return;
                }
                "已复制改写结果"
            }
            PreviewAction::Replace => {
                if explicit {
                    win::try_set_foreground(preview.hwnd);
                }
                if let Err(reason) = self.replace_draft(&preview) {
                    crate::log_line(&format!("WRITE skipped: {reason}"));
                    if explicit {
                        preview.notice = reason.into();
                        self.preview = Some(preview);
                    } else {
                        self.show_toast(&format!("{reason}，右键可复制结果"), WARN, 3800);
                    }
                    return;
                }
                "已写回草稿"
            }
        };
        self.success_until = Some(Instant::now() + Duration::from_millis(1000));
        self.show_toast(message, OKC, 2000);
    }

    fn replace_draft(&self, preview: &Preview) -> Result<(), &'static str> {
        if win::foreground_info().hwnd != preview.hwnd || win::window_title(preview.hwnd) != preview.title {
            return Err("窗口已切换");
        }
        win::write_and_verify(preview.hwnd, &preview.result, self.cfg.restrict, &self.cfg.allowlist, &preview.original)
    }

    fn poll_busy(&mut self) {
        let Some(busy) = self.busy.as_mut() else { return };
        let msg = match busy.rx.try_recv() {
            Ok(res) => Some(res),
            Err(TryRecvError::Empty) => {
                if busy.started.elapsed().as_secs_f64() > busy.timeout + 15.0 {
                    Some(Err("请求超时：模型长时间没有返回，已放弃本轮（可调大超时、把推理强度调到 none/low、或换更快的模型）".into()))
                } else {
                    None
                }
            }
            Err(TryRecvError::Disconnected) => Some(Err("改写线程意外中断，请重试".into())),
        };
        if let Some(res) = msg {
            self.finish(res);
        } else if busy.last_preview.elapsed() >= Duration::from_millis(140) {
            let mut text = std::mem::take(&mut *lock(&busy.partial));
            if text.is_empty() { return; }
            busy.last_preview = Instant::now();
            if let Some((end, _)) = text.char_indices().nth(PREVIEW_CHARS) {
                text.truncate(end);
                text.push('…');
            }
            self.show_toast(&text, INFO, 5000);
        }
    }

    fn on_show(&mut self) {
        self.cfg.follow = true;
        self.cfg.pos = None;
        self.persist();
        self.sync_ticker();
        self.show_toast("已唤回按钮，右键打开菜单", OKC, 4200);
    }

    fn on_hotkey(&mut self) {
        let fg = win::foreground_info();
        if fg.hwnd == 0 || fg.pid == win::current_pid() {
            return;
        }
        if self.cfg.restrict && !win::is_allowed(&fg.exe, &self.cfg.allowlist) {
            self.start_error(
                &format!("当前前台是 {}，不是 Codex/ChatGPT。请先把光标点进 Codex 输入框再按。", if fg.exe.is_empty() { "未知程序" } else { &fg.exe }),
                DANGER,
            );
        } else {
            self.optimize();
        }
    }

    fn apply_cmds(&mut self, ctx: &egui::Context) {
        let cmds = { let mut sh = lock(&self.shared); std::mem::take(&mut sh.cmds) };
        for cmd in cmds {
            match cmd {
                Cmd::CloseSettings => {
                    if self.settings.is_some() {
                        let vid = settings_vid(self.settings_gen);
                        self.settings = None;
                        self.settings_hwnd = None;
                        self.settings_placed = false;
                        ctx.send_viewport_cmd_to(vid, ViewportCommand::Close);
                    }
                }
                Cmd::Quit => self.quit_app(),
            }
        }
    }

    fn apply_follow(&mut self) {
        let (seq, pos, lost) = { let f = lock(&self.ticker.follow); (f.seq, f.pos, f.lost) };
        if seq == self.follow_seq {
            return;
        }
        if !self.cfg.follow { return; }
        let Some(h) = self.btn_hwnd else { return };
        let Some(r) = win::window_rect(h) else { return };
        self.follow_seq = seq;
        if let Some(p) = pos {
            // The ticker normally already moved the window directly; keep `self.pos` in sync and
            // only move here when the ticker could not (window not discovered yet / guard active).
            if self.dragging.is_none() {
                if p != [r.left, r.top] {
                    win::move_window(h, p[0], p[1], r.w(), r.h());
                }
                self.pos = p;
            }
        } else if lost {
            // Codex minimized / closed / gone: NEVER hide the button; just pull it back on-screen.
            let vr = win::virtual_screen();
            let nx = r.left.clamp(vr.left, (vr.right - r.w()).max(vr.left));
            let ny = r.top.clamp(vr.top, (vr.bottom - r.h()).max(vr.top));
            if nx != r.left || ny != r.top {
                win::move_window(h, nx, ny, r.w(), r.h());
            }
        }
    }

    fn place_windows(&mut self, ctx: &egui::Context) {
        let pid = self.ticker.pid;
        let s = self.scale;
        if self.btn_hwnd.map(|h| !win::window_exists(h)).unwrap_or(false) {
            self.btn_hwnd = None;
            self.ticker.btn_hwnd.store(0, Ordering::Relaxed);
        }
        if self.btn_hwnd.is_none() {
            if let Some(h) = win::find_own_window(pid, BTN_TITLE) {
                self.btn_hwnd = Some(h);
                self.ticker.btn_hwnd.store(h, Ordering::Relaxed);
                self.overlay_width = 0;
                win::move_overlay(h, self.pos[0], self.pos[1]);
                win::apply_tool_window(h);
            }
        }
        // toast window: sits just above the pill (or below when there is no room), centered on the work area as fallback
        if let Some(t) = &self.toast {
            if self.toast_hwnd.map(|h| !win::window_exists(h)).unwrap_or(false) {
                self.toast_hwnd = None;
            }
            if self.toast_hwnd.is_none() {
                if let Some(h) = win::find_own_window(pid, TOAST_TITLE) {
                    self.toast_hwnd = Some(h);
                    win::apply_tool_window(h);
                }
            }
            if let Some(h) = self.toast_hwnd {
                let tw = (t.w * s).round() as i32;
                let th = (t.h * s).round() as i32;
                if self.toast_clip != Some((h, tw, th)) && win::round_window(h, tw, th, s) {
                    self.toast_clip = Some((h, tw, th));
                }
                let vr = self.btn_hwnd.map(win::monitor_work_area).unwrap_or_else(win::work_area);
                let (mut x, mut y);
                if let Some(br) = self.btn_hwnd.and_then(win::window_rect) {
                    x = br.left + br.w() / 2 - tw / 2;
                    y = br.top - th - 4;
                    if y < vr.top + 4 {
                        y = br.bottom + 4;
                    }
                } else {
                    x = vr.left + (vr.w() - tw) / 2;
                    y = vr.top + (vr.h() - th) / 2;
                }
                x = x.max(vr.left + 4).min((vr.right - tw - 4).max(vr.left + 4));
                y = y.max(vr.top + 4).min((vr.bottom - th - 4).max(vr.top + 4));
                win::move_window(h, x, y, tw, th);
            }
        } else {
            self.toast_hwnd = None;
            self.toast_clip = None;
        }
        // settings window: centered on the work area, clamped to fit small screens
        if self.settings.is_some() {
            if self.settings_hwnd.map(|h| !win::window_exists(h)).unwrap_or(false) {
                self.settings_hwnd = None;
                self.settings_placed = false;
            }
            if self.settings_hwnd.is_none() {
                if let Some(h) = win::find_own_window(pid, SETTINGS_TITLE) {
                    self.settings_hwnd = Some(h);
                    self.settings_placed = false;
                }
            }
            if let (Some(h), false) = (self.settings_hwnd, self.settings_placed) {
                self.settings_placed = true;
                let vr = win::work_area();
                let sw = ((SETTINGS_LOGICAL[0] * s).round() as i32).min((vr.w() - 40).max(400));
                let shh = ((SETTINGS_LOGICAL[1] * s).round() as i32).min((vr.h() - 40).max(360));
                win::move_window(h, vr.left + (vr.w() - sw) / 2, vr.top + (vr.h() - shh) / 2, sw, shh);
            }
        } else {
            self.settings_hwnd = None;
            self.settings_placed = false;
        }
        let _ = ctx;
    }

    fn set_style(&mut self, sid: String) {
        if prompts::STYLE_ORDER.contains(&sid.as_str()) && self.cfg.style != sid {
            self.cfg.style = sid;
            self.persist();
            self.show_toast(&format!("已切换至 {}", prompts::style_name(&self.cfg.style)), OKC, 2200);
        }
    }

    fn quit_app(&mut self) {
        if let Some(busy) = self.busy.take() { busy.cancel.cancel(); }
        if !self.cfg.follow {
            if let Some(r) = self.btn_hwnd.and_then(win::window_rect) {
                self.cfg.pos = Some([r.left, r.top]);
            }
        }
        self.persist();
        if self.settings.is_some() {
            self.ctx.send_viewport_cmd_to(settings_vid(self.settings_gen), ViewportCommand::Close);
        }
        if self.toast.is_some() {
            self.ctx.send_viewport_cmd_to(toast_vid(self.toast_gen), ViewportCommand::Close);
        }
        self.ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
    }

    fn show_menu(&mut self) -> usize {
        let styles: Vec<(&str, &'static str)> = prompts::STYLE_ORDER.iter().map(|sid| (*sid, prompts::style_name(sid))).collect();
        let colors = ui::theme::palette(&self.ctx);
        let sel = win::show_context_menu(&styles, &self.cfg.style, self.cfg.follow, colors, self.last_result.is_some());
        match sel {
            s if s >= win::MENU_STYLE_BASE && s < win::MENU_STYLE_BASE + styles.len() => self.set_style(styles[s - win::MENU_STYLE_BASE].0.to_string()),
            win::MENU_OPTIMIZE => self.optimize(),
            win::MENU_SETTINGS => self.open_settings(),
            win::MENU_COPY_RESULT => {
                if self.last_result.as_deref().is_some_and(win::set_clipboard_text) {
                    self.show_toast("已复制改写结果", OKC, 1600);
                } else {
                    self.show_toast("复制失败，请重试", WARN, 2400);
                }
            }
            win::MENU_FOLLOW => self.toggle_follow(!self.cfg.follow),
            win::MENU_QUIT => self.quit_app(),
            _ => {}
        }
        self.ctx.request_repaint();
        sel
    }

    fn handle_click(&mut self, secondary: bool) {
        if secondary {
            let _ = self.show_menu();
        } else if self.last_click.elapsed() >= Duration::from_millis(180) {
            self.last_click = Instant::now();
            if self.busy.is_some() {
                self.cancel_busy();
            } else {
                self.optimize();
            }
        }
    }
}

fn initial_pos(cfg: &Config, s: f32) -> [i32; 2] {
    let vx = win::virtual_screen();
    let (w, h) = ((BTN_LOGICAL[0] * s).round() as i32, (BTN_LOGICAL[1] * s).round() as i32);
    let clamp = |x: i32, y: i32| [x.clamp(vx.left, (vx.right - w).max(vx.left)), y.clamp(vx.top, (vx.bottom - h).max(vx.top))];
    if !cfg.follow {
        if let Some(p) = cfg.pos {
            return clamp(p[0], p[1]);
        }
    }
    clamp(vx.right - w - 36, vx.bottom - h - 110)
}

/// Anchor at the bottom-right of the Codex window (fallback when the composer edit can't be located).
fn window_pos(wr: win::Rect, s: f32) -> [i32; 2] {
    let (bw, bh) = ((BTN_LOGICAL[0] * s).round() as i32, (BTN_LOGICAL[1] * s).round() as i32);
    let pad = (ui::PILL_PAD * s).round() as i32;
    let x = wr.right - bw - (28.0 * s).round() as i32 + pad;
    let y = wr.bottom - bh - (88.0 * s).round() as i32 + pad;
    [x.max(wr.left + 6).min((wr.right - bw - 6).max(wr.left + 6)), y.max(wr.top + 6).min((wr.bottom - bh - 6).max(wr.top + 6))]
}

/// Anchor inside the composer's bottom toolbar: the pill sits in the free slot a bit left of the
/// toolbar centre (between "完全访问" and the model selector), centred vertically on the bar.
/// `outer` is the rounded composer box (edit + toolbar) from the UIA tracker.
fn composer_pos(outer: [i32; 4], wr: win::Rect, s: f32) -> [i32; 2] {
    let (bw, bh) = ((BTN_LOGICAL[0] * s).round() as i32, (BTN_LOGICAL[1] * s).round() as i32);
    let pad = (ui::PILL_PAD * s).round() as i32;
    let gap = (8.0 * s).round().max(4.0) as i32;
    let w = outer[2] - outer[0];
    // Centre the badge on the composer toolbar.
    let bar_h = (44.0 * s).round() as i32;
    let vis_h = ((BTN_LOGICAL[1] - 2.0 * ui::PILL_PAD) * s).round() as i32;
    let x = outer[0] + (w as f32 * 0.33).round() as i32 - pad;
    let y = outer[3] - bar_h + ((bar_h - vis_h) / 2).max(0) - pad;
    [x.max(wr.left + gap).min((wr.right - bw - gap).max(wr.left + gap)), y.max(wr.top + gap).min((wr.bottom - bh - gap).max(wr.top + gap))]
}

/// Background ticker: sleeps 16 ms per tick on its own thread, checks the wake event and hotkey,
/// and follows the Codex composer. While Codex is moving it raises the timer resolution to 1 ms
/// and ticks every 8 ms, translating the last measured composer rect by the window delta (no UIA
/// call in the hot path) and moving the pill window directly with SetWindowPos — no UI round-trip
/// — so the pill sticks to the dragged window instead of lagging and wobbling. UIA is re-polled
/// every ~120 ms at rest and every ~500 ms while moving to pick up layout/scale changes.
fn spawn_ticker(ctx: egui::Context, ticker: Arc<Ticker>, show_event: isize) {
    let _ = std::thread::Builder::new().name("xqc-ticker".into()).spawn(move || {
        let mut tracker = win::ComposerTracker::new();
        let mut was_down = false;
        let mut cfg = { let c = lock(&ticker.cfg); TickerCfg { follow: c.follow, allowlist: c.allowlist.clone() } };
        let mut tick = 0u32;
        // Last UIA measurement: composer rect (screen px) at window rect `synced_wr`.
        let mut synced_hwnd: isize = 0;
        let mut synced_wr: Option<win::Rect> = None;
        let mut synced_comp: Option<[i32; 4]> = None;
        let mut last_uia = Instant::now() - Duration::from_secs(1);
        let mut last_wr: Option<win::Rect> = None;
        let mut applied: Option<[i32; 2]> = None;
        let mut last_change = Instant::now() - Duration::from_secs(1);
        let mut last_notify = Instant::now() - Duration::from_secs(1);
        let mut last_state: (Option<[i32; 2]>, bool) = (None, false);
        let mut still_since = Instant::now();
        let mut uia_misses = 0u32;
        let mut boosted = false;
        let mut dirty = false;
        loop {
            std::thread::sleep(Duration::from_millis(if boosted { 8 } else { 16 }));
            // 1) wake event + hotkey: lock-free, every tick
            if win::show_event_fired(show_event) {
                ticker.show.store(true, Ordering::SeqCst);
                ctx.request_repaint();
            }
            let down = win::hotkey_down(ticker.hotkey_vk.load(Ordering::Relaxed));
            if down && !was_down {
                ticker.hotkey_down.store(true, Ordering::SeqCst);
                ctx.request_repaint();
            }
            was_down = down;
            tick = tick.wrapping_add(1);
            // 2) remember the last non-self foreground window (for restoring focus when the pill is clicked)
            if tick % 4 == 0 {
                let (fh, fp) = win::foreground_hwnd();
                if fh != 0 && fp != ticker.pid {
                    ticker.last_fg.store(fh, Ordering::Relaxed);
                }
            }
            // 3) config sync + follow placement
            let force = ticker.force.swap(false, Ordering::SeqCst);
            if force || tick % 6 == 0 {
                let c = lock(&ticker.cfg);
                if c.follow != cfg.follow || c.allowlist != cfg.allowlist {
                    cfg = TickerCfg { follow: c.follow, allowlist: c.allowlist.clone() };
                }
            }
            dirty |= force;
            let mut moving_now = false;
            if cfg.follow {
                let scale = ticker.scale;
                match win::find_main_window(&cfg.allowlist, ticker.pid) {
                    Some((hwnd, wr)) => {
                        let moving = last_wr.map(|p| p != wr).unwrap_or(true);
                        moving_now = moving;
                        if moving {
                            still_since = Instant::now();
                        }
                        if hwnd != synced_hwnd {
                            synced_hwnd = hwnd;
                            synced_wr = None;
                            synced_comp = None;
                            last_uia = Instant::now() - Duration::from_secs(1);
                            uia_misses = 0;
                        }
                        // UIA is a cross-process call: never touch it while the window is moving
                        // (translate the last measurement instead). Once the window has been still
                        // for 80 ms, refresh on a cadence — ~120 ms when a composer is known, and a
                        // backed-off retry when the target exposes no composer (fallback corner).
                        let still = still_since.elapsed() >= Duration::from_millis(80);
                        let interval_ms = if synced_comp.is_some() { 120 } else { 600 * uia_misses.clamp(1, 3) as u64 };
                        let want_uia = force || (still && last_uia.elapsed() >= Duration::from_millis(interval_ms));
                        let mut comp = None;
                        if want_uia {
                            last_uia = Instant::now();
                            if let Some(c) = tracker.poll(hwnd) {
                                comp = Some(c);
                                synced_comp = Some(c);
                                synced_wr = Some(wr);
                                uia_misses = 0;
                            } else {
                                uia_misses = uia_misses.saturating_add(1);
                            }
                        }
                        if comp.is_none() {
                            // Pure translation of the last measured composer rect: exact while the
                            // window is dragged, with no cross-process UIA call in the hot path.
                            if let (Some(sw), Some(sc)) = (synced_wr, synced_comp) {
                                let (dx, dy) = (wr.left - sw.left, wr.top - sw.top);
                                comp = Some([sc[0] + dx, sc[1] + dy, sc[2] + dx, sc[3] + dy]);
                            }
                        }
                        let target = comp.map(|c| composer_pos(c, wr, scale)).unwrap_or_else(|| window_pos(wr, scale));
                        let btn = ticker.btn_hwnd.load(Ordering::Relaxed);
                        if ticker.dragging.load(Ordering::Relaxed) {
                            // The user is moving the pill itself right now; don't fight the drag.
                            applied = None;
                        } else if applied != Some(target) {
                            applied = Some(target);
                            last_change = Instant::now();
                            if btn != 0 && win::window_exists(btn) {
                                win::move_overlay(btn, target[0], target[1]);
                            }
                        }
                        last_wr = Some(wr);
                        let state = (Some(target), false);
                        if force || state != last_state {
                            last_state = state;
                            let mut f = lock(&ticker.follow);
                            f.seq += 1;
                            f.pos = Some(target);
                            f.lost = false;
                            drop(f);
                            dirty = true;
                        }
                    }
                    None => {
                        applied = None;
                        synced_hwnd = 0;
                        synced_wr = None;
                        synced_comp = None;
                        last_wr = None;
                        if !last_state.1 {
                            last_state = (None, true);
                            let mut f = lock(&ticker.follow);
                            f.seq += 1;
                            f.pos = None;
                            f.lost = true;
                            drop(f);
                            dirty = true;
                        }
                    }
                }
                // Keep the UI in sync (toast position, persisted `pos`): immediately on explicit
                // changes, throttled to ~20 Hz during a drag so the tiny pill never causes a repaint
                // storm; a pending notification is always flushed once movement stops.
                if dirty && (force || !moving_now || last_notify.elapsed() >= Duration::from_millis(50)) {
                    dirty = false;
                    last_notify = Instant::now();
                    ctx.request_repaint();
                }
            } else if last_state.0.is_some() || last_state.1 {
                dirty = false;
                last_state = (None, false);
                last_wr = None;
                synced_comp = None;
                applied = None;
            }
            // 4) precise timer only while something moves; restore the default when settled
            let active = last_change.elapsed() < Duration::from_millis(140);
            if active != boosted {
                boosted = active;
                win::follow_hz_precise(active);
            }
        }
    });
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [1.0, 1.0, 1.0, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        FRAMES.fetch_add(1, Ordering::Relaxed);
        if !self.fonts_set {
            self.fonts_set = true;

            let tex_opts = egui::TextureOptions {
                magnification: egui::TextureFilter::Linear,
                minification: egui::TextureFilter::Linear,
                wrap_mode: egui::TextureWrapMode::ClampToEdge,
                mipmap_mode: Some(egui::TextureFilter::Linear),
            };
            let texture = ctx.load_texture("xqc_badge", ui::badge_texture(), tex_opts);
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("star_texture"), texture));
        }
        // First run / --settings: open the settings window once. Never auto-reopen after the user closes it.
        if self.open_settings_start {
            self.open_settings_start = false;
            if self.settings.is_none() {
                self.open_settings();
            }
        }
        let pending = lock(&self.shared).pending_cfg.take();
        if let Some(cfg) = pending {
            self.adopt_cfg(cfg);
        }
        self.apply_cmds(ctx);
        if let Some(settings) = &self.settings {
            ui::theme::apply(ctx, &lock(settings).cfg.theme);
        } else {
            ui::theme::apply(ctx, &self.cfg.theme);
        }
        let dark = ctx.theme() == egui::Theme::Dark;
        if let Some(hwnd) = self.settings_hwnd.filter(|_| self.title_dark != Some(dark)) {
            win::title_theme(hwnd, dark);
            self.title_dark = Some(dark);
        }
        if self.ticker.show.swap(false, Ordering::SeqCst) {
            self.on_show();
        }
        if self.ticker.hotkey_down.swap(false, Ordering::SeqCst) {
            self.on_hotkey();
        }
        self.poll_busy();
        if let Some(action) = self.preview.as_ref().and_then(|preview| preview.show(ctx)) {
            self.resolve_preview(action, true);
            ctx.request_repaint();
        }
        self.place_windows(ctx);
        self.apply_follow();

        if let Some(until) = self.success_until {
            if until > Instant::now() {
                ctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
            } else {
                self.success_until = None;
            }
        }
        // ---- the pill ----
        let mut act_click: Option<bool> = None;
        let mut drag_start = false;
        let mut drag_move: Option<(i32, i32)> = None;
        let mut drag_end = false;
        {
            let busy_secs = self.busy.as_ref().map(|b| b.started.elapsed().as_secs_f32());
            let force = self.shot_force;
            let elapsed = self.started.elapsed().as_secs_f32();
            egui::CentralPanel::default().frame(egui::Frame::none().fill(ui::theme::palette(ctx).card)).show(ctx, |ui| {
                let rect = ui.max_rect();
                let resp = ui.allocate_rect(rect, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let hovered = resp.hovered() || resp.dragged() || force == 1;
                let pressed = resp.is_pointer_button_down_on();
                let hover_t = ctx.animate_bool_with_time(egui::Id::new("pill_hover"), hovered, 0.11);
                let expanded = busy_secs.is_some() || force != 0 || self.cfg.overlay_mode == "expanded"
                    || (hovered && self.cfg.overlay_mode == "auto");
                let amount = ctx.animate_bool_with_time(egui::Id::new("expand"), expanded, 0.145);
                let width = (egui::lerp(ui::PILL_COLLAPSED_W..=BTN_LOGICAL[0], amount) * self.scale).round() as i32;
                if let Some(hwnd) = self.btn_hwnd.filter(|_| self.overlay_width != width) {
                    let height = (BTN_LOGICAL[1] * self.scale).round() as i32;
                    win::resize_overlay(hwnd, width, height);
                    if win::round_window(hwnd, width, height, self.scale) {
                        self.overlay_width = width;
                    }
                }
                let press_t = ctx.animate_bool_with_time(egui::Id::new("pill_press"), pressed && busy_secs.is_none(), 0.06);
                let look_busy = if force == 2 { Some(3.0) } else { busy_secs };
                ui::paint_pill(
                        ui.painter(),
                        rect.shrink(ui::PILL_PAD),
                        ui::PillLook { success: self.success_until.is_some(), hover: hover_t, press: press_t, busy: look_busy, cancel_hint: look_busy.is_some() && hovered && force != 2, time: elapsed },
                );
                if resp.clicked() && self.dragging.is_none() {
                    let menu = look_busy.is_none() && rect.width() >= 80.0
                        && resp.interact_pointer_pos().is_some_and(|p| p.x >= rect.right() - ui::PILL_DROPDOWN_W);
                    act_click = Some(menu);
                }
                if resp.secondary_clicked() {
                    act_click = Some(true);
                }
                drag_start = resp.drag_started();
                if resp.dragged() {
                    drag_move = Some(win::cursor_pos());
                }
                drag_end = resp.drag_stopped();
            });
        }
        if drag_start {
            if let (Some(h), Some(r)) = (self.btn_hwnd, self.btn_hwnd.and_then(win::window_rect)) {
                let (cx, cy) = win::cursor_pos();
                self.dragging = Some((cx, cy, r.left, r.top));
                self.ticker.dragging.store(true, Ordering::SeqCst);
                let _ = h;
            }
        }
        if let (Some((cx0, cy0, ox, oy)), Some((cx, cy))) = (self.dragging, drag_move) {
            if let (Some(h), Some(r)) = (self.btn_hwnd, self.btn_hwnd.and_then(win::window_rect)) {
                let vr = win::virtual_screen();
                let nx = (ox + cx - cx0).clamp(vr.left, (vr.right - r.w()).max(vr.left));
                let ny = (oy + cy - cy0).clamp(vr.top, (vr.bottom - r.h()).max(vr.top));
                win::move_window(h, nx, ny, r.w(), r.h());
            }
        }
        if drag_end {
            self.ticker.dragging.store(false, Ordering::SeqCst);
            if let Some((cx0, cy0, ox, oy)) = self.dragging.take() {
                let (cx, cy) = win::cursor_pos();
                if (cx - cx0).abs() > 4 || (cy - cy0).abs() > 4 {
                    let (nx, ny) = self.btn_hwnd.and_then(win::window_rect).map(|r| (r.left, r.top)).unwrap_or((ox + cx - cx0, oy + cy - cy0));
                    self.pos = [nx, ny];
                    self.cfg.pos = Some([nx, ny]);
                    let was = self.cfg.follow;
                    self.cfg.follow = false;
                    self.persist();
                    self.sync_ticker();
                    if was {
                        self.show_toast("已固定位置，右键可恢复跟随", INFO, 3200);
                    }
                } else {
                    self.ticker.force.store(true, Ordering::SeqCst);
                }
            }
        }
        self.ticker.dragging.store(self.dragging.is_some(), Ordering::SeqCst);
        if let Some(sec) = act_click {
            self.handle_click(sec);
        }

        // ---- toast lifecycle + viewport ----
        if self.toast.as_ref().map(|t| Instant::now() >= t.until).unwrap_or(false) {
            self.toast = None;
            self.toast_open = false;
            lock(&self.shared).toast = None;
            ctx.send_viewport_cmd_to(toast_vid(self.toast_gen), ViewportCommand::Close);
        }
        if let Some(t) = &self.toast {
            let (w, h) = (t.w, t.h);
            if !self.toast_open {
                self.toast_open = true;
                self.toast_gen += 1;
                self.toast_clip = None;
                self.toast_sized = (w, h);
            }
            let vid = toast_vid(self.toast_gen);
            if self.toast_sized != (w, h) {
                self.toast_sized = (w, h);
                ctx.send_viewport_cmd_to(vid, ViewportCommand::InnerSize(egui::vec2(w, h)));
            }
            let sh = self.shared.clone();
            let shot_toast = self.opts.shot_dir.clone();
            let builder = ViewportBuilder::default()
                .with_title(TOAST_TITLE)
                .with_minimize_button(false)
                .with_inner_size([w, h])
                .with_decorations(false)
                .with_transparent(false)
                .with_always_on_top()
                .with_taskbar(false)
                .with_resizable(false)
                .with_active(false);
            ctx.show_viewport_deferred(vid, builder, move |ctx, _| {
                if let Some(dir) = &shot_toast {
                    ui::take_screenshot(ctx, dir);
                }
                let (text, kind) = { let g = lock(&sh); g.toast.clone().unwrap_or_default() };
                ui::paint_toast(ctx, &text, kind);
            });
        } else if self.toast_open {
            self.toast_open = false;
            ctx.send_viewport_cmd_to(toast_vid(self.toast_gen), ViewportCommand::Close);
        }

        // ---- settings viewport ----
        if let Some(settings) = self.settings.clone() {
            let sh = self.shared.clone();
            let shot = self.opts.shot_dir.clone();
            let vid = settings_vid(self.settings_gen);
            let builder = ViewportBuilder::default()
                .with_title(SETTINGS_TITLE)
                .with_minimize_button(false)
                .with_inner_size(SETTINGS_LOGICAL)
                .with_decorations(true)
                .with_resizable(true)
                .with_always_on_top()
                .with_min_inner_size([740.0, 560.0])
                .with_taskbar(false);
            ctx.show_viewport_deferred(vid, builder, move |ctx, _| {
                if let Some(dir) = &shot {
                    ui::take_screenshot(ctx, dir);
                }
                if ctx.input(|i| i.viewport().close_requested()) {
                    lock(&sh).cmds.push(Cmd::CloseSettings);
                }
                ui::render_settings(ctx, &settings, &sh, vid);
            });
        }

        // ---- dev hooks + repaint scheduling ----
        self.run_dev(ctx);
        if self.busy.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if let Some(t) = &self.toast {
            if self.toast_hwnd.is_none() {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            ctx.request_repaint_after(t.until.saturating_duration_since(Instant::now()));
        }
    }
}

impl App {
    fn run_dev(&mut self, ctx: &egui::Context) {
        if self.opts.selftest || self.opts.shot_dir.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        if self.opts.selftest {
            if self.opts.selftest_busy {
                self.run_busy_selftest(ctx);
            } else if self.started.elapsed() >= Duration::from_millis(1200) {
                crate::log_line(&format!("SELFTEST frames={}", FRAMES.load(Ordering::Relaxed)));
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
            }
        }
        if self.opts.shot_dir.is_some() {
            self.run_shots(ctx);
        }
    }

    /// Dev-only `--shot <dir>`: capture every viewport state to BMP and exit. Never touches the
    /// interactive desktop, so it works on the hidden-desktop test harness.
    fn run_shots(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.opts.shot_dir.clone() else { return };
        ui::take_screenshot(ctx, &dir);
        let ms = self.started.elapsed().as_millis() as u64;
        let settings_vid = settings_vid(self.settings_gen);
        let toast_vid = toast_vid(self.toast_gen);
        if self.settings.is_some() {
            ctx.request_repaint_of(settings_vid);
        }
        if self.toast.is_some() {
            ctx.request_repaint_of(toast_vid);
        }
        ctx.request_repaint();
        // idle shot -> hover -> busy+toast -> final (toast + settings)
        let mut advance = false;
        match self.shot_stage {
            0 if ms >= 800 => {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Screenshot);
                advance = true;
            }
            1 if ms >= 1400 => {
                self.shot_force = 1;
                advance = true;
            }
            2 if ms >= 1900 => {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Screenshot);
                advance = true;
            }
            3 if ms >= 2000 => {
                self.shot_force = 2;
                self.show_toast("已切换至 xQc 压榨指令", OKC, 4000);
                advance = true;
            }
            4 if ms >= 2500 => {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Screenshot);
                advance = true;
            }
            5 if ms >= 3000 => {
                self.success_until = Some(Instant::now() + Duration::from_millis(700));
                self.shot_force = 0;
                advance = true;
            }
            6 if ms >= 3300 => {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Screenshot);
                if self.settings.is_some() {
                    ctx.send_viewport_cmd_to(settings_vid, ViewportCommand::Screenshot);
                }
                if self.toast.is_some() {
                    ctx.send_viewport_cmd_to(toast_vid, ViewportCommand::Screenshot);
                }
                advance = true;
            }
            7 if ms >= 3800 => {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                advance = true;
            }
            _ => {}
        }
        if advance {
            self.shot_stage += 1;
        }
    }

    /// Busy-clock proof (`--selftest` + `XQCPROMPT_SELFTEST_BUSY=1`): enter the real Busy state for 4 s
    /// (no clipboard access) and log the elapsed value every 0.5 s. The pill renders exactly this
    /// value as "改写中 Ns", so the log proves a live clock driven by the monotonic click Instant.
    fn run_busy_selftest(&mut self, ctx: &egui::Context) {
        if self.selftest_phase == 0 && self.started.elapsed() >= Duration::from_millis(300) {
            self.selftest_phase = 1;
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(30));
                let _ = tx.send(Err(String::new()));
            });
            self.busy = Some(Busy { hwnd: 0, title: String::new(), original: String::new(), cancel: llm::CancelToken::new(), writeback: "auto".into(), started: Instant::now(), timeout: 60.0, rx, partial: Arc::new(Mutex::new(String::new())), last_preview: Instant::now() });
        }
        if self.selftest_phase == 1 {
            let Some(b) = self.busy.as_ref() else {
                self.selftest_phase = 2;
                crate::log_line("SELFTEST busy done");
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                return;
            };
            let el = b.started.elapsed().as_secs_f64();
            if el >= 4.0 {
                self.busy = None;
                self.selftest_phase = 2;
                crate::log_line(&format!("SELFTEST busy done frames={}", FRAMES.load(Ordering::Relaxed)));
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                return;
            }
            let bucket = (el * 2.0).floor() as usize;
            if bucket != self.selftest_bucket {
                self.selftest_bucket = bucket;
                crate::log_line(&format!("SELFTEST busy t={el:.2} label=改写中 {:.0}s", el.floor()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_keeps_a_complete_extra_character_for_ellipsis() {
        let mut pending = String::new();
        for input in ["😀".repeat(200), "a".repeat(602) + "中文", "短句".into()] {
            update_preview(&mut pending, &input);
            assert!(pending.len() <= 604);
            assert!(pending.chars().take(151).eq(input.chars().take(151)));
        }
    }

    /// Real Codex geometry measured with UIA: composer box [742,918..1479,1016], edit 713x40.
    #[test]
    fn pill_lands_inside_the_composer_bottom_bar() {
        let wr = win::Rect { left: 0, top: 0, right: 1920, bottom: 1032 };
        let outer = [742, 918, 1479, 1016];
        let pos = composer_pos(outer, wr, 1.0);
        let pad = ui::PILL_PAD as i32;
        let bw = BTN_LOGICAL[0] as i32 - 2 * pad;
        let bh = BTN_LOGICAL[1] as i32 - 2 * pad;
        // Window position includes the transparent pad; the visible pill follows inside it.
        let (vis_l, vis_t) = (pos[0] + pad, pos[1] + pad);
        let (vis_r, vis_b) = (vis_l + bw, vis_t + bh);
        assert!(vis_l >= outer[0] && vis_r <= outer[2], "pill must stay horizontally inside the composer: {vis_l}..{vis_r}");
        assert!(vis_t >= outer[3] - 44 && vis_b <= outer[3], "pill must sit inside the 44px bottom bar: {vis_t}..{vis_b}");
        // Slightly left of the composer centre, in the free slot between the two toolbar groups.
        let centre = (vis_l + vis_r) / 2;
        assert!(centre < (outer[0] + outer[2]) / 2 && centre > (outer[0] + outer[2]) / 2 - 120, "pos={pos:?} centre={centre}");
        // Never leaves the work area.
        assert!(pos[0] >= 8 && pos[1] >= 8 && pos[0] + BTN_LOGICAL[0] as i32 <= 1920 - 8 && pos[1] + BTN_LOGICAL[1] as i32 <= 1032 - 8);
        // Compact: the old pill was 130x38 visible; the new one must be clearly smaller.
        assert!(bw <= 96 && bh <= 30, "pill should be compact, got {bw}x{bh}");
    }
}
