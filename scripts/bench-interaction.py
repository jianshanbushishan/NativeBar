"""Compare real Start hit tests and a headless Studio scene, without opening the bar.

Run from the repository root with the locked Cargo dependencies already cached:
    python -X utf8 scripts/bench-interaction.py
Only the disposable source copies receive the probes and production preference
reader. Neither test selects or launches an application.
"""
import argparse
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

START = r"""
#[cfg(test)]
#[test]
fn measure_start_interaction() {
    use std::hint::black_box;
    use std::time::Instant;
    SCALE.set(1.0);
    BAR_ROOM.set(640);
    lock_pins().items.clear();
    for n in [100, 500, 2000] {
        let bases = ["Alpha","Bravo","微信","钉钉","Excel","Zulu","Éclair","重庆银行"];
        let mut names: Vec<_> = (0..n).map(|i| format!("{}-{i:04}", bases[i%8])).collect();
        names.sort_unstable_by(|a,b| crate::start_index::compare_names(a,b));
        *lock_apps() = names.iter().map(|name| AppEntry::new(name.clone(), wide(&format!(r"C:\Apps\{name}.lnk")), false)).collect();
        APPS_GEN.fetch_add(1, Release);
        let hits: Vec<_> = rects(Kind::Start).iter().filter(|(_,a)| matches!(a, Act::App(_)))
            .map(|(r,_)| ((r.left+r.right)/2, (r.top+r.bottom)/2)).collect();
        assert!(!hits.is_empty());
        // Warm both sides before timing. Measure tail latency independently
        // so calls to Instant::now do not dominate the batched comparison.
        for &(x, y) in hits.iter().cycle().take(40) {
            assert!(matches!(black_box(act_at(Kind::Start,x,y)), Some((_,Act::App(_)))));
        }
        if n == 500 {
            let mut times = Vec::with_capacity(2000);
            for &(x,y) in hits.iter().cycle().take(2000) {
                let start = Instant::now();
                let result = black_box(act_at(Kind::Start,x,y));
                times.push(start.elapsed().as_nanos());
                assert!(matches!(result, Some((_,Act::App(_)))));
            }
            times.sort_unstable();
            eprintln!("hot_500 p50_ns={} p95_ns={} p99_ns={}", times[999], times[1899], times[1979]);
        }
        for period in [0, 100, 10, 1] {
            let mut samples = Vec::new();
            for _ in 0..15 {
                let start = Instant::now();
                for i in 0..200 {
                    if period != 0 && i % period == 0 { APPS_GEN.fetch_add(1, Release); }
                    let (x,y) = black_box(hits[i%hits.len()]);
                    assert!(matches!(black_box(act_at(Kind::Start,x,y)), Some((_,Act::App(_)))));
                }
                samples.push(start.elapsed().as_nanos() / 200);
            }
            samples.sort_unstable();
            eprintln!("apps={n} invalidation={period} median_ns={} max_batch_ns={}",samples[7],samples[14]);
        }
    }
}
"""
STUDIO = r"""
#[test]
fn measure_studio_interaction() {
    let tok = Tokens::for_style(Style::Win11Dark, false, 1.0, 100);
    let mut state = StudioState { active_pillar: 6, ..Default::default() };
    let mut times = Vec::new();
    for i in 0..305 {
        if i == 5 { modified::AUDIT_CALLS.store(0, std::sync::atomic::Ordering::Relaxed); }
        let start = std::time::Instant::now();
        let (frame, audit) = audit_scene(&tok, 960, 680, |ctx| render_studio(&mut state, ctx));
        let duration = start.elapsed().as_micros();
        assert!(audit.is_ok(), "{:?}", audit.violations);
        std::hint::black_box(frame);
        if i >= 5 { times.push(duration); }
    }
    times.sort_unstable();
    let calls = modified::AUDIT_CALLS.load(std::sync::atomic::Ordering::Relaxed);
    eprintln!("studio_audit median_us={} p95_us={} p99_us={} collect_calls={}", times[149], times[284], times[296], calls);
}
"""


def snapshot(dst, revision):
    if revision:
        data = subprocess.check_output(["git", "archive", "--format=zip", revision])
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            archive.extractall(dst)
    else:
        tracked = subprocess.check_output(
            ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"]
        ).decode()
        for name in tracked.split("\0"):
            if not name or not Path(name).is_file():
                continue
            out = dst / name
            out.parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(name, out)
    src = dst / "plugins/topbar/src"
    prefs = src / "start_prefs.rs"
    text = prefs.read_text(encoding="utf8")
    if "#[cfg(not(test))]\nmod storage" in text:
        text = text.replace("#[cfg(not(test))]\nmod storage", "mod storage")
        text = text.replace("#[cfg(test)]\nmod storage", "#[cfg(any())]\nmod storage")
        prefs.write_text(text, encoding="utf8")
    modified = src / "settings/modified.rs"
    entry = "pub(super) fn collect_modified() -> Vec<ModifiedEntry> {"
    counted = ("pub(super) static AUDIT_CALLS: std::sync::atomic::AtomicUsize = "
               "std::sync::atomic::AtomicUsize::new(0);\n" + entry +
               "\n    AUDIT_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);")
    text = modified.read_text(encoding="utf8")
    assert text.count(entry) == 1
    modified.write_text(text.replace(entry, counted), encoding="utf8")
    for name, probe in [("fly/start_pins_ui/letters.rs", START), ("settings/tests.rs", STUDIO)]:
        with (src / name).open("a", encoding="utf8") as out:
            out.write("\n" + probe)


def build_probe(folder, env):
    cmd = ["cargo", "test", "--offline", "--locked", "--release", "--manifest-path",
           str(folder / "Cargo.toml"), "-p", "topbar", "--bin", "topbar",
           "--no-run", "--message-format=json-render-diagnostics"]
    artifacts = [json.loads(line) for line in subprocess.check_output(cmd, env=env).splitlines()]
    executable, = [m["executable"] for m in artifacts
                   if m.get("reason") == "compiler-artifact" and m.get("executable")
                   and m["profile"]["test"] and m["target"]["name"] == "topbar"]
    # Cargo may reuse the same output path for the second checkout.
    probe = folder / "interaction-test.exe"
    shutil.copyfile(executable, probe)
    return probe


def measure(probe, log, env):
    cmd = [str(probe), "--nocapture", "--test-threads=1",
           "--exact", "fly::start_pins_ui::letters::measure_start_interaction",
           "settings::tests::measure_studio_interaction"]
    with log.open("w", encoding="utf8") as stream:
        result = subprocess.run(cmd, cwd=probe.parent / "plugins/topbar", env=env, stdout=stream, stderr=subprocess.STDOUT)
    text = log.read_text(encoding="utf8")
    if result.returncode or "2 passed" not in text or text.count("median_ns=") != 12:
        raise RuntimeError(f"Check {log}\n{text[-1800:]}")
    print(log.name, flush=True)
    for line in text.splitlines():
        if "median_" in line or "hot_500 " in line:
            print(line.split(" ... ")[-1], flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="ca6b844d")
    parser.add_argument("--rounds", type=int, default=2, help="Alternate the measurement order")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("rounds must be positive")
    target = Path("target").resolve()
    target.mkdir(exist_ok=True)
    env = os.environ.copy()
    env.pop("WINRUST_START_NO_CACHE", None)
    # Use separate empty roaming profiles for the two builds. The build cache can be
    # reused across comparisons. Cargo tests run sequentially to avoid CPU contention.
    env["CARGO_TARGET_DIR"] = str(target / "interaction-build")
    with tempfile.TemporaryDirectory(dir=target, prefix="interaction-") as tmp:
        root = Path(tmp)
        probes = []
        for label, revision in [("before", args.base), ("after", None)]:
            user = root / ("user-" + label)
            user.mkdir()
            local = dict(env, APPDATA=str(user), LOCALAPPDATA=str(user), WINRUST_SHORTCUTS=str(user / "shortcuts.txt"))
            folder = root / label
            snapshot(folder, revision)
            probes.append((label, build_probe(folder, local), local))
        for i in range(args.rounds):
            suffix = f"-{i+1}" if i else ""
            for label, probe, local in (reversed(probes) if i % 2 else probes):
                measure(probe, target / f"interaction-{label}{suffix}.log", local)


if __name__ == "__main__":
    main()
