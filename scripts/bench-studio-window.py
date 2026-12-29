"""Compare two isolated release test binaries through a Win32 Studio window.

The baseline is the pre-M4..6 working tree ZIP (including untracked M1..3
sources), or a git revision supplied with --base. Never launches the shell.
With --private-visible a dedicated thread creates a visible window on its own
non-interactive desktop. The user's desktop remains selected throughout.
The default hidden HWND exercises BeginPaint, the offscreen target and BitBlt, but
Windows can skip screen transfer for a fully clipped, invisible window.
full_copy additionally copies the whole back buffer into a visible-size DIB.
Use --prepare-only then --run-only to separate compilation from collection.
"""
import argparse
import io
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import zipfile

HARNESS = r"""
#[test]
fn bench_window() {
    use windows_sys::Win32::{
        System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
        UI::Input::Ime::ImmDisableIME,
    };
    let private = std::env::var("WR_PRIVATE").unwrap() == "1";
    if !private { return measure_window(false); }
    unsafe {
        let name = wide(&format!("WinRustStudioBench-{}-{}", std::process::id(), GetTickCount64()));
        let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS, null());
        assert!(!desktop.is_null());
        let handle = desktop as usize;
        let worker = std::thread::spawn(move || {
            let original = GetThreadDesktop(GetCurrentThreadId());
            assert_ne!(SetThreadDesktop(handle as _), 0);
            ImmDisableIME(GetCurrentThreadId());
            let result = std::panic::catch_unwind(|| measure_window(true));
            assert_ne!(SetThreadDesktop(original), 0);
            result.unwrap();
        }).join();
        assert_ne!(CloseDesktop(desktop), 0);
        worker.unwrap();
    }
}

fn measure_window(visible: bool) {
    unsafe {
        let flags = if visible { WS_VISIBLE | WS_POPUP } else { WS_POPUP };
        let root = std::path::PathBuf::from(std::env::var_os("WR_BENCH_ROOT").unwrap());
        assert_eq!(winrust_common::style::data_dir().unwrap(), root.join("shared"));
        let n: usize = std::env::var("WR_FRAMES").unwrap().parse().unwrap();
        let hi = GetModuleHandleW(null());
        let class = wide("WinRustStudioTestOnly");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: class.as_ptr(), ..zeroed() };
        assert_ne!(RegisterClassW(&wc), 0);
        let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), null(),
            flags, 0, 0, 960, 680, null_mut(), null_mut(), hi, null());
        assert!(!h.is_null());
        assert_eq!(IsWindowVisible(h) != 0, visible);
        let initialized = std::time::Instant::now();
        STUDIO.with_borrow_mut(|s| *s = StudioState { hwnd: h, ..Default::default() });
        let paint = || {
            assert_ne!(InvalidateRect(h, null(), 0), 0);
            SendMessageW(h, WM_PAINT, 0, 0);
            GdiFlush();
        };
        let first = std::time::Instant::now();
        paint();
        let first_us = first.elapsed().as_micros();
        let init_us = initialized.elapsed().as_micros();
        assert!(STUDIO.with_borrow(|s| s.focus.nodes().len()) > 10);
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = 960;
        info.bmiHeader.biHeight = -680;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        assert!(!bmp.is_null() && !bits.is_null());
        let old = SelectObject(dc, bmp);
        for mode in ["full", "full_copy", "expose"] {
            BENCH_DC.set(if mode == "full_copy" { dc } else { null_mut() });
            let force = || { /* invalidate model pixels */ };
            for _ in 0..12 { force(); paint(); }
            let mut times = Vec::new();
            BENCH_RENDERS.store(0, Relaxed);
            for _ in 0..n {
                force();
                let start = std::time::Instant::now();
                paint();
                times.push(start.elapsed().as_nanos());
            }
            let renders = BENCH_RENDERS.load(Relaxed);
            assert_eq!(renders, if mode != "expose" || !RETAINED { n } else { 0 });
            times.sort_unstable();
            let pct_us = |p: usize| times[(n*p).div_ceil(100)-1] as f64 / 1000.;
            eprintln!("mode={mode} frames={n} renders={renders} first_paint_us={first_us} init_and_first_us={init_us} p50_us={:.2} p95_us={:.2} p99_us={:.2}",
                pct_us(50), pct_us(95), pct_us(99));
        }
        assert_ne!(GetPixel(dc, 0, 0), GetPixel(dc, 959, 0));
        SelectObject(dc, old);
        assert_ne!(DeleteObject(bmp), 0);
        assert_ne!(DeleteDC(dc), 0);
        assert_ne!(DestroyWindow(h), 0);
        // Probe whole-window resource ownership after the timed samples.
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetGuiResources, GR_USEROBJECTS, GR_GDIOBJECTS};
        let counts = || [GR_USEROBJECTS, GR_GDIOBJECTS].map(|kind| GetGuiResources(GetCurrentProcess(), kind));
        let cycle = || {
            let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), null(),
                flags, 0, 0, 960, 680, null_mut(), null_mut(), hi, null());
            assert!(!h.is_null() && (IsWindowVisible(h) != 0) == visible);
            STUDIO.with_borrow_mut(|s| *s = StudioState { hwnd: h, ..Default::default() });
            assert_ne!(InvalidateRect(h, null(), 0), 0);
            SendMessageW(h, WM_PAINT, 0, 0);
            assert!(STUDIO.with_borrow(|s| s.focus.nodes().len()) > 10);
            assert_ne!(DestroyWindow(h), 0);
            GdiFlush();
        };
        for _ in 0..2 { cycle(); }
        let [u0, g0] = counts();
        for _ in 0..12 { cycle(); }
        let [u1, g1] = counts();
        eprintln!("mode=resources cycles=12 user_before={u0} user_after={u1} gdi_before={g0} gdi_after={g1}");
        assert_ne!(UnregisterClassW(class.as_ptr(), hi), 0);
    }
}
"""


def snapshot(folder, source):
    if source:
        raw = Path(source)
        if not raw.is_file():
            raw = io.BytesIO(subprocess.check_output(["git", "archive", "--format=zip", source]))
        with zipfile.ZipFile(raw) as archive:
            archive.extractall(folder)
        # Source-only snapshots exclude unchanged binary icon masks.
        masks = Path("plugins/topbar/src/status/system-icons.alpha")
        if not (folder / masks).exists():
            shutil.copyfile(masks, folder / masks)
    else:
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
    text = text[:start] + '\n    Some(std::env::var_os("WR_BENCH_ROOT").unwrap().into())' + text[end:]
    ipc.write_text(text, encoding="utf8")
    settings = folder / "plugins/topbar/src/settings"
    panel = settings / "mod.rs"
    src = panel.read_text(encoding="utf8")
    entry = "pub(super) fn render_studio(state: &mut StudioState, ctx: &mut UiCtx<'_>) {"
    assert src.count(entry) == 1
    counter = "static BENCH_RENDERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);\n"
    counter += r"""
thread_local! { static BENCH_DC: Cell<HDC> = const { Cell::new(null_mut()) }; }
unsafe fn bench_copy(source: HDC) {
    let dc = BENCH_DC.get();
    if !dc.is_null() { assert_ne!(BitBlt(dc, 0, 0, 960, 680, source, 0, 0, SRCCOPY), 0); }
}
"""
    panel.write_text(src.replace(entry, counter + entry + "\n    BENCH_RENDERS.fetch_add(1, Relaxed);"), encoding="utf8")
    retained = "mod frame;" in src
    host = settings / ("frame.rs" if retained else "wnd.rs")
    code = host.read_text(encoding="utf8")
    anchor = "        if BitBlt(display," if retained else "        BitBlt(wdc,"
    assert code.count(anchor) == 1
    copy = "        bench_copy(dc);" if retained else "        bench_copy(mem);"
    host.write_text(code.replace(anchor, copy + "\n" + anchor), encoding="utf8")
    hook = 'if mode != "expose" { STUDIO.with_borrow_mut(|s| s.mark_dirty()); }' if retained else ""
    with (settings / "wnd.rs").open("a", encoding="utf8") as w:
        w.write("\n" + HARNESS.replace("/* invalidate model pixels */", hook).replace("RETAINED", str(retained).lower()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="target/m456-before/source.zip")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--frames", type=int, default=100)
    parser.add_argument("--private-visible", action="store_true")
    stages = parser.add_mutually_exclusive_group()
    stages.add_argument("--prepare-only", action="store_true")
    stages.add_argument("--run-only", action="store_true")
    args = parser.parse_args()
    if min(args.rounds, args.frames) < 1:
        parser.error("rounds and frames must be positive")
    build = runpy.run_path(str(Path(__file__).with_name("bench-interaction.py")))["build_probe"]
    target = Path("target").resolve()
    target.mkdir(exist_ok=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(target / "studio-window-build"), WINRUST_STYLE="win11-dark")
    env["WR_PRIVATE"] = "1" if args.private_visible else "0"
    filename = "studio-window-private.log" if args.private_visible else "studio-window-paired.log"
    with tempfile.TemporaryDirectory(dir=target, prefix="studio-window-") as tmp:
        probes = []
        for label, source in [("before", args.base), ("working", None)]:
            folder = Path(tmp) / label
            cached = target / "studio-window-build" / f"{label}-test.exe"
            if args.run_only:
                (folder / "plugins/topbar").mkdir(parents=True)
                probes.append(folder / "window-test.exe")
                shutil.copyfile(cached, probes[-1])
            else:
                snapshot(folder, source)
                probes.append(build(folder, env))
                if args.prepare_only:
                    shutil.copyfile(probes[-1], cached)
        if args.prepare_only:
            return
        with (target / filename).open("w", encoding="utf8") as log:
            for i in range(args.rounds):
                for probe in probes[::1 if i % 2 == 0 else -1]:
                    root = probe.parent / f"fixture-{i}"
                    (root / "user/WinRust").mkdir(parents=True)
                    (root / "shared").mkdir()
                    isolated = dict(env, WR_BENCH_ROOT=str(root), APPDATA=str(root / "user"),
                                    LOCALAPPDATA=str(root / "user"), WR_FRAMES=str(args.frames),
                                    WINRUST_SHORTCUTS=str(root / "user/WinRust/shortcuts.txt"))
                    cmd = [str(probe), "--nocapture", "--exact", "settings::wnd::bench_window"]
                    result = subprocess.run(cmd, cwd=probe.parent / "plugins/topbar", env=isolated,
                                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
                    lines = result.stdout.decode(errors="replace").splitlines()
                    records = [line[line.index("mode="):] for line in lines if "p95_us=" in line or "mode=resources" in line]
                    if result.returncode or len(records) != 4:
                        raise RuntimeError("\n".join(lines[-25:]))
                    for line in records:
                        record = f"round={i+1} source={probe.parent.name} {line}"
                        print(record, flush=True)
                        print(record, file=log, flush=True)


if __name__ == "__main__":
    main()
