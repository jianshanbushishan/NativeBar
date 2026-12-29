"""Benchmark secondary-bar painting on Windows without starting the desktop shell.

Run from the repository root with cached Cargo dependencies:
    python -X utf8 scripts/bench-multimon.py --base target/m456-before/source.zip --rounds 3

Only disposable copies receive probes. Real hidden STATIC windows belonging to
the test process stand in for 16 app groups split across two logical monitors.
The primary is 1920x1080 at 100%. Only secondary horizontal content is drawn
to a DIB. Neither DWM presentation nor physical monitor discovery is timed.
The legacy model already has primary icons. M4 starts cold, measures the first
fallback paint, then pumps completions until every visible window has a cached
image at its target size. All test windows belong to one executable, so M4
can share its image. No shell extraction is allowed on the M4 UI thread.
"""
import argparse
import io
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import tempfile
import zipfile


PROBE = r"""
#[test]
fn bench_secondary() {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::{ProcessStatus::*, Threading::{GetCurrentProcess, GetProcessTimes}};
    let cpu = || unsafe {
        let [mut c, mut e, mut kernel, mut user]: [FILETIME; 4] = zeroed();
        assert_ne!(GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut kernel, &mut user), 0);
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        (ticks(kernel) + ticks(user)) / 10
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let (mut token, mut input): (usize, GdiplusStartupInput) = (0, zeroed());
        input.GdiplusVersion = 1;
        assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
        let dpi: i32 = std::env::var("BENCH_DPI").unwrap().parse().unwrap();
        let (width, height) = if dpi == 150 { (2560, 1440) } else { (1920, 1080) };
        // SET_BASE
        SCALE.set(dpi as f32 / 100.0);
        opt_vals()[Opt::OwnMonitor as usize].store(1, Relaxed);
        let cr = RECT { left: 0, top: 0, right: width, bottom: sc(48) };
        let window = || {
            let w = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, wide("STATIC").as_ptr(),
                null(), WS_POPUP, 0, 0, width, cr.bottom, null_mut(), null_mut(), null_mut(), null());
            assert!(!w.is_null() && IsWindowVisible(w) == 0);
            w
        };
        let bar = window();
        BARS.set(vec![(bar, [1920, 0, 1920 + width, height])]);
        // Give the simulated secondary the hidden bar's actual monitor ID so
        // production shown() still performs its Win32 lookup and selection.
        let secondary = mon_id(MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST));
        assert_ne!(secondary, 0);
        let primary = isize::MIN;
        assert_ne!(secondary, primary);
        // INIT_ICONS
        let windows: Vec<_> = (0..32).map(|_| window()).collect();
        let mut groups = vec![Btn { pin: None, wins: vec![], /* ICON */ mon: 0, title: String::new() }];
        let mut ids = HashMap::new();
        for (i, pair) in windows.chunks_exact(2).enumerate() {
            ids.insert(pair[0], primary);
            ids.insert(pair[1], secondary);
            // LEGACY_META
            groups.push(Btn { pin: None, wins: pair.to_vec(), /* ICON */ mon: 0, title: format!("App {i}") });
        }
        let split = || by_monitor(groups.clone(), primary, |w| ids[&w]);
        let (btns, n) = split();
        assert_eq!((n, btns.len()), (17, 33));
        for (i, pair) in windows.chunks_exact(2).enumerate() {
            assert_eq!(btns[1+i].wins, [pair[0]]);
            assert_eq!(btns[n+i].wins, [pair[1]]);
        }
        BTNS.set(btns);
        let list = shown(bar);
        assert_eq!(list, std::iter::once(0).chain(n..33).collect::<Vec<_>>());
        let side = right(bar).0.width();
        let row = slots(width, &list, side);
        assert!(row.windows(2).all(|p| p[0].0 + p[0].1 <= p[1].0));
        assert!(row.iter().all(|&(x,w)| x >= 0 && w > 0 && x + w <= width - side));

        let slot = Cell::new(FrameBuf::EMPTY);
        let wdc = GetDC(bar);
        let (dc, bits) = frame_buffer(&slot, wdc, width, cr.bottom, true);
        assert!(!dc.is_null() && !bits.is_null());
        SetBkMode(dc, TRANSPARENT as i32);
        let fonts = bar_fonts();
        let paint = || {
            // BEGIN_FRAME
            let old = SelectObject(dc, fonts[0]);
            fill(dc, cr, pal().bg, 0);
            winrust_common::dwrite::begin_text_frame(dc, width, cr.bottom);
            paint_horiz(bar, dc, cr, fonts);
            winrust_common::dwrite::finish_text_frame();
            // END_FRAME
            SelectObject(dc, old);
            assert_ne!(GdiFlush(), 0);
        };
        let start = Instant::now();
        paint();
        let first = start.elapsed().as_micros();
        // WAIT_FOR_ICONS
        let ready = start.elapsed().as_micros();
        for _ in 0..10 { paint(); }
        let pixels = std::slice::from_raw_parts(bits, (width * cr.bottom) as usize);
        for &(x, w) in row.iter().skip(1) {
            let mid = (cr.bottom / 2 * width + x) as usize;
            assert!(pixels[mid..mid+w as usize].iter().any(|p| p & 0xffffff != pixels[mid] & 0xffffff));
        }
        let mut samples = Vec::with_capacity(500);
        let cpu0 = cpu();
        for _ in 0..500 {
            let t = Instant::now();
            paint();
            samples.push(t.elapsed().as_nanos());
        }
        let cpu_us = cpu() - cpu0;
        samples.sort_unstable();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size, ..Default::default() };
        assert_ne!(K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut m).cast(), size), 0);
        let t = Instant::now();
        for _ in 0..10000 { std::hint::black_box(split()); }
        let split_ns = t.elapsed().as_nanos() / 10000;
        eprintln!("\nsecondary dpi={dpi} width={width} first_us={first} icons_ready_us={ready} p50_ns={} p95_ns={} cpu_500_us={cpu_us} private_kib={} ws_kib={} clone_split_ns={split_ns}",
            samples[249], samples[474], m.PrivateUsage/1024, m.WorkingSetSize/1024);
        // RELEASE_ICONS
        slot.get().release();
        ReleaseDC(bar, wdc);
        for w in windows.into_iter().chain([bar]) { DestroyWindow(w); }
        windows_sys::Win32::Graphics::GdiPlus::GdiplusShutdown(token);
        windows::Win32::System::Com::CoUninitialize();
    }
}
"""

LEGACY_META = r"""
            for &w in pair {
                META.with_borrow_mut(|m| m.insert(w as usize, (std::process::id(), 1, String::new(), icon)));
            }
"""

SERVICE_PROBE = r"""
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
"""

SERVICE_WAIT = r"""
        let visible: Vec<_> = windows.chunks_exact(2).zip(row.iter().skip(1))
            .map(|(pair, &(_, bw))| (pair[1], bar_compact_icon().min(bw - sc(6)))).collect();
        assert_eq!(visible.len(), 16);
        while !icon_service::bench_loaded(&visible) {
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.hwnd == bar && msg.message == icon_service::READY {
                    icon_service::drain(bar);
                    // The first metadata batch enables the actual image requests.
                    if !icon_service::bench_loaded(&visible) { paint(); }
                } else {
                    DispatchMessageW(&msg);
                }
            }
            assert!(start.elapsed() < Duration::from_secs(15), "service icons not ready");
            std::thread::yield_now();
        }
"""

WAIT = r"""
        if dpi != 100 {
            loop {
                // Dispatch sent messages (notably WM_GETICON) to our hidden windows.
                let mut msg: MSG = zeroed();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
                icons_ready();
                if super::icons::bench_loaded() == 16 { break; }
                assert!(start.elapsed() < Duration::from_secs(15), "missing secondary icons");
                std::thread::yield_now();
            }
        }
"""


def snapshot(dst, revision):
    if revision:
        source = Path(revision)
        if not source.is_file():
            source = io.BytesIO(subprocess.check_output(["git", "archive", "--format=zip", revision]))
        with zipfile.ZipFile(source) as archive:
            archive.extractall(dst)
    else:
        names = subprocess.check_output(["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"])
        for name in names.decode().split("\0"):
            if name and Path(name).is_file():
                out = dst / name
                out.parent.mkdir(exist_ok=True, parents=True)
                shutil.copyfile(name, out)
    second = dst / "plugins/topbar/src/second"
    # Source-only zip snapshots omit this static include_bytes! dependency.
    mask = Path("plugins/topbar/src/status/system-icons.alpha")
    if not (dst / mask).exists():
        shutil.copyfile(mask, dst / mask)
    icons = second / "icons.rs"
    service = second.parent / "icon_service.rs"
    probe = PROBE
    if (second.parent / "paint/apps_damage.rs").exists():
        probe = probe.replace("// BEGIN_FRAME", "paint::apps_damage::begin(bar, cr, bar_alpha());")
        probe = probe.replace("// END_FRAME", "paint::apps_damage::finish(bar, true);")
    if service.exists():
        with service.open("a", encoding="utf8") as stream:
            stream.write(SERVICE_PROBE)
        probe = probe.replace("// INIT_ICONS", """
        crate::BENCH_UI.set(std::thread::current().id()).unwrap();
        icon_service::attach(bar);""")
        probe = probe.replace("// WAIT_FOR_ICONS", SERVICE_WAIT)
        probe = probe.replace("// RELEASE_ICONS", "icon_service::shutdown();")
        with (second.parent / "main.rs").open("a", encoding="utf8") as stream:
            stream.write("\nstatic BENCH_UI: std::sync::OnceLock<std::thread::ThreadId> = std::sync::OnceLock::new();\n")
        for module, names in (("icons", ["item_icon"]), ("win_icon", ["inspect_window", "window_copy"]),
                              ("msix", ["win_aumid", "win_relaunch_icon", "relaunch_icon"])):
            path = second.parent / "apps" / (module + ".rs")
            text = path.read_text(encoding="utf8")
            for name in names:
                offset = text.index("{", text.index("unsafe fn " + name + "(")) + 1
                guard = f'\n    assert_ne!(crate::BENCH_UI.get(), Some(&std::thread::current().id()), "UI called {name}");'
                text = text[:offset] + guard + text[offset:]
            path.write_text(text, encoding="utf8")
    else:
        probe = probe.replace("// SET_BASE", "BASE.set(1.0);")
        probe = probe.replace("// INIT_ICONS", """
        let icon = LoadIconW(null_mut(), IDI_APPLICATION);
        assert!(!icon.is_null());""")
        probe = probe.replace("// LEGACY_META", LEGACY_META).replace("/* ICON */", "icon,")
        probe = probe.replace("// RELEASE_ICONS", "clear_icons();")
    if icons.exists():
        with icons.open("a", encoding="utf8") as stream:
            stream.write("""
#[cfg(test)]
pub(super) fn bench_loaded() -> usize {
    CACHE.with_borrow(|c| c.values().filter(|e| matches!(&e.state, State::Ready(ic) if ic.0 != 0)).count())
}
""")
        probe = probe.replace("// WAIT_FOR_ICONS", WAIT)
    elif not service.exists():
        probe = probe.replace("{Duration, Instant}", "Instant")
    with (second / "draw.rs").open("a", encoding="utf8") as stream:
        stream.write(probe)


def build(folder, env):
    cmd = ["cargo", "test", "--offline", "--locked", "--release", "--manifest-path",
           str(folder / "Cargo.toml"), "-p", "topbar", "--bin", "topbar",
           "--no-run", "--message-format=json-render-diagnostics", "-j", "3"]
    artifacts = [json.loads(line) for line in subprocess.check_output(cmd, env=env).splitlines()]
    executable, = [m["executable"] for m in artifacts
                   if m.get("reason") == "compiler-artifact" and m.get("executable")
                   and m["profile"]["test"] and m["target"]["name"] == "topbar"]
    return shutil.copyfile(executable, folder / "secondary-test.exe")


def measure(probe, log, env, dpi):
    cmd = [str(probe), "--nocapture", "--test-threads=1", "--exact", "second::draw::bench_secondary"]
    with log.open("w", encoding="utf8") as stream:
        run = subprocess.run(cmd, cwd=probe.parent, env=dict(env, BENCH_DPI=str(dpi)), timeout=90,
                             stdout=stream, stderr=subprocess.STDOUT)
    text = log.read_text(encoding="utf8")
    if run.returncode or "1 passed" not in text:
        raise RuntimeError(f"Check {log}\n{text[-1800:]}")
    line, = [l for l in text.splitlines() if l.startswith("secondary ")]
    print(log.name, line, flush=True)
    return {k: int(v) for k, v in (pair.split("=") for pair in line.split()[1:])}


def compare(builds, rounds, target):
    results = {}
    for i in range(rounds):
        for dpi in (100, 150):
            for label, probe, env in (reversed(builds) if i % 2 else builds):
                log = target / f"multimon-{label}-{dpi}-{i+1}.log"
                results.setdefault((label, dpi), []).append(measure(probe, log, env, dpi))
    for key, rows in results.items():
        print(key, "medians", {k: statistics.median(row[k] for row in rows) for k in rows[0]})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="ca6b844d")
    parser.add_argument("--rounds", type=int, default=4)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("rounds must be positive")
    target = Path("target").resolve()
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="multimon-") as tmp:
        root = Path(tmp)
        builds = []
        for label, revision in [("before", args.base), ("after", None)]:
            user = root / ("user-" + label)
            (user / "WinRust").mkdir(parents=True)
            env = dict(os.environ, APPDATA=str(user), LOCALAPPDATA=str(user),
                       WINRUST_SHORTCUTS=str(user / "shortcuts.txt"),
                       CARGO_TARGET_DIR=str(target / "interaction-build"))
            folder = root / label
            snapshot(folder, revision)
            builds.append((label, build(folder, env), env))
        compare(builds, args.rounds, target)


if __name__ == "__main__":
    main()
