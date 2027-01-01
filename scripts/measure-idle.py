"""Sample the active NativeBar without changing the working set or posting UI messages."""
import argparse
import ctypes as ct
from ctypes import wintypes as wt
import csv
import mmap
import time
from pathlib import Path

kernel = ct.WinDLL("kernel32", use_last_error=True)
user = ct.WinDLL("user32", use_last_error=True)
psapi = ct.WinDLL("psapi", use_last_error=True)
kernel.OpenProcess.restype = wt.HANDLE
kernel.OpenThread.restype = wt.HANDLE
user.FindWindowW.restype = wt.HWND
kernel.GetTickCount64.restype = ct.c_uint64
SIZE = ct.c_size_t
PAGE = mmap.PAGESIZE

class Memory(ct.Structure):
    _fields_ = [("cb", wt.DWORD), ("faults", wt.DWORD)] + [
        (field, SIZE) for field in ("peak", "ws", "peak_paged", "paged", "peak_np", "np", "pf", "peak_pf", "commit")]

def check(value):
    if not value:
        raise ct.WinError(ct.get_last_error())
    return value

def owner():
    hwnd = wt.HWND(check(user.FindWindowW("NativeBar", None)))
    pid = wt.DWORD()
    tid = check(user.GetWindowThreadProcessId(hwnd, ct.byref(pid)))
    return pid.value, tid

def sample(proc, thread, pages):
    memory = Memory(cb=ct.sizeof(Memory))
    times = (ct.c_ulonglong * 4)()
    check(kernel.GetProcessTimes(proc, *(ct.byref(times, i * 8) for i in range(4))))
    cycles, ui = ct.c_ulonglong(), ct.c_ulonglong()
    check(kernel.QueryProcessCycleTime(proc, ct.byref(cycles)))
    check(kernel.QueryThreadCycleTime(thread, ct.byref(ui)))
    check(psapi.GetProcessMemoryInfo(proc, ct.byref(memory), memory.cb))
    check(psapi.QueryWorkingSet(proc, pages, ct.sizeof(pages)))
    private = sum(1 for page in pages[1:pages[0]+1] if not page & 0x100)
    io = (ct.c_ulonglong * 6)()
    check(kernel.GetProcessIoCounters(proc, io))
    count = wt.DWORD()
    check(kernel.GetProcessHandleCount(proc, ct.byref(count)))
    last = (wt.DWORD * 2)(8, 0)
    idle = ((kernel.GetTickCount64() - last[1]) & 0xffffffff) if user.GetLastInputInfo(last) else -1
    studio = user.FindWindowW("NativeBarStudio", None)
    return dict(cpu_ms=(times[2]+times[3])/10000, kernel_ms=times[2]/10000,
                cycles=cycles.value, ui_cycles=ui.value, private_resident=private*PAGE,
                working_set=memory.ws, private_commit=memory.commit, faults=memory.faults,
                reads=io[0], writes=io[1], other_io=io[2], handles=count.value,
                gdi=user.GetGuiResources(proc, 0), user=user.GetGuiResources(proc, 1),
                studio=int(bool(studio)), minimized=int(bool(studio and user.IsIconic(wt.HWND(studio)))),
                input_idle_ms=idle, panel=int(bool(user.FindWindowW("NativeBar_fly", None))))

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("--seconds", type=int, default=600)
    parser.add_argument("--every", type=int, default=5)
    args = parser.parse_args()
    if args.seconds < 1 or args.every < 1:
        parser.error("positive intervals required")
    pid, tid = owner()
    proc = wt.HANDLE(check(kernel.OpenProcess(0x410, False, pid)))
    thread = None
    try:
        thread = wt.HANDLE(check(kernel.OpenThread(0x800, False, tid)))
        path = ct.create_unicode_buffer(32768)
        size = wt.DWORD(len(path))
        check(kernel.QueryFullProcessImageNameW(proc, 0, path, ct.byref(size)))
        if Path(path.value).name.lower() != "nativebar.exe":
            raise RuntimeError("unexpected window owner")
        pages = (SIZE * 262144)()
        start = time.perf_counter()
        with args.log.open("x", newline="", encoding="utf-8") as out:
            for tick in range(0, args.seconds + args.every, args.every):
                time.sleep(max(0, start + min(tick, args.seconds) - time.perf_counter()))
                if owner() != (pid, tid):
                    raise RuntimeError("bar changed during observation")
                row = dict(pid=pid, seconds=round(time.perf_counter()-start, 4), **sample(proc, thread, pages))
                if not tick:
                    writer = csv.DictWriter(out, fieldnames=row.keys())
                    writer.writeheader()
                writer.writerow(row)
                out.flush()
                if tick % 60 == 0:
                    print(row, flush=True)
    finally:
        if thread:
            kernel.CloseHandle(thread)
        kernel.CloseHandle(proc)

if __name__ == "__main__":
    main()
