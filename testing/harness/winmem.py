"""Stdlib-only Windows memory helpers (no psutil).

free_ram_mb()            -- physical RAM currently available
commit_free_mb()         -- commit headroom (what really limits a new JVM here)
peak_ws_mb(pid=None)     -- peak working set of a process (default: this one)
PeakSampler(pid)         -- background poller of another process's working set
"""

import ctypes
import ctypes.wintypes as wt
import threading
import time


class MEMORYSTATUSEX(ctypes.Structure):
    _fields_ = [("dwLength", wt.DWORD), ("dwMemoryLoad", wt.DWORD),
                ("ullTotalPhys", ctypes.c_ulonglong), ("ullAvailPhys", ctypes.c_ulonglong),
                ("ullTotalPageFile", ctypes.c_ulonglong), ("ullAvailPageFile", ctypes.c_ulonglong),
                ("ullTotalVirtual", ctypes.c_ulonglong), ("ullAvailVirtual", ctypes.c_ulonglong),
                ("ullAvailExtendedVirtual", ctypes.c_ulonglong)]


class PROCESS_MEMORY_COUNTERS(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("PageFaultCount", wt.DWORD),
                ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t), ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t)]


_k32 = ctypes.WinDLL("kernel32", use_last_error=True)
_psapi = ctypes.WinDLL("psapi", use_last_error=True)
_k32.OpenProcess.restype = wt.HANDLE
_k32.GetCurrentProcess.restype = wt.HANDLE
_k32.CloseHandle.argtypes = [wt.HANDLE]
_k32.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
_psapi.GetProcessMemoryInfo.argtypes = [wt.HANDLE, ctypes.c_void_p, wt.DWORD]


def _status():
    s = MEMORYSTATUSEX()
    s.dwLength = ctypes.sizeof(s)
    _k32.GlobalMemoryStatusEx(ctypes.byref(s))
    return s


def free_ram_mb():
    return _status().ullAvailPhys // (1024 * 1024)


def commit_free_mb():
    return _status().ullAvailPageFile // (1024 * 1024)


def _counters(pid=None):
    c = PROCESS_MEMORY_COUNTERS()
    c.cb = ctypes.sizeof(c)
    if pid is None:
        h = _k32.GetCurrentProcess()
        ok = _psapi.GetProcessMemoryInfo(h, ctypes.addressof(c), c.cb)
    else:
        h = _k32.OpenProcess(0x0400 | 0x0010, False, pid)  # QUERY_INFORMATION | VM_READ
        if not h:
            return None
        try:
            ok = _psapi.GetProcessMemoryInfo(h, ctypes.addressof(c), c.cb)
        finally:
            _k32.CloseHandle(h)
    return c if ok else None


def peak_ws_mb(pid=None):
    c = _counters(pid)
    return round(c.PeakWorkingSetSize / 1048576.0, 1) if c else None


def peak_private_mb(pid=None):
    c = _counters(pid)
    return round(c.PeakPagefileUsage / 1048576.0, 1) if c else None


class PeakSampler:
    """Polls a child process's peak working set until stopped."""

    def __init__(self, pid, interval=0.25):
        self.pid, self.interval, self.peak = pid, interval, 0.0
        self._stop = threading.Event()
        self._t = threading.Thread(target=self._run, daemon=True)
        self._t.start()

    def _run(self):
        while not self._stop.is_set():
            v = peak_ws_mb(self.pid)
            if v:
                self.peak = max(self.peak, v)
            time.sleep(self.interval)

    def stop(self):
        self._stop.set()
        self._t.join(timeout=2)
        return self.peak
