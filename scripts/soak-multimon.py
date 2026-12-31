"""Stress the current secondary bar and icon worker on Windows.

    python -X utf8 scripts/soak-multimon.py --seconds 240
    python -X utf8 scripts/soak-multimon.py --seconds 15 --inject-draw-failures

Only an isolated source copy is instrumented. A hidden HWND receives callbacks
for 32 hidden app windows on two logical monitors. DPI is injected at the
scale used by the painters. This does not exercise display discovery, work
area reservation, WM_DPICHANGED delivery, or presentation to a physical screen.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from datetime import datetime


SERVICE = r"""
#[cfg(test)]
pub(crate) fn bench_loaded(visible: &[(HWND, i32)]) -> bool {
    SERVICE.with_borrow(|s| {
        s.work.lock().unwrap().pending.is_empty() && visible.iter().all(|&(w, px)| {
            s.windows.get(&Window::of(w)).is_some_and(|meta| {
                let key = Key::Image(Source::App(meta.art.clone()), px);
                s.bar.entries.get(&key).is_some_and(|e| e.icon.0.is_some())
            })
        })
    })
}

#[cfg(test)]
pub(crate) fn soak_counts() -> (usize, usize, usize, usize) {
    SERVICE.with_borrow(|s| {
        let q = s.work.lock().unwrap();
        (s.windows.len(), s.bar.entries.len(), q.pending.len(), q.ready.len())
    })
}
"""

TRACE = r"""
#[cfg(test)]
thread_local! {
    pub(crate) static DRAWS: RefCell<Vec<(i32, i32, i32, usize, bool, usize, [u32; 3])>> = RefCell::new(Vec::new());
    pub(crate) static INJECT: Cell<bool> = const { Cell::new(false) };
}
"""

PROBE = r"""
#[test]
fn soak_secondary() {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::{ProcessStatus::*, Threading::{
        GetCurrentProcess, GetProcessHandleCount, GetGuiResources, GR_GDIOBJECTS, GR_USEROBJECTS,
    }};
    use i18n::style::Side as Edge;
    unsafe {
        let root = std::path::PathBuf::from(std::env::var_os("WR_BENCH_ROOT").unwrap());
        assert_eq!(i18n::style::data_dir().unwrap(), root.join("shared"));
        let seconds = std::env::var("WR_SECONDS").unwrap().parse().unwrap();
        let duration = Duration::from_secs(seconds);
        let inject = std::env::var("WR_INJECT").unwrap() == "1";
        let old_context = SetThreadDpiAwarenessContext(PER_MONITOR_V2 as _);
        assert!(!old_context.is_null());
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let (mut token, mut input): (usize, GdiplusStartupInput) = (0, zeroed());
        input.GdiplusVersion = 1;
        assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
        let resources = || {
            let process = GetCurrentProcess();
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let mut info = PROCESS_MEMORY_COUNTERS_EX { cb: size, ..Default::default() };
            assert_ne!(K32GetProcessMemoryInfo(process, (&raw mut info).cast(), size), 0);
            let mut count = 0;
            assert_ne!(GetProcessHandleCount(process, &mut count), 0);
            [GetGuiResources(process, GR_GDIOBJECTS), GetGuiResources(process, GR_USEROBJECTS),
                count, (info.PrivateUsage / 1024) as u32]
        };
        let window = || {
            let w = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, wide("STATIC").as_ptr(),
                null(), WS_POPUP, 0, 0, 32, 32, null_mut(), null_mut(), null_mut(), null());
            assert!(!w.is_null() && IsWindowVisible(w) == 0);
            w
        };
        let host = window();
        let bar = window();
        crate::BENCH_UI.set(std::thread::current().id()).unwrap();
        icon_service::attach(host);
        opt_vals()[Opt::OwnMonitor as usize].store(1, Relaxed);
        let monitor = MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST);
        let secondary = mon_id(monitor);
        let primary = isize::MIN;
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
        assert_ne!(GetMonitorInfoW(monitor, &mut mi), 0);
        let r = mi.rcMonitor;
        let bounds = [r.left, r.top, r.right, r.bottom];
        assert_eq!(monitor_key(bounds), secondary);
        BARS.set(vec![(bar, bounds)]);
        let windows: Vec<_> = (0..32).map(|_| window()).collect();
        let mut groups = vec![Btn { pin: None, wins: vec![], mon: 0, title: String::new() }];
        let mut ids = HashMap::new();
        for (i, pair) in windows.chunks_exact(2).enumerate() {
            ids.insert(pair[0], primary);
            ids.insert(pair[1], secondary);
            groups.push(Btn { pin: None, wins: pair.to_vec(), mon: 0, title: format!("App {i}") });
        }
        let (buttons, n) = by_monitor(groups, primary, |w| ids[&w]);
        assert_eq!((n, buttons.len()), (17, 33));
        BTNS.set(buttons);
        let list = shown(bar);
        assert_eq!(list, std::iter::once(0).chain(n..33).collect::<Vec<_>>());
        let slot = Cell::new(FrameBuf::EMPTY);
        let wdc = GetDC(bar);
        assert!(!wdc.is_null());
        // Dispatch real READY + timer messages, including sends from the STA.
        let pump = || {
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.hwnd == host && msg.message == icon_service::READY {
                    icon_service::ready(host);
                } else if msg.hwnd == host && msg.message == WM_TIMER && msg.wParam == icon_service::TIMER {
                    icon_service::drain(host);
                } else {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        let start = Instant::now();
        let mut cycle = 0;
        let mut late = 0;
        let mut cancelled = 0;
        let mut frames = 0;
        let mut baseline = None;
        let mut max_wait_ms = 0;
        let mut center_misses = 0;
        let mut blanks = 0;
        let mut failed_draws = 0;
        let mut retries = 0;
        let mut fallbacks = 0;
        let mut injected_pairs = 0;
        let mut left_125 = 0;
        let mut checks = 0;
        eprintln!("\nresources=[GDI, USER, handles, private_KiB] initial={:?}", resources());
        while cycle < 8 || start.elapsed() < duration {
            // Pair each edge with both the late and cancelled completion paths.
            let edge = [Edge::Bottom, Edge::Left, Edge::Top, Edge::Right, Edge::Left][cycle % 5];
            // Use the probe's isolated style directory, never the installed user's settings.
            let path = root.join("shared").join("side.txt");
            i18n::style::write_atomic_bytes(&path, edge.name().as_bytes()).unwrap();
            i18n::style::reload();
            assert_eq!(i18n::style::side(), edge);
            let mut held = None;
            let bar_compact_at_100 = bar_compact_icon();
            for (step, dpi) in [100, 125, 150, 200, 150, 125].into_iter().enumerate() {
                let began = Instant::now();
                let previous_scale = SCALE.replace(dpi as f32 / 100.0);
                clear_icons();
                let axis = if dpi == 200 { 3840 } else if dpi == 150 { 2560 } else { 1920 };
                let cross = sc(48);
                let (width, height) = if vert() { (cross, axis) } else { (axis, cross) };
                assert_ne!(SetWindowPos(bar, null_mut(), 0, 0, width, height,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER), 0);
                assert_eq!(IsWindowVisible(bar), 0);
                let cr = RECT { left: 0, top: 0, right: width, bottom: height };
                let side = right(bar).0.width();
                let row = slots(axis, &list, side);
                assert!(row.windows(2).all(|p| p[0].0 + p[0].1 <= p[1].0));
                for (&(x, w), &index) in row.iter().zip(&list) {
                    assert!(x >= 0 && w > 0 && x + w <= axis - side);
                    assert_eq!(super::layout::hit(bar, x + w / 2), index as i32);
                }
                let visible: Vec<_> = windows.chunks_exact(2).zip(row.iter().skip(1))
                    .map(|(pair, &(_, w))| (pair[1], bar_compact_icon().min(w - sc(6)))).collect();
                assert_eq!(visible.len(), 16);
                let (dc, bits) = frame_buffer(&slot, wdc, width, height, true);
                assert!(!dc.is_null() && !bits.is_null());
                SetBkMode(dc, TRANSPARENT as i32);
                let fonts = bar_fonts();
                let mut paint = |phase: &str| {
                    // Reproduce a single missed ready draw, then exercise the last-resort
                    // system icon in the adjacent slot. No invalid handles are constructed.
                    let force = inject && edge == Edge::Left && dpi == 125 && phase == "ready";
                    icon_contrast::INJECT.set(force);
                    paint::apps_damage::begin(bar, cr, bar_alpha());
                    let old = SelectObject(dc, fonts[0]);
                    background(dc, cr);
                    nativebar_common::dwrite::begin_text_frame(dc, width, height);
                    if vert() { vertical::paint_vert(bar, dc, cr, fonts); }
                    else { paint_horiz(bar, dc, cr, fonts); }
                    nativebar_common::dwrite::finish_text_frame();
                    paint::apps_damage::finish(bar, true);
                    SelectObject(dc, old);
                    assert_ne!(GdiFlush(), 0);
                    frames += 1;
                    if edge == Edge::Left && dpi == 125 { left_125 += 1; }
                    let pixels = std::slice::from_raw_parts(bits, (width * height) as usize);
                    let pixel = |x: i32, y: i32| pixels[(y * width + x) as usize] & 0xffffff;
                    // Read the actual DrawIconEx footprint, including odd-size rounding.
                    // The old and new sizes can share an HICON while a result is held.
                    icon_contrast::DRAWS.with_borrow_mut(|draws| {
                        assert_eq!(draws.len(), visible.len(), "cycle={cycle} step={step} phase={phase}");
                        let shared = draws.iter().all(|d| d.3 == draws[0].3);
                        if force {
                            assert!(draws[0].5 >= 2 && draws[1].5 == 3);
                            injected_pairs += 1;
                        }
                        for (i, (x, y, size, icon, ok, attempts, err)) in draws.drain(..).enumerate() {
                            let (app, expected) = visible[i];
                            let (start, w) = row[i + 1];
                            assert_eq!(size, expected);
                            let (axis, across) = if vert() { (y, x) } else { (x, y) };
                            assert!(axis >= start && axis + size <= start + w && across >= 0 && across + size <= cross);
                            checks += 1;
                            let bg = if vert() { pixel(cross / 2, start) } else { pixel(start, cross / 2) };
                            let ink = |u| (axis..axis+size).any(|t| {
                                if vert() { pixel(u, t) != bg } else { pixel(t, u) != bg }
                            });
                            let miss = !ink(cross / 2);
                            if miss || attempts > 1 || !ok {
                                let rows = (across..across+size).filter(|&u| ink(u)).count();
                                center_misses += usize::from(miss);
                                blanks += usize::from(rows == 0);
                                retries += usize::from(attempts > 1);
                                fallbacks += usize::from(attempts > 2);
                                failed_draws += usize::from(!ok);
                                if center_misses + retries <= 40 || !ok || rows == 0 {
                                    eprintln!("cycle={cycle} step={step} dpi={dpi} edge={edge:?} phase={phase} frame={frames} index={} hwnd={app:?} rect={x},{y},{size} ink_rows={rows} hicon={icon:x} shared={shared} attempts={attempts} injected={} draw={ok} error={err:?} bg={bg:x} service={:?}", i + 1, force && i < 2, icon_service::soak_counts());
                                }
                            }
                        }
                    });
                };
                paint("first");
                let timeout = || assert!(began.elapsed() < Duration::from_secs(10),
                    "cycle={cycle} dpi={dpi} service={:?}", icon_service::soak_counts());
                if step == 1 {
                    // An earlier size must remain usable while the STA renders.
                    assert_eq!(icon_service::soak_counts().2, 1);
                    assert_eq!(icon_service::window(visible[0].0, visible[0].1).handle(),
                        icon_service::window(visible[0].0, bar_compact_at_100).handle());
                    // Wait for completion but deliberately withhold its UI message.
                    while icon_service::soak_counts().3 == 0 {
                        timeout();
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    held = Some(visible.clone());
                } else {
                    if step == 2 && cycle % 2 == 1 {
                        icon_service::size_changed();
                        assert_eq!(icon_service::soak_counts(), (16, 1, 0, 0));
                        held.take();
                        cancelled += 1;
                        paint("cancel");
                    }
                    while !icon_service::bench_loaded(&visible) {
                        timeout();
                        pump();
                        if icon_service::soak_counts().2 == 0 { paint("drain"); }
                    }
                    if let Some(earlier) = held.take() {
                        assert!(icon_service::bench_loaded(&earlier));
                        late += 1;
                    }
                    paint("ready");
                    max_wait_ms = max_wait_ms.max(began.elapsed().as_millis());
                }
                assert_eq!(shown(bar), list);
                assert_eq!(i18n::style::side(), edge);
                SCALE.set(previous_scale);
            }
            assert_eq!(icon_service::soak_counts(), (16, 4, 0, 0));
            for &w in &windows { icon_service::forget_window(w); }
            assert_eq!(icon_service::soak_counts(), (0, 0, 0, 0));
            slot.replace(FrameBuf::EMPTY).release();
            paint::apps_damage::forget(bar);
            assert_ne!(GdiFlush(), 0);
            cycle += 1;
            let sample = resources();
            if cycle == 8 { baseline = Some(sample); }
            if cycle <= 8 || cycle % 25 == 0 {
                eprintln!("cycle={cycle} elapsed_ms={} frames={frames} resources={sample:?}", start.elapsed().as_millis());
            }
        }
        let end = resources();
        let warm = baseline.unwrap();
        icon_service::shutdown();
        assert_ne!(ReleaseDC(bar, wdc), 0);
        BARS.take();
        BTNS.take();
        for w in windows.into_iter().chain([bar, host]) { assert_ne!(DestroyWindow(w), 0); }
        windows_sys::Win32::Graphics::GdiPlus::GdiplusShutdown(token);
        windows::Win32::System::Com::CoUninitialize();
        SetThreadDpiAwarenessContext(old_context);
        eprintln!("elapsed_ms={} cycles={cycle} transitions={} frames={frames} left_125={left_125} checks={checks} late={late} cancelled={cancelled} center_misses={center_misses} blanks={blanks} retries={retries} fallbacks={fallbacks} failed_draws={failed_draws} injected_pairs={injected_pairs} max_wait_ms={max_wait_ms} warm={warm:?} end={end:?} closed={:?}",
            start.elapsed().as_millis(), cycle * 6 - 1, resources());
        assert_eq!(inject, injected_pairs > 0);
        assert_eq!((blanks, failed_draws), (0, 0));
        assert!(end[0] <= warm[0] + 4 && end[1] <= warm[1] + 4 && end[2] <= warm[2] + 16);
    }
}
"""


def snapshot_and_build(folder, env):
    names = subprocess.check_output(["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"])
    for name in names.decode().split("\0"):
        if name and Path(name).is_file():
            out = folder / name
            out.parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(name, out)
    second = folder / "apps/bar/src/second"
    with (second.parent / "icon_service.rs").open("a", encoding="utf8") as stream:
        stream.write(SERVICE)
    with (second.parent / "main.rs").open("a", encoding="utf8") as stream:
        stream.write("\nstatic BENCH_UI: std::sync::OnceLock<std::thread::ThreadId> = std::sync::OnceLock::new();\n")
    for module, fns in (("icons", ["item_icon"]), ("win_icon", ["inspect_window", "window_copy"]),
                        ("msix", ["win_aumid", "win_relaunch_icon", "relaunch_icon"])):
        path = second.parent / "apps" / (module + ".rs")
        text = path.read_text(encoding="utf8")
        for fn_name in fns:
            offset = text.index("{", text.index("unsafe fn " + fn_name + "(")) + 1
            guard = f'\n    assert_ne!(crate::BENCH_UI.get(), Some(&std::thread::current().id()), "UI called {fn_name}");'
            text = text[:offset] + guard + text[offset:]
        path.write_text(text, encoding="utf8")
    with (second / "draw.rs").open("a", encoding="utf8") as stream:
        stream.write(PROBE)
    contrast = folder / "apps/bar/src/icon_contrast.rs"
    text = contrast.read_text(encoding="utf8")
    call = """draw_app(preferred(icon, size, false), icon, |actual| {
        DrawIconEx(dc, x, y, actual, size, size, 0, null_mut(), DI_NORMAL) != 0
    });"""
    assert text.count(call) == 1
    text = text.replace(call, """let first = preferred(icon, size, false);
    let (mut attempts, mut errors, mut ok) = (0, [0u32; 3], false);
    let forced = if INJECT.get() {
        DRAWS.with_borrow(|v| match v.len() { 0 => 1, 1 => 2, _ => 0 })
    } else { 0 };
    draw_app(first, icon, |actual| {
        windows_sys::Win32::Foundation::SetLastError(0);
        ok = attempts >= forced && DrawIconEx(dc, x, y, actual, size, size, 0, null_mut(), DI_NORMAL) != 0;
        if !ok { errors[attempts] = windows_sys::Win32::Foundation::GetLastError(); }
        attempts += 1;
        ok
    });
    DRAWS.with_borrow_mut(|v| v.push((x, y, size, first as usize, ok, attempts, errors)));""")
    contrast.write_text(text + TRACE, encoding="utf8")
    ipc = folder / "common/src/ipc.rs"
    text = ipc.read_text(encoding="utf8")
    start = text.index("{", text.index("pub fn sandbox_config_root()")) + 1
    end = text.index("\n}", start)
    ipc.write_text(text[:start] + '\n    Some(std::env::var_os("WR_BENCH_ROOT").unwrap().into())'
                   + text[end:], encoding="utf8")
    cmd = ["cargo", "test", "--offline", "--locked", "--release", "--manifest-path",
           str(folder / "Cargo.toml"), "-p", "NativeBar", "--bin", "NativeBar",
           "--no-run", "--message-format=json-render-diagnostics", "-j", "3"]
    artifacts = [json.loads(line) for line in subprocess.check_output(cmd, env=env).splitlines()]
    executable, = [m["executable"] for m in artifacts
                   if m.get("reason") == "compiler-artifact" and m.get("executable")
                   and m["profile"]["test"] and m["target"]["name"] == "NativeBar"]
    return shutil.copyfile(executable, folder / "secondary-test.exe")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seconds", default=240, type=int)
    parser.add_argument("--inject-draw-failures", action="store_true",
                        help="simulate one and two missed calls on adjacent 125%% left-edge buttons")
    args = parser.parse_args()
    if args.seconds < 0:
        parser.error("seconds must be nonnegative")
    target = Path("target").resolve()
    target.mkdir(exist_ok=True)
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    mode = "inject-" if args.inject_draw_failures else ""
    log = target / f"soak-multimon-{mode}{args.seconds}s-{stamp}.log"
    with tempfile.TemporaryDirectory(dir=target, prefix="soak-multimon-") as tmp:
        root = Path(tmp)
        (root / "user/NativeBar").mkdir(parents=True)
        (root / "shared").mkdir()
        env = dict(os.environ, WR_BENCH_ROOT=str(root), WR_SECONDS=str(args.seconds),
                   WR_INJECT=str(int(args.inject_draw_failures)),
                   APPDATA=str(root / "user"), LOCALAPPDATA=str(root / "user"),
                   NATIVEBAR_SHORTCUTS=str(root / "user/NativeBar/shortcuts.txt"),
                   CARGO_TARGET_DIR=str(target / "interaction-build"))
        folder = root / "source"
        probe = snapshot_and_build(folder, env)
        cmd = [str(probe), "--nocapture", "--test-threads=1", "--exact", "second::draw::soak_secondary"]
        print(log, flush=True)
        with log.open("x", encoding="utf8") as stream:
            run = subprocess.run(cmd, cwd=folder, env=env, timeout=args.seconds + 60,
                                 stdout=stream, stderr=subprocess.STDOUT)
        result = log.read_text(encoding="utf8")
        print(result[-1100:])
        if run.returncode or "1 passed" not in result:
            raise SystemExit(1)


if __name__ == "__main__":
    main()
