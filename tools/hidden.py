import argparse
import ctypes
import json
import os
import struct
import subprocess
import sys
import threading
import time
from ctypes import wintypes

import psutil
import win32api
import win32con
import win32event
import win32file
import win32gui
import win32job
import win32process
import win32security
import win32service
import win32ui

SOUND_DEVICE_LIBRARIES = ("audioses.dll", "mmdevapi.dll", "wdmaud.drv", "wdmaud2.drv", "dsound.dll", "xaudio2_9.dll", "xaudio2_8.dll")
EVENT_CREATE = 0x8000
EVENT_SHOW = 0x8002
WM_QUIT = 0x0012

user32 = ctypes.WinDLL("user32", use_last_error=True)
ntdll = ctypes.WinDLL("ntdll")
user32.SetProcessDpiAwarenessContext.argtypes = (ctypes.c_void_p,)
user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
HOOK = ctypes.WINFUNCTYPE(None, wintypes.HANDLE, wintypes.DWORD, wintypes.HWND, wintypes.LONG, wintypes.LONG, wintypes.DWORD, wintypes.DWORD)
user32.SetWinEventHook.argtypes = (wintypes.DWORD, wintypes.DWORD, wintypes.HMODULE, HOOK, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD)
user32.SetWinEventHook.restype = wintypes.HANDLE
user32.UnhookWinEvent.argtypes = (wintypes.HANDLE,)
user32.PrintWindow.argtypes = (wintypes.HWND, wintypes.HDC, wintypes.UINT)
user32.GetThreadDesktop.argtypes = (wintypes.DWORD,)
user32.GetThreadDesktop.restype = wintypes.HANDLE
user32.GetUserObjectInformationW.argtypes = (wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD))


def desktop_name(handle):
    text = ctypes.create_unicode_buffer(256)
    needed = wintypes.DWORD()
    if not user32.GetUserObjectInformationW(handle, 2, text, ctypes.sizeof(text), ctypes.byref(needed)):
        return "?"
    return text.value


class Watch(threading.Thread):
    def __init__(self, name, process, kind):
        super().__init__(daemon=True)
        self.desktop, self.process, self.kind = name, process, kind
        self.seen, self.ready, self.fault, self.thread = [], threading.Event(), "", 0

    def run(self):
        try:
            desktop = win32service.OpenDesktop(self.desktop, 0, False, win32con.MAXIMUM_ALLOWED)
            desktop.SetThreadDesktop()
            self.thread = win32api.GetCurrentThreadId()
            call = HOOK(self.on_event)
            hook = user32.SetWinEventHook(EVENT_CREATE, EVENT_SHOW, None, call, self.process, 0, 0)
            if not hook:
                self.fault = f"the hook was refused: {ctypes.get_last_error()}"
            self.ready.set()
            message = wintypes.MSG()
            while user32.GetMessageW(ctypes.byref(message), None, 0, 0) > 0:
                user32.DispatchMessageW(ctypes.byref(message))
            user32.UnhookWinEvent(hook)
        except Exception as fault:
            self.fault = str(fault)
            self.ready.set()

    def on_event(self, hook, event, window, thing, child, thread, when):
        if thing == 0 and window and event in (EVENT_CREATE, EVENT_SHOW):
            try:
                kind = win32gui.GetClassName(window)
            except win32gui.error:
                kind = "gone"
            self.seen.append(("made" if event == EVENT_CREATE else "shown", kind))

    def stop(self):
        if self.thread:
            user32.PostThreadMessageW(self.thread, WM_QUIT, 0, 0)
        self.join(3)


def windows(desktop, process):
    found = []
    try:
        listed = desktop.EnumDesktopWindows()
    except win32service.error:
        return None
    for window in listed:
        try:
            if win32process.GetWindowThreadProcessId(window)[1] == process:
                found.append((window, win32gui.GetClassName(window), win32gui.GetWindowText(window), bool(win32gui.IsWindowVisible(window))))
        except win32gui.error:
            continue
    return found


def libraries(process):
    try:
        return sorted({os.path.basename(win32process.GetModuleFileNameEx(process, part)).lower() for part in win32process.EnumProcessModulesEx(process, 3)})
    except win32process.error:
        return None


def thread_desktops(process):
    try:
        handles = [user32.GetThreadDesktop(thread.id) for thread in psutil.Process(process).threads()]
        return sorted({desktop_name(handle) for handle in handles if handle})
    except psutil.Error:
        return []


def shown_now():
    try:
        return win32service.GetUserObjectInformation(win32service.OpenInputDesktop(0, False, win32con.MAXIMUM_ALLOWED), win32con.UOI_NAME)
    except win32service.error:
        return "the lock or permission screen of Windows"


def processor_times():
    size, answer = 1 << 21, 0xC0000004
    while answer == 0xC0000004:
        room, got = ctypes.create_string_buffer(size), wintypes.ULONG()
        answer = ntdll.NtQuerySystemInformation(5, room, size, ctypes.byref(got)) & 0xFFFFFFFF
        size = got.value + (1 << 18)
    at, following, found = 0, 1, {}
    while following and not answer:
        following, = struct.unpack_from("<I", room, at)
        user, kernel = struct.unpack_from("<qq", room, at + 40)
        length, = struct.unpack_from("<H", room, at + 56)
        text, _, number = struct.unpack_from("<QQQ", room, at + 64)
        found[(number, ctypes.wstring_at(text, length // 2) if text else "System Idle Process")] = (user + kernel) / 1e7
        at += following
    return found


class Load(threading.Thread):
    def __init__(self, seconds):
        super().__init__(daemon=True)
        self.command = ["powershell", "-NoProfile", "-Command",
                        "$ErrorActionPreference='SilentlyContinue'; Get-Counter '\\Processor(_Total)\\% Processor Time','\\Process(msmpeng)\\% Processor Time','\\PhysicalDisk(_Total)\\Disk Read Bytes/sec'"
                        f" -SampleInterval 1 -MaxSamples {seconds} | ForEach-Object {{ $v = @{{}}; $_.CounterSamples | ForEach-Object {{ $v[$_.Path.Split('\\')[-2]] = $_.CookedValue }};"
                        " '{0:HH:mm:ss.fff} {1:F1} {2:F1} {3:F1}' -f $_.Timestamp, $v['processor(_total)'], $v['process(msmpeng)'], $v['physicaldisk(_total)'] }"]
        self.rows, self.process = [], None

    def run(self):
        self.process = subprocess.Popen(self.command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, creationflags=subprocess.CREATE_NO_WINDOW)
        for line in self.process.stdout:
            parts = line.split()
            if len(parts) == 4:
                self.rows.append([parts[0], float(parts[1]), float(parts[2]) / 100, float(parts[3]) / 1e6])

    def stop(self):
        if self.process and self.process.poll() is None:
            self.process.kill()
        self.join(3)


def picture_from_outside(name, process, path):
    result = {}

    def take():
        try:
            desktop = win32service.OpenDesktop(name, 0, False, win32con.MAXIMUM_ALLOWED)
            desktop.SetThreadDesktop()
            own = [w for w in windows(desktop, process) or [] if w[1] == "minifb_window"]
            if not own:
                result["fault"] = "no window"
                return
            window = own[0][0]
            left, top, right, bottom = win32gui.GetClientRect(window)
            width, height = right - left, bottom - top
            source = win32gui.GetDC(window)
            screen = win32ui.CreateDCFromHandle(source)
            memory = screen.CreateCompatibleDC()
            bitmap = win32ui.CreateBitmap()
            bitmap.CreateCompatibleBitmap(screen, width, height)
            memory.SelectObject(bitmap)
            answer = user32.PrintWindow(int(window), int(memory.GetSafeHdc()), 1)
            data = bitmap.GetBitmapBits(True)
            memory.DeleteDC()
            win32gui.ReleaseDC(window, source)
            win32gui.DeleteObject(bitmap.GetHandle())
            from PIL import Image
            image = Image.frombuffer("RGB", (width, height), data, "raw", "BGRX", 0, 1)
            image.save(path)
            result.update(answer=answer, size=(width, height), colours=len(set(image.resize((160, 100), 0).get_flattened_data() if hasattr(image, "get_flattened_data") else image.resize((160, 100), 0).getdata())))
        except Exception as fault:
            result["fault"] = str(fault)

    worker = threading.Thread(target=take)
    worker.start()
    worker.join(10)
    return result or {"fault": "no answer in 10 s"}


def to_png(folder):
    from PIL import Image
    made = 0
    for name in sorted(os.listdir(folder)):
        if name.endswith(".raw"):
            path = os.path.join(folder, name)
            with open(path, "rb") as file:
                width, height = struct.unpack("<II", file.read(8))
                data = file.read()
            Image.frombuffer("RGB", (width, height), data, "raw", "BGRX", 0, 1).save(path[:-4] + ".png")
            os.remove(path)
            made += 1
    return made


def inherited(path):
    security = win32security.SECURITY_ATTRIBUTES()
    security.bInheritHandle = True
    return win32file.CreateFile(path, win32con.GENERIC_WRITE, win32con.FILE_SHARE_READ, security, win32con.CREATE_ALWAYS, 0, None)


def run(options):
    os.makedirs(options.out, exist_ok=True)
    name = f"hidden_{os.getpid()}"
    desktop = win32service.CreateDesktop(name, 0, win32con.MAXIMUM_ALLOWED, None)
    visible_name = "Default"
    visible = win32service.OpenDesktop(visible_name, 0, False, win32con.MAXIMUM_ALLOWED)
    start = win32process.STARTUPINFO()
    start.lpDesktop = f"winsta0\\{name}"
    start.dwFlags = win32con.STARTF_USESTDHANDLES
    log = inherited(os.path.join(options.out, "output.txt"))
    start.hStdOutput = start.hStdError = log
    start.hStdInput = 0
    job = win32job.CreateJobObject(None, "")
    limits = win32job.QueryInformationJobObject(job, win32job.JobObjectExtendedLimitInformation)
    limits["BasicLimitInformation"]["LimitFlags"] = win32job.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    win32job.SetInformationJobObject(job, win32job.JobObjectExtendedLimitInformation, limits)
    before = processor_times()
    load = Load(options.limit)
    load.start()
    flags = win32con.CREATE_NO_WINDOW | win32con.CREATE_SUSPENDED
    command = subprocess.list2cmdline(options.command)
    process, thread, number, _ = win32process.CreateProcess(None, command, None, None, True, flags, None, None, start)
    win32job.AssignProcessToJobObject(job, process)
    watches = [Watch(visible_name, number, "visible"), Watch(name, number, "hidden")]
    for watch in watches:
        watch.start()
        watch.ready.wait(5)
    begun = time.time()
    win32process.ResumeThread(thread)
    samples, seen, sounds, threads, outside, killed = 0, {"visible": [], "hidden": []}, set(), set(), None, False
    screens = {}
    looks = {"visible": [0, 0], "hidden": [0, 0]}
    loaded_most, unread = [], 0
    while win32event.WaitForSingleObject(process, 1000) == win32event.WAIT_TIMEOUT:
        samples += 1
        for kind, place in (("visible", visible), ("hidden", desktop)):
            listed = windows(place, number)
            looks[kind][listed is None] += 1
            for window in listed or []:
                if window[1:] not in seen[kind]:
                    seen[kind].append(window[1:])
        threads.update(thread_desktops(number))
        now_on = shown_now()
        screens[now_on] = screens.get(now_on, 0) + 1
        if samples % 5 == 1:
            loaded = libraries(process)
            if loaded is None:
                unread += 1
            else:
                sounds.update(part for part in loaded if part in SOUND_DEVICE_LIBRARIES)
                loaded_most = max(loaded_most, loaded, key=len)
        if options.picture_at and samples == options.picture_at:
            outside = picture_from_outside(name, number, os.path.join(options.out, "outside.png"))
        if time.time() - begun > options.limit:
            win32process.TerminateProcess(process, 99)
            killed = True
            break
    win32event.WaitForSingleObject(process, 10000)
    took = time.time() - begun
    code = win32process.GetExitCodeProcess(process)
    load.stop()
    after = processor_times()
    for watch in watches:
        watch.stop()
    win32file.CloseHandle(log)
    win32job.TerminateJobObject(job, 98)
    used = sorted(((after[key] - before.get(key, 0), key[1]) for key in after if after[key] - before.get(key, 0) > took * 0.02), reverse=True)
    pictures = to_png(options.out)
    report = {
        "command": command, "started": time.strftime("%H:%M:%S", time.localtime(begun)), "seconds": round(took, 1), "exit": code, "killed_at_limit": killed,
        "desktop_of_the_program": name, "visible_desktop": visible_name, "samples": samples, "looks_done_and_failed": looks, "seconds_each_desktop_was_on_the_screen": screens,
        "windows_on_the_visible_desktop": seen["visible"], "windows_on_the_hidden_desktop": seen["hidden"],
        "events_on_the_visible_desktop": watches[0].seen, "events_on_the_hidden_desktop": watches[1].seen, "watch_faults": [w.fault for w in watches],
        "desktops_of_its_threads": sorted(threads), "sound_device_libraries_loaded": sorted(sounds),
        "libraries_loaded": loaded_most, "library_lists_not_read": unread, "picture_from_outside": outside, "pictures_turned_into_png": pictures,
        "processor_seconds_by_program": [[program, round(seconds, 1)] for seconds, program in used[:16]],
        "load_per_second": load.rows,
    }
    if load.rows:
        for place, title in ((1, "whole_pc_percent"), (2, "defender_cores"), (3, "disk_read_mb_per_s")):
            column = sorted(row[place] for row in load.rows)
            report[title] = {"least": round(column[0], 1), "middle": round(column[len(column) // 2], 1), "most": round(column[-1], 1)}
    with open(os.path.join(options.out, "hidden.json"), "w", encoding="utf-8") as file:
        json.dump(report, file, indent=1)
    short = {key: value for key, value in report.items() if key not in ("load_per_second", "libraries_loaded")}
    print(json.dumps(short, indent=1))
    del desktop
    return 0 if code == 0 and not seen["visible"] and not watches[0].seen and looks["visible"][0] else 1


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", required=True)
    parser.add_argument("--limit", type=int, default=60)
    parser.add_argument("--picture-at", type=int, default=0)
    parser.add_argument("command", nargs=argparse.REMAINDER)
    options = parser.parse_args()
    if options.command and options.command[0] == "--":
        options.command = options.command[1:]
    options.command[0] = os.path.abspath(options.command[0])
    sys.exit(run(options))


if __name__ == "__main__":
    main()
