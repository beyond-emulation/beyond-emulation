import ctypes
import subprocess
import sys
from ctypes import wintypes

LIMIT_ACTIVE_PROCESS = 0x8
LIMIT_KILL_ON_CLOSE = 0x2000
EXTENDED = 9
BASIC_ACCOUNTING = 1


class Basic(ctypes.Structure):
    _fields_ = [
        ("PerProcessUserTimeLimit", ctypes.c_int64),
        ("PerJobUserTimeLimit", ctypes.c_int64),
        ("LimitFlags", wintypes.DWORD),
        ("MinimumWorkingSetSize", ctypes.c_size_t),
        ("MaximumWorkingSetSize", ctypes.c_size_t),
        ("ActiveProcessLimit", wintypes.DWORD),
        ("Affinity", ctypes.c_size_t),
        ("PriorityClass", wintypes.DWORD),
        ("SchedulingClass", wintypes.DWORD),
    ]


class Counters(ctypes.Structure):
    _fields_ = [(name, ctypes.c_uint64) for name in ("a", "b", "c", "d", "e", "f")]


class Extended(ctypes.Structure):
    _fields_ = [
        ("Basic", Basic),
        ("Io", Counters),
        ("ProcessMemoryLimit", ctypes.c_size_t),
        ("JobMemoryLimit", ctypes.c_size_t),
        ("PeakProcessMemoryUsed", ctypes.c_size_t),
        ("PeakJobMemoryUsed", ctypes.c_size_t),
    ]


class Accounting(ctypes.Structure):
    _fields_ = [
        ("TotalUserTime", ctypes.c_int64),
        ("TotalKernelTime", ctypes.c_int64),
        ("ThisPeriodTotalUserTime", ctypes.c_int64),
        ("ThisPeriodTotalKernelTime", ctypes.c_int64),
        ("TotalPageFaultCount", wintypes.DWORD),
        ("TotalProcesses", wintypes.DWORD),
        ("ActiveProcesses", wintypes.DWORD),
        ("TotalTerminatedProcesses", wintypes.DWORD),
    ]


kernel = ctypes.WinDLL("kernel32", use_last_error=True)
kernel.CreateJobObjectW.restype = wintypes.HANDLE
kernel.CreateJobObjectW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR]
kernel.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
kernel.QueryInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.c_void_p]
kernel.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
kernel.GetCurrentProcess.restype = wintypes.HANDLE


def fence(limit):
    job = kernel.CreateJobObjectW(None, None)
    if not job:
        raise OSError(ctypes.get_last_error(), "no job object")
    info = Extended()
    info.Basic.LimitFlags = LIMIT_ACTIVE_PROCESS | LIMIT_KILL_ON_CLOSE
    info.Basic.ActiveProcessLimit = limit
    if not kernel.SetInformationJobObject(job, EXTENDED, ctypes.byref(info), ctypes.sizeof(info)):
        raise OSError(ctypes.get_last_error(), "the limit was not accepted")
    if not kernel.AssignProcessToJobObject(job, kernel.GetCurrentProcess()):
        raise OSError(ctypes.get_last_error(), "this process could not be put under the limit")
    return job


def alive(job):
    info = Accounting()
    kernel.QueryInformationJobObject(job, BASIC_ACCOUNTING, ctypes.byref(info), ctypes.sizeof(info), None)
    return info.ActiveProcesses, info.TotalProcesses


def check(limit):
    job = fence(limit)
    asked = limit + 8
    started = []
    refused = 0
    for _ in range(asked):
        try:
            started.append(subprocess.Popen([sys.executable, "-c", "import time; time.sleep(20)"]))
        except OSError:
            refused += 1
    now, _ = alive(job)
    for p in started:
        p.kill()
    print(f"limit {limit}: asked for {asked}, started {len(started)}, refused {refused}, alive at the peak {now} (this runner included)")
    return 0 if now <= limit and refused == asked - len(started) and refused > 0 else 1


def main():
    args = sys.argv[1:]
    if len(args) >= 2 and args[0] == "--check":
        return check(int(args[1]))
    if len(args) < 3 or args[1] != "--" or not args[0].isdigit():
        print("capped.py LIMIT -- COMMAND ARGS..   runs COMMAND; it and everything it starts can never be more than LIMIT processes at once (Windows refuses the next one), and all of them end when it ends\ncapped.py --check LIMIT           shows the limit holding")
        return 2
    job = fence(int(args[0]))
    code = subprocess.call(args[2:])
    now, total = alive(job)
    print(f"capped: limit {args[0]}, {total - 1} processes started in all", file=sys.stderr)
    return code


if __name__ == "__main__":
    sys.exit(main())
