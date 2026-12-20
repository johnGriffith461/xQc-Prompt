"""Non-intrusive smoke tests for xqc-prompt.exe.

Every scenario runs the app on its own freshly created *hidden* desktop with an
isolated LOCALAPPDATA profile, so nothing ever appears on, or interacts with,
the interactive desktop (no mouse/keyboard injection, no focus stealing).

Usage:
    python hidden_smoke.py [path\\to\\xqc-prompt.exe] [scenario ...]

Scenarios: selftest, menu, style, quit, stay, wake, wake_real, settings, click, msettings, shot, busy, all (default)
"""

import ctypes
import ctypes.wintypes as wt
import json
import os
import re
import shutil
import sys
import tempfile
import time

u = ctypes.windll.user32
k = ctypes.windll.kernel32

u.CreateDesktopW.restype = wt.HANDLE
u.CreateDesktopW.argtypes = [wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
u.CloseDesktop.argtypes = [wt.HANDLE]
u.EnumDesktopWindows.argtypes = [wt.HANDLE, ctypes.c_void_p, wt.LPARAM]
u.GetWindowThreadProcessId.argtypes = [wt.HWND, ctypes.POINTER(wt.DWORD)]
u.GetWindowThreadProcessId.restype = wt.DWORD
u.GetWindowTextW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
u.GetClassNameW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
u.GetClientRect.argtypes = [wt.HWND, ctypes.POINTER(wt.RECT)]
u.IsWindowVisible.argtypes = [wt.HWND]
u.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
u.PostThreadMessageW.argtypes = [wt.DWORD, wt.UINT, wt.WPARAM, wt.LPARAM]
u.SendMessageTimeoutW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM, wt.UINT, wt.UINT, ctypes.POINTER(ctypes.c_size_t)]

k.CreateProcessW.restype = wt.BOOL
k.CreateProcessW.argtypes = [wt.LPCWSTR, wt.LPWSTR, ctypes.c_void_p, ctypes.c_void_p, wt.BOOL, wt.DWORD,
                             ctypes.c_void_p, wt.LPCWSTR, ctypes.c_void_p, ctypes.c_void_p]
k.OpenProcess.restype = wt.HANDLE
k.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
k.TerminateProcess.argtypes = [wt.HANDLE, wt.UINT]
k.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
k.WaitForSingleObject.restype = wt.DWORD
k.GetExitCodeProcess.argtypes = [wt.HANDLE, ctypes.POINTER(wt.DWORD)]
k.CloseHandle.argtypes = [wt.HANDLE]

CREATE_UNICODE_ENVIRONMENT = 0x00000400
CREATE_NO_WINDOW = 0x08000000
WM_CLOSE = 0x0010
WM_KEYDOWN = 0x0100
WM_KEYUP = 0x0101
VK_ESCAPE, VK_RETURN, VK_UP, VK_DOWN = 0x1B, 0x0D, 0x26, 0x28

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXE = os.path.join(ROOT, "target", "release", "xqc-prompt.exe")


class STARTUPINFOW(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("lpReserved", wt.LPWSTR), ("lpDesktop", wt.LPWSTR), ("lpTitle", wt.LPWSTR),
                ("dwX", wt.DWORD), ("dwY", wt.DWORD), ("dwXSize", wt.DWORD), ("dwYSize", wt.DWORD),
                ("dwXCountChars", wt.DWORD), ("dwYCountChars", wt.DWORD), ("dwFillAttribute", wt.DWORD),
                ("dwFlags", wt.DWORD), ("wShowWindow", wt.WORD), ("cbReserved2", wt.WORD),
                ("lpReserved2", ctypes.c_void_p), ("hStdInput", wt.HANDLE), ("hStdOutput", wt.HANDLE), ("hStdError", wt.HANDLE)]


class PROCESS_INFORMATION(ctypes.Structure):
    _fields_ = [("hProcess", wt.HANDLE), ("hThread", wt.HANDLE), ("dwProcessId", wt.DWORD), ("dwThreadId", wt.DWORD)]


class Session:
    """One hidden desktop + isolated profile, torn down on exit."""

    def __init__(self, config_overrides=None):
        self.desk_name = "xqc_smoke_%d" % os.getpid()
        self.hdesk = None
        self.procs = []
        self.prof = tempfile.mkdtemp(prefix="xqc_smoke_prof_")
        cfgdir = os.path.join(self.prof, "xQcPrompt")
        os.makedirs(cfgdir)
        cfg = {
            "protocol": "openai", "base_url": "http://127.0.0.1:1/v1", "api_key": "x", "model": "test-model",
            "style": "live", "hotkey": "none", "restrict": True, "allowlist": "codex.exe", "follow": True,
            "configured": True, "prompts_rev": 5,
        }
        cfg.update(config_overrides or {})
        with open(os.path.join(cfgdir, "config.json"), "w", encoding="utf-8") as f:
            json.dump(cfg, f)

    def __enter__(self):
        for _ in range(5):
            self.hdesk = u.CreateDesktopW(self.desk_name, None, None, 0, 0x000F01FF, None)
            if self.hdesk:
                break
            time.sleep(0.2)
        assert self.hdesk, "CreateDesktopW failed"
        return self

    def __exit__(self, *exc):
        for pid, h in list(self.procs):
            if k.WaitForSingleObject(h, 0) != 0:
                k.TerminateProcess(h, 9)
            k.CloseHandle(h)
        if self.hdesk:
            u.CloseDesktop(self.hdesk)
        time.sleep(0.3)
        for _ in range(5):
            try:
                shutil.rmtree(self.prof)
                break
            except OSError:
                time.sleep(0.3)

    # ---- process control ----
    def launch(self, extra_args="", env_extra=None):
        env = dict(os.environ, LOCALAPPDATA=self.prof, XQCPROMPT_SMOKE="1")
        env.update(env_extra or {})
        env = {a: b for a, b in env.items() if b is not None}  # None drops a variable
        envblock = ctypes.create_unicode_buffer("".join(f"{a}={b}\0" for a, b in env.items()) + "\0")
        si = STARTUPINFOW()
        si.cb = ctypes.sizeof(STARTUPINFOW)
        desk = ctypes.create_unicode_buffer("WinSta0\\" + self.desk_name)
        si.lpDesktop = ctypes.cast(desk, wt.LPWSTR)
        pi = PROCESS_INFORMATION()
        cmd = ctypes.create_unicode_buffer(f'"{EXE}" {extra_args}'.strip())
        ok = k.CreateProcessW(EXE, cmd, None, None, False, CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                              ctypes.cast(envblock, ctypes.c_void_p), os.path.dirname(EXE), ctypes.byref(si), ctypes.byref(pi))
        if not ok:
            raise OSError("CreateProcessW failed: %d" % k.GetLastError())
        k.CloseHandle(pi.hThread)
        proc = {"pid": pi.dwProcessId, "h": pi.hProcess}
        self.procs.append((pi.dwProcessId, pi.hProcess))
        return proc

    @staticmethod
    def wait_exit(proc, timeout):
        t0 = time.time()
        while time.time() - t0 < timeout:
            if k.WaitForSingleObject(proc["h"], 100) == 0:
                break
        code = wt.DWORD()
        k.GetExitCodeProcess(proc["h"], ctypes.byref(code))
        exited = k.WaitForSingleObject(proc["h"], 0) == 0
        return exited, code.value, time.time() - t0

    @staticmethod
    def alive(proc):
        return k.WaitForSingleObject(proc["h"], 0) != 0

    # ---- desktop inspection ----
    def windows(self, pid=None):
        out = []

        @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
        def cb(hwnd, lp):
            p = wt.DWORD()
            u.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
            if pid is None or p.value == pid:
                title = ctypes.create_unicode_buffer(256)
                cls = ctypes.create_unicode_buffer(256)
                u.GetWindowTextW(hwnd, title, 256)
                u.GetClassNameW(hwnd, cls, 256)
                out.append({"hwnd": hwnd, "pid": p.value, "title": title.value, "class": cls.value,
                            "visible": bool(u.IsWindowVisible(hwnd))})
            return True

        u.EnumDesktopWindows(self.hdesk, cb, 0)
        return out

    def find(self, pid, title, timeout=0.0):
        t0 = time.time()
        while True:
            for w in self.windows(pid):
                if w["title"].startswith(title):
                    return w
            if time.time() - t0 >= timeout:
                return None
            time.sleep(0.05)

    def find_class(self, cls, timeout=0.0):
        t0 = time.time()
        while True:
            for w in self.windows():
                if w["class"] == cls:
                    return w
            if time.time() - t0 >= timeout:
                return None
            time.sleep(0.05)

    # ---- input to the hidden desktop only (posted messages, never physical input) ----
    @staticmethod
    def menu_key(hwnd, vk):
        """Send a key to the open Win32 menu window (#32768) on the hidden desktop."""
        scan, ext = {VK_ESCAPE: (0x01, 0), VK_RETURN: (0x1C, 0), VK_UP: (0x48, 0x01000000), VK_DOWN: (0x50, 0x01000000)}[vk]
        down = 0x00010001 | (scan << 16) | ext
        u.PostMessageW(hwnd, WM_KEYDOWN, vk, down)
        time.sleep(0.06)
        u.PostMessageW(hwnd, WM_KEYUP, vk, down | 0xC0000000)

    @staticmethod
    def close_window(hwnd):
        u.PostMessageW(hwnd, WM_CLOSE, 0, 0)

    @staticmethod
    def click(hwnd, button="left", fx=0.5, fy=0.5):
        """Click a window at fractional client coordinates using posted mouse messages only
        (no cursor movement, no physical input).

        The three messages are queued back-to-back: on a hidden desktop the system posts a
        WM_MOUSELEAVE right after the (synthetic) move, and it must stay *behind* the button
        messages or egui sees the pointer as gone before the click arrives. Because of that
        synthetic leave, consecutive clicks must use slightly different positions, otherwise the
        repeated WM_MOUSEMOVE is deduplicated and egui still thinks the pointer is gone.
        """
        r = wt.RECT()
        u.GetClientRect(hwnd, ctypes.byref(r))
        x, y = int(r.right * fx), int(r.bottom * fy)
        lp = (((y) & 0xFFFF) << 16) | ((x) & 0xFFFF)
        if button == "left":
            down, up, wp = 0x0201, 0x0202, 0x0001
        else:
            down, up, wp = 0x0204, 0x0205, 0x0002
        u.PostMessageW(hwnd, 0x0200, 0, lp)   # WM_MOUSEMOVE
        u.PostMessageW(hwnd, down, wp, lp)
        u.PostMessageW(hwnd, up, 0, lp)

    # ---- log / config ----
    def log(self):
        p = os.path.join(self.prof, "xQcPrompt", "rust.log")
        if not os.path.exists(p):
            return ""
        with open(p, encoding="utf-8", errors="replace") as f:
            return f.read()

    def config(self):
        p = os.path.join(self.prof, "xQcPrompt", "config.json")
        with open(p, encoding="utf-8") as f:
            return json.load(f)


# ------------------------------------------------------------------ scenarios
def sc_selftest():
    with Session({"style": "steady"}) as s:
        p = s.launch("--selftest")
        exited, code, took = s.wait_exit(p, 15)
        log = s.log()
        ok = exited and code == 0 and "SELFTEST OK" in log
        return ok, f"exit={code} took={took:.1f}s log={log.strip()!r}"


def _menu_scenario(keys, expect_exit=False, expect_style=None, trigger_left=False):
    """Drive the real native context menu through posted right-click + menu keys (no hooks)."""
    with Session({"style": "steady", "follow": False, "pos": [200, 200]}) as s:
        p = s.launch("")
        ov = s.find(p["pid"], "xQcPromptOverlay", 5)
        if not ov:
            return False, "overlay window never appeared"
        time.sleep(1.0)
        s.click(ov["hwnd"], "right")
        pop = s.find_class("#32768", 2.0)
        if not pop:
            return False, f"right-click did not open the native menu alive={s.alive(p)}"
        time.sleep(0.2)
        for vk in keys:
            s.menu_key(pop["hwnd"], vk)
            time.sleep(0.12)
        if expect_exit:
            exited, code, took = s.wait_exit(p, 6)
            ok = exited and code == 0
            detail = f"exit={'%s' % code if exited else 'still running'} took={took:.1f}s alive={s.alive(p)}"
            if not exited:
                k.TerminateProcess(p["h"], 9)
            return ok, detail
        t0 = time.time()
        while time.time() - t0 < 2 and s.find_class("#32768", 0):
            time.sleep(0.05)
        closed = s.find_class("#32768", 0) is None
        time.sleep(0.4)
        style = s.config().get("style")
        ok = closed and s.alive(p) and (expect_style is None or style == expect_style)
        detail = f"menu_closed={closed} style={style} alive={s.alive(p)}"
        if trigger_left:
            s.click(ov["hwnd"], "left", 0.35, 0.4)
            toast = s.find(p["pid"], "xQcPromptToast", 2.5)
            ok = ok and toast is not None
            detail += f" left_click_toast={toast is not None}"
        return ok, detail


def sc_menu():
    return _menu_scenario([VK_ESCAPE], expect_style="steady")


def sc_style():
    # first DOWN lands on the grayed header, second on the first style entry (live); ENTER applies it.
    return _menu_scenario([VK_DOWN, VK_DOWN, VK_RETURN], expect_style="live")


def sc_quit():
    # UP jumps to the last entry (退出 xQc 提示词助手); ENTER must terminate with rc 0.
    return _menu_scenario([VK_UP, VK_RETURN], expect_exit=True)


def sc_stay():
    with Session({"style": "live", "follow": True}) as s:
        p = s.launch("")
        w = s.find(p["pid"], "xQcPromptOverlay", 5)
        if not w:
            return False, "overlay window never appeared"
        time.sleep(4.0)
        w2 = s.find(p["pid"], "xQcPromptOverlay", 0)
        alive = s.alive(p)
        ok = alive and w2 is not None and w2["visible"]
        return ok, f"alive={alive} visible_after_4s={bool(w2 and w2['visible'])}"


def sc_wake():
    with Session({"style": "live", "follow": True}) as s:
        p = s.launch("")
        w = s.find(p["pid"], "xQcPromptOverlay", 5)
        if not w:
            return False, "overlay window never appeared"
        time.sleep(0.8)
        p2 = s.launch("")
        ex2, code2, took2 = s.wait_exit(p2, 5)
        toast = s.find(p["pid"], "xQcPromptToast", 2)
        ok = ex2 and code2 == 0 and toast is not None and s.alive(p)
        return ok, f"second_exit={code2 if ex2 else 'hung'} in {took2:.1f}s toast={toast['title'] if toast else None}"


def sc_wake_real():
    """Production startup path (no XQCPROMPT_SMOKE): the legacy-build probe must not mistake our own
    process for a legacy instance, so a second launch wakes the first via the show event and exits 0.
    Requires that no legacy (pre-4.0) xQcPrompt is currently running on the machine."""
    with Session({"style": "live", "follow": True}) as s:
        p = s.launch("", env_extra={"XQCPROMPT_SMOKE": None})
        w = s.find(p["pid"], "xQcPromptOverlay", 5)
        if not w:
            return False, "overlay never appeared (legacy probe / single-instance check blocked startup)"
        time.sleep(0.8)
        p2 = s.launch("", env_extra={"XQCPROMPT_SMOKE": None})
        ex2, code2, took2 = s.wait_exit(p2, 5)
        toast = s.find(p["pid"], "xQcPromptToast", 2)
        ok = ex2 and code2 == 0 and toast is not None and s.alive(p)
        if not ex2:
            k.TerminateProcess(p2["h"], 9)
        return ok, f"second_exit={code2 if ex2 else 'hung'} in {took2:.1f}s toast={toast['title'] if toast else None}"


def sc_settings():
    with Session({"style": "live", "follow": False}) as s:
        p = s.launch("--settings")
        w = s.find(p["pid"], "xQc 提示词助手 设置", 6)
        if not w:
            return False, "settings window never appeared"
        time.sleep(0.6)
        s.close_window(w["hwnd"])
        time.sleep(1.2)
        still = s.find(p["pid"], "xQc 提示词助手 设置", 0)
        overlay = s.find(p["pid"], "xQcPromptOverlay", 0)
        alive = s.alive(p)
        ok = still is None and overlay is not None and alive
        return ok, f"closed={still is None} overlay={overlay is not None} alive={alive}"


def sc_click():
    """Full interactive path without the selftest hooks: a posted right-click on the overlay must open
    the native menu (Esc dismisses it; keyboard pick switches the style), and a left-click must start
    the optimise path (here it ends in the 'no Codex input' error toast)."""
    with Session({"style": "steady", "follow": False, "pos": [200, 200]}) as s:
        p = s.launch("")
        ov = s.find(p["pid"], "xQcPromptOverlay", 5)
        if not ov:
            return False, "overlay window never appeared"
        time.sleep(1.0)
        # 1) right-click -> menu opens, Esc dismisses without changing anything
        s.click(ov["hwnd"], "right")
        pop = s.find_class("#32768", 2.0)
        if not pop:
            return False, "right-click did not open the native menu"
        time.sleep(0.2)
        s.menu_key(pop["hwnd"], VK_ESCAPE)
        t0 = time.time()
        while time.time() - t0 < 2 and s.find_class("#32768", 0):
            time.sleep(0.05)
        if s.find_class("#32768", 0):
            return False, "Esc did not dismiss the menu"
        if s.config().get("style") != "steady":
            return False, "Esc unexpectedly changed the style"
        # 2) right-click -> menu opens, keyboard picks the first style (xQc 压榨指令 / live)
        s.click(ov["hwnd"], "right", 0.42, 0.45)
        pop = s.find_class("#32768", 2.0)
        if not pop:
            return False, "menu did not reopen on the second right-click"
        time.sleep(0.2)
        for vk in (VK_DOWN, VK_DOWN, VK_RETURN):
            s.menu_key(pop["hwnd"], vk)
            time.sleep(0.12)
        time.sleep(0.5)
        style = s.config().get("style")
        if style != "live":
            return False, f"picking the first style left style={style}"
        # 3) left-click -> optimise path -> error toast (no Codex in front on the hidden desktop)
        s.click(ov["hwnd"], "left", 0.35, 0.4)
        toast = s.find(p["pid"], "xQcPromptToast", 2.5)
        ok = toast is not None and s.alive(p)
        return ok, f"menu+esc ok, style=live ok, left_click_toast={toast is not None}, alive={s.alive(p)}"


def sc_msettings():
    """Real right-click -> keyboard picks '打开设置…' (8th enabled item) -> settings window opens and
    closes cleanly again."""
    with Session({"style": "steady", "follow": False, "pos": [200, 200]}) as s:
        p = s.launch("")
        ov = s.find(p["pid"], "xQcPromptOverlay", 5)
        if not ov:
            return False, "overlay window never appeared"
        time.sleep(1.0)
        s.click(ov["hwnd"], "right")
        pop = s.find_class("#32768", 2.0)
        if not pop:
            return False, "right-click did not open the menu"
        time.sleep(0.2)
        for _ in range(8):
            s.menu_key(pop["hwnd"], VK_DOWN)
            time.sleep(0.08)
        s.menu_key(pop["hwnd"], VK_RETURN)
        w = s.find(p["pid"], "xQc 提示词助手 设置", 2.0)
        if not w:
            return False, "menu item 打开设置 did not open the settings window"
        time.sleep(0.5)
        s.close_window(w["hwnd"])
        time.sleep(1.0)
        closed = s.find(p["pid"], "xQc 提示词助手 设置", 0) is None
        ok = closed and s.find(p["pid"], "xQcPromptOverlay", 0) is not None and s.alive(p)
        return ok, f"opened=True closed={closed} overlay_alive={s.alive(p)}"


def sc_shot():
    """Render every viewport offscreen (--shot) and check that BMP captures were written."""
    with Session({"style": "rage", "follow": False, "pos": [300, 300]}) as s:
        out = tempfile.mkdtemp(prefix="xqc_prompt_shots_")
        p = s.launch(f'--shot "{out}" --settings')
        exited, code, took = s.wait_exit(p, 15)
        files = sorted(f for f in os.listdir(out) if f.endswith(".bmp"))
        ok = exited and code == 0 and len(files) >= 4
        return ok, f"exit={code} took={took:.1f}s shots={len(files)} dir={out}"


def sc_busy():
    """Busy-clock check (--selftest + XQCPROMPT_SELFTEST_BUSY=1): a real 4 s busy cycle must log the
    pill's elapsed value on a live clock (ticks every 0.5 s, labels 0s/1s/2s/3s advance), proving the
    seconds come from wall-clock time since the click and that the overlay keeps repainting."""
    with Session({"style": "steady", "follow": False}) as s:
        p = s.launch("--selftest", env_extra={"XQCPROMPT_SELFTEST_BUSY": "1"})
        exited, code, took = s.wait_exit(p, 15)
        log = s.log()
        stamps = [float(x) for x in re.findall(r"SELFTEST busy t=([0-9.]+)", log)]
        labels = re.findall(r"label=改写中 (\d+)s", log)
        span = (max(stamps) - min(stamps)) if stamps else 0.0
        ok = exited and code == 0 and len(stamps) >= 7 and span >= 2.5 and len(set(labels)) >= 4 and "SELFTEST OK" in log
        return ok, f"exit={code} took={took:.1f}s ticks={len(stamps)} span={span:.2f}s labels={labels}"


SCENARIOS = {
    "selftest": sc_selftest,
    "menu": sc_menu,
    "style": sc_style,
    "quit": sc_quit,
    "stay": sc_stay,
    "wake": sc_wake,
    "wake_real": sc_wake_real,
    "settings": sc_settings,
    "click": sc_click,
    "msettings": sc_msettings,
    "shot": sc_shot,
    "busy": sc_busy,
}


def main(argv):
    global EXE
    args = list(argv[1:])
    if args and args[0].lower().endswith(".exe"):
        EXE = os.path.abspath(args.pop(0))
    names = args or ["all"]
    if names == ["all"]:
        names = list(SCENARIOS)
    if not os.path.exists(EXE):
        print(f"exe not found: {EXE}\nBuild it first (cargo build --release --locked) or pass the installed exe path:\n"
              "  python tools/hidden_smoke.py xQcPrompt.exe all")
        return 2
    failed = 0
    for name in names:
        fn = SCENARIOS[name]
        try:
            ok, detail = fn()
        except Exception as e:  # noqa: BLE001
            ok, detail = False, f"exception: {e!r}"
        print(f"[{'PASS' if ok else 'FAIL'}] {name}: {detail}", flush=True)
        failed += 0 if ok else 1
    print(f"\n{len(names) - failed}/{len(names)} scenarios passed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
