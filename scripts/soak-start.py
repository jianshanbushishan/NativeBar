"""Exercise Start's real Win32 popup in a release test process on a private desktop.

Run python -X utf8 scripts/soak-start.py from the repository root. Uses cached
Cargo dependencies. Temporary source instrumentation redirects all settings,
supplies synthetic DPI inputs and observes icon ownership. Every tenth cycle
fills the async queue just before a catalog refresh. With --studio, every fifth
cycle opens and paints Studio while Start is open. No desktop switch,
product startup, global input or changes to Windows display settings.
"""
import argparse
import os
from pathlib import Path
import runpy
import shutil
import statistics
import subprocess
import tempfile


PROBE = r"""
#[test]
fn soak_start() {
    use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
    unsafe {
        let name = wide(&format!("WinRustStartSoak-{}-{}", std::process::id(), GetTickCount64()));
        let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS, null());
        assert!(!desktop.is_null());
        let handle = desktop as usize;
        let worker = std::thread::spawn(move || {
            assert_ne!(SetThreadDesktop(handle as _), 0);
            windows_sys::Win32::UI::Input::Ime::ImmDisableIME(GetCurrentThreadId());
            run_start();
        }).join();
        assert_ne!(CloseDesktop(desktop), 0);
        worker.unwrap();
    }
}

unsafe fn sample(n: usize, elapsed: u128, mode: &str, dpi: u32, cache: usize) {
    use windows_sys::Win32::System::{Diagnostics::ToolHelp::*, ProcessStatus::*, Threading::*};
    let process = GetCurrentProcess();
    let mut handles = 0;
    assert_ne!(GetProcessHandleCount(process, &mut handles), 0);
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size, ..Default::default() };
    assert_ne!(K32GetProcessMemoryInfo(process, (&raw mut m).cast(), size), 0);
    let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
    let mut threads = 0;
    assert_ne!(Thread32First(snapshot, &mut entry), 0);
    loop {
        if entry.th32OwnerProcessID == std::process::id() { threads += 1; }
        if Thread32Next(snapshot, &mut entry) == 0 { break; }
    }
    assert_ne!(windows_sys::Win32::Foundation::CloseHandle(snapshot), 0);
    println!("cycle={n} ms={elapsed} mode={mode} dpi={dpi} cache={cache} user={} gdi={} handles={handles} private_kib={} threads={threads}",
        GetGuiResources(process, GR_USEROBJECTS), GetGuiResources(process, GR_GDIOBJECTS), m.PrivateUsage / 1024);
}

unsafe fn run_start() {
    use std::time::{Duration, Instant};
    let root = PathBuf::from(std::env::var_os("WR_SOAK_ROOT").unwrap());
    assert_eq!(winrust_common::style::data_dir().unwrap(), root.join("shared"));
    let cycles: usize = std::env::var("WR_CYCLES").unwrap().parse().unwrap();
    let studio = std::env::var("WR_STUDIO").unwrap() == "1";
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    let (mut token, mut input): (usize, GdiplusStartupInput) = (0, zeroed());
    input.GdiplusVersion = 1;
    assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
    let host = CreateWindowExW(0, wide("STATIC").as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), null_mut(), null());
    assert!(!host.is_null());
    BAR.store(host as isize, Relaxed);
    let hi = GetModuleHandleW(null());
    init(hi);
    PREVIEW.store(true, Relaxed);
    let target = wide(&std::env::current_exe().unwrap().to_string_lossy());
    let mut apps = Vec::new();
    for i in 0..96 {
        let name = format!("Soak {:02} {i:02}", i / 12);
        let path = wide(&root.join(format!("{name}.lnk")).to_string_lossy());
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        link.SetPath(PCWSTR(target.as_ptr())).unwrap();
        link.cast::<IPersistFile>().unwrap().Save(PCWSTR(path.as_ptr()), true).unwrap();
        apps.push(AppEntry::new(name, path, false));
    }
    *APPS.lock().unwrap() = std::sync::Arc::new(apps);
    let pump = |ms| {
        let deadline = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < deadline {
            let mut msg: MSG = zeroed();
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            } else {
                std::thread::sleep(Duration::from_millis(4));
            }
        }
    };
    let start = Instant::now();
    sample(0, 0, "initial", 0, 0);
    for n in 1..=cycles {
        let dpi = [96, 120, 144, 192][n % 4];
        super::SOAK_DPI.store(dpi, Relaxed);
        APPS_GEN.fetch_add(1, Release);
        LAST_APPS_LOAD.store(now_ms(), Relaxed);
        show_panel(Kind::Start, None, false, null_mut());
        let h = current_hwnd().unwrap();
        assert!(!h.is_null() && IsWindowVisible(h) != 0 && start_hwnd() == h);
        assert!(!draw::cached_canvas_dc().is_null());
        let mode = match n % 5 {
            0 => { close_now(); "fast" }
            1 => { assert_ne!(DestroyWindow(h), 0); "external" }
            _ => {
                if n % 10 == 3 {
                    for app in APPS.lock().unwrap().iter() {
                        for size in [16, 20, 28] { prefetch_missing(&app.path, size); }
                    }
                    icon_service::soak_full();
                    APPS_GEN.fetch_add(1, Release);
                }
                super::SOAK_DRAWN.store(false, Relaxed);
                preview_type(&format!("Soak {:02}", n % 8));
                pump(350);
                let deadline = Instant::now() + Duration::from_secs(5);
                while !super::SOAK_DRAWN.load(Relaxed) {
                    assert!(Instant::now() < deadline, "icons missing at cycle {n}, dpi {dpi}");
                    pump(20);
                }
                assert_eq!(current_hwnd(), Some(h));
                if studio && n % 5 == 4 {
                    // Exclude SystemSafety, which can start a login-task query.
                    let anchor = winrust_common::ipc::StudioAnchor::from_wparam(n / 5 % 11);
                    crate::settings::open_studio_at(anchor);
                    assert!(current_hwnd().is_none() && start_hwnd().is_null());
                    let (s, _) = crate::settings::soak_studio();
                    assert!(!s.is_null() && crate::settings::is_open());
                    assert_ne!(RedrawWindow(s, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW), 0);
                    assert_eq!(crate::settings::soak_studio(), (s, true));
                    let deadline = Instant::now() + Duration::from_secs(2);
                    while IsWindow(h) != 0 {
                        assert!(Instant::now() < deadline, "Start still fading at cycle {n}");
                        pump(20);
                        sweep_ghost();
                    }
                    SendMessageW(s, WM_CLOSE, 0, 0);
                    assert_eq!(IsWindow(s), 0);
                    assert_eq!(crate::settings::soak_studio(), (null_mut(), false));
                    "studio"
                } else if n % 5 == 2 {
                    panel::close_with(false, true);
                    pump(250);
                    "fade"
                } else {
                    close_now();
                    if n % 10 == 3 { "saturated" } else { "normal" }
                }
            }
        };
        assert!(current_hwnd().is_none() && start_hwnd().is_null() && IsWindow(h) == 0);
        assert!(draw::cached_canvas_dc().is_null());
        GdiFlush();
        sample(n, start.elapsed().as_millis(), mode, dpi, icon_service::soak_closed());
    }
    pump(3000);
    sample(cycles, start.elapsed().as_millis(), "idle", 0, icon_service::soak_closed());
    icon_service::shutdown();
    BAR.store(0, Relaxed);
    assert_ne!(DestroyWindow(host), 0);
    assert_ne!(UnregisterClassW(wide("topbar_fly").as_ptr(), hi), 0);
    windows_sys::Win32::Graphics::GdiPlus::GdiplusShutdown(token);
    windows::Win32::System::Com::CoUninitialize();
    sample(cycles, start.elapsed().as_millis(), "shutdown", 0, icon_service::soak_closed());
}
"""

OBSERVE = r"""
pub(crate) fn soak_closed() -> usize {
    SERVICE.with_borrow(|s| {
        let q = s.work.lock().unwrap();
        assert!(q.pending.is_empty() && q.fifo.is_empty() && q.ready.is_empty());
        assert!(s.start.entries.len() <= CLOSED_CAP);
        s.start.entries.len()
    })
}

pub(crate) fn soak_full() {
    SERVICE.with_borrow(|s| assert_eq!(s.work.lock().unwrap().pending.len(), WORK_CAP));
}

pub(crate) fn soak_ready(generation: u64, path: &[u16], px: i32, handle: HICON) -> bool {
    let key = Key::Image(Source::Start(path.into(), generation), px);
    SERVICE.with_borrow(|s| s.start.entries.get(&key).is_some_and(|entry| entry.icon.raw() == handle))
}
"""

DRAW = r"""if DrawIconEx(dc, ix, iy, ic, icon_size, icon_size, 0, null_mut(), DI_NORMAL) != 0
                            && !q.is_empty() && app.name.starts_with(q.as_str())
                            && icon_service::soak_ready(APPS_GEN.load(Acquire), &app.path, icon_size, ic) {
                            let dpi = crate::fly::SOAK_DPI.load(Relaxed) as i32;
                            if [24, 28, 32].iter().any(|size| icon_size == size * dpi / 96) {
                                crate::fly::SOAK_DRAWN.store(true, Relaxed);
                            }
                        }"""

STUDIO = r"""
pub(crate) fn soak_studio() -> (HWND, bool) {
    STUDIO.with_borrow(|s| (s.hwnd, s.frame.is_some() && !s.focus.nodes().is_empty()))
}
"""


def snapshot(folder):
    names = subprocess.check_output(["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"])
    for name in names.decode().split("\0"):
        if name and Path(name).is_file():
            dest = folder / name
            dest.parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(name, dest)
    ipc = folder / "common/src/ipc.rs"
    text = ipc.read_text(encoding="utf8")
    start = text.index("{", text.index("pub fn sandbox_config_root()")) + 1
    end = text.index("\n}", start)
    ipc.write_text(text[:start] + '\n    Some(std::env::var_os("WR_SOAK_ROOT").unwrap().into())' + text[end:], encoding="utf8")
    src = folder / "plugins/topbar/src"
    with (src / "icon_service.rs").open("a", encoding="utf8") as f:
        f.write(OBSERVE)
    with (src / "fly/open.rs").open("a", encoding="utf8") as f:
        f.write(PROBE)
    with (src / "settings/wnd.rs").open("a", encoding="utf8") as f:
        f.write(STUDIO)
    with (src / "settings/mod.rs").open("a", encoding="utf8") as f:
        f.write("\npub(crate) use wnd::soak_studio;\n")
    with (src / "fly/mod.rs").open("a", encoding="utf8") as f:
        f.write("\nstatic SOAK_DPI: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(96);\n")
        f.write("static SOAK_DRAWN: AtomicBool = AtomicBool::new(false);\n")
    for name, old, new in [
        ("pos.rs", "let live_scale = if !hmon", "let live_scale = if SOAK_DPI.load(Relaxed) != 0 "
         "{ SOAK_DPI.load(Relaxed) as f32 / 96.0 } else if !hmon"),
        ("wnd.rs", "windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hw)", "SOAK_DPI.load(Relaxed)"),
        ("draw/pages/start.rs", "DrawIconEx(dc, ix, iy, ic, icon_size, icon_size, 0, null_mut(), DI_NORMAL);", DRAW),
    ]:
        path = src / "fly" / name
        text = path.read_text(encoding="utf8")
        assert text.count(old) == 1
        path.write_text(text.replace(old, new), encoding="utf8")


def report(log, cycles):
    lines = log.read_text(encoding="utf8").splitlines()
    samples = [dict(pair.split("=") for pair in line.split()) for line in lines if line.startswith("cycle=")]
    if not any("1 passed" in line for line in lines) or len(samples) != cycles + 3:
        raise RuntimeError(f"incomplete test, see {log}")
    # Compare like-for-like windows, covering a full DPI and close-mode rotation.
    # Shell and COM retain process caches. Their warm-up is not a per-cycle leak.
    for start in range(0, cycles, 100):
        block = samples[start + 1:min(start + 100, cycles) + 1]
        stats = []
        for key in ("user", "gdi", "handles", "private_kib", "threads"):
            values = [int(s[key]) for s in block]
            stats.append(f"{key}={statistics.median(values):g}/{max(values)}")
        print(f"cycles {start+1}-{start+len(block)} median/max", *stats)
    print("\n".join(lines[-7:]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cycles", type=int, default=800)
    parser.add_argument("--studio", action="store_true")
    args = parser.parse_args()
    if args.cycles < 5:
        parser.error("at least 5 cycles are required")
    build = runpy.run_path(str(Path(__file__).with_name("bench-interaction.py")))["build_probe"]
    target = Path("target/soak-start").resolve()
    target.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="run-") as tmp:
        folder = Path(tmp)
        snapshot(folder)
        env = dict(os.environ, CARGO_TARGET_DIR=str(target / "build"))
        probe = build(folder, env)
        fixture = folder / "fixture"
        (fixture / "user/WinRust").mkdir(parents=True)
        (fixture / "shared").mkdir()
        env.update(WR_SOAK_ROOT=str(fixture), WR_CYCLES=str(args.cycles), WR_STUDIO=str(int(args.studio)),
                   WINRUST_STYLE="win11-dark",
                   APPDATA=str(fixture / "user"), LOCALAPPDATA=str(fixture / "user"),
                   WINRUST_SHORTCUTS=str(fixture / "user/WinRust/shortcuts.txt"))
        log = target / (folder.name + ".log")
        print(log, flush=True)
        with log.open("w", encoding="utf8") as stream:
            subprocess.run([str(probe), "--exact", "--nocapture", "fly::open::soak_start"],
                           env=env, cwd=folder / "plugins/topbar", stdout=stream, stderr=subprocess.STDOUT,
                           timeout=60 + 2 * args.cycles, check=True)
        report(log, args.cycles)


if __name__ == "__main__":
    main()
