"""Measure an xQcPrompt build without touching the interactive desktop.

Launches the exe on a hidden desktop with an isolated profile, waits for the overlay,
then reports startup time, idle CPU (one core = 100%), working set and private bytes.

Usage:
    python perf_probe.py [path\\to\\xqc-prompt.exe] [seconds=10]
"""
import ctypes
import ctypes.wintypes as wt
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hidden_smoke as hs  # noqa: E402

k = ctypes.windll.kernel32
psapi = ctypes.windll.psapi


class PMC(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("PageFaultCount", wt.DWORD), ("PeakWorkingSetSize", ctypes.c_size_t),
                ("WorkingSetSize", ctypes.c_size_t), ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPagedPoolUsage", ctypes.c_size_t), ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                ("QuotaNonPagedPoolUsage", ctypes.c_size_t), ("PagefileUsage", ctypes.c_size_t),
                ("PeakPagefileUsage", ctypes.c_size_t), ("PrivateUsage", ctypes.c_size_t)]


k.GetProcessTimes.argtypes = [wt.HANDLE, ctypes.POINTER(wt.FILETIME), ctypes.POINTER(wt.FILETIME),
                              ctypes.POINTER(wt.FILETIME), ctypes.POINTER(wt.FILETIME)]
psapi.GetProcessMemoryInfo.argtypes = [wt.HANDLE, ctypes.POINTER(PMC), wt.DWORD]


def _ft(ft):
    return ((ft.dwHighDateTime << 32) | ft.dwLowDateTime) / 1e7


def sample(pid):
    h = k.OpenProcess(0x1000 | 0x0010, False, pid)  # QUERY_LIMITED_INFORMATION | VM_READ
    if not h:
        raise OSError("OpenProcess failed: %d" % k.GetLastError())
    try:
        c, e, kt, ut = wt.FILETIME(), wt.FILETIME(), wt.FILETIME(), wt.FILETIME()
        k.GetProcessTimes(h, ctypes.byref(c), ctypes.byref(e), ctypes.byref(kt), ctypes.byref(ut))
        pmc = PMC()
        pmc.cb = ctypes.sizeof(PMC)
        psapi.GetProcessMemoryInfo(h, ctypes.byref(pmc), pmc.cb)
        return _ft(kt) + _ft(ut), pmc.WorkingSetSize / 1048576.0, pmc.PrivateUsage / 1048576.0
    finally:
        k.CloseHandle(h)


def main(argv):
    args = list(argv[1:])
    if args and args[0].lower().endswith(".exe"):
        hs.EXE = os.path.abspath(args.pop(0))
    seconds = float(args[0]) if args else 10.0
    with hs.Session({"style": "live", "hotkey": "ctrl+shift+x", "follow": True}) as s:
        t0 = time.time()
        p = s.launch("")
        w = s.find(p["pid"], "xQcPromptOverlay", 10)
        startup = (time.time() - t0) * 1000.0
        if not w:
            print("FAIL overlay never appeared")
            return 1
        time.sleep(3.0)  # settle: first frames, badge texture, follow placement
        c0, ws0, pv0 = sample(p["pid"])
        time.sleep(seconds)
        c1, ws1, pv1 = sample(p["pid"])
        cpu_pct = (c1 - c0) / seconds * 100.0
        alive = s.alive(p)
        print(f"exe={os.path.basename(hs.EXE)} startup={startup:.0f}ms idle_cpu={cpu_pct:.3f}% "
              f"working_set={ws1:.1f}MB private={pv1:.1f}MB alive={alive}")
        return 0 if alive else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
