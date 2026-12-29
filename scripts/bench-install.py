"""Compare the M1–M3 and current install_pair on local, tiny file fixtures.

Run python -X utf8 scripts/bench-install.py at the repository root on Windows.
Requires target/m456-before/source.zip. Only the Rust test harness runs. Desktop,
logon and application startup are simulated by each revision's Fake. The timed
region excludes fixture creation, assertions and fixture teardown.
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target"
SOURCE = "src/install/put.rs"

# Insert into each copied test module, where pair, Fake and verify_pair are private.
SAMPLE = r"""
    pub(crate) fn measure(case: usize) -> u128 {
        let (live, stage) = pair("bench", true);
        let mut desktop = if case == 1 {
            Fake { fault: "launch", ..Fake::default() }
        } else { Fake::default() };
        if case == 2 { fs::remove_file(stage.join("reshell.exe")).unwrap(); }
        let started = std::time::Instant::now();
        let result = install_pair(&stage, &live, &mut desktop);
        let ns = started.elapsed().as_nanos();
        match case {
            0 => {
                result.unwrap();
                assert_eq!(desktop.events, ["stop guard", "stop bar", "register", "verify"]);
                assert_eq!(desktop.registration, 2);
            }
            1 => {
                assert_eq!(result.unwrap_err(), "launch");
                assert_eq!(desktop.registration, 0);
                assert!(desktop.events.contains(&"restore"));
                assert!(desktop.events.contains(&"undo registration"));
                assert_eq!(desktop.events.last(), Some(&"resume"));
            }
            2 => {
                assert!(result.unwrap_err().contains("reshell.exe"));
                assert!(desktop.events.is_empty());
                assert_eq!(desktop.registration, 0);
            }
            _ => unreachable!(),
        }
        verify_pair(&live, Some(if case == 0 { "new" } else { "old" }));
        // Only the two binaries, unrelated backup and payload directory may remain.
        assert_eq!(fs::read_dir(&live).unwrap().count(), 4);
        fs::remove_dir_all(live).unwrap();
        ns
    }
"""

HARNESS = r"""
#![allow(dead_code, unused_imports)]
mod before;
mod current;

#[test]
fn benchmark() {
    let sandbox = std::path::PathBuf::from(std::env::var_os("WR_FIXTURES").unwrap());
    assert_eq!(std::env::temp_dir().canonicalize().unwrap(), sandbox.canonicalize().unwrap());
    let samples: usize = std::env::var("WR_SAMPLES").unwrap().parse().unwrap();
    const WARMUP: usize = 10;
    let cases = ["commit", "launch-rollback", "missing-reshell"];
    let versions = ["m1-m3", "current"];
    let mut data = vec![vec![Vec::new(); cases.len()]; versions.len()];
    for round in 0..WARMUP + samples {
        for offset in 0..cases.len() {
            let case = (round + offset) % cases.len();
            // Alternate the first revision in each pair to limit ordering bias.
            for turn in 0..2 {
                let revision = (round + case + turn) % 2;
                let elapsed = if revision == 0 { before::tests::measure(case) }
                              else { current::tests::measure(case) };
                if round >= WARMUP { data[revision][case].push(elapsed); }
            }
        }
    }
    for (i, case) in cases.iter().enumerate() {
        for (j, revision) in versions.iter().enumerate() {
            let timings = &mut data[j][i];
            assert_eq!(timings.len(), samples);
            timings.sort_unstable();
            let quantile = |p: usize| timings[(samples * p).div_ceil(100) - 1];
            println!("case={case} revision={revision} n={samples} warmup={WARMUP} p50_ns={} p95_ns={} verified=true",
                     quantile(50), quantile(95));
        }
    }
}
"""


def instrument(text):
    marker = "mod tests {"
    if text.count(marker) != 1:
        raise ValueError("Expected exactly one install_pair test module")
    return text.replace(marker, "pub(crate) mod tests {\n" + SAMPLE)


def prepare(folder):
    # Same dependency graph and optimization settings for both versions.
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf8")
    deps = [line for line in manifest.splitlines()
            if line.startswith(("winrust-common = ", "windows-sys = "))]
    if len(deps) != 2:
        raise ValueError("Cannot identify installer dependencies in Cargo.toml")
    deps = "\n".join(deps).replace('path = "common"', f'path = "{(ROOT / "common").as_posix()}"')
    (folder / "Cargo.toml").write_text(
        '[package]\nname = "bench-winrust-install"\nversion = "0.0.0"\nedition = "2024"\n'
        '[workspace]\n[lib]\npath = "harness.rs"\n[profile.release]\nopt-level = "s"\nlto = "thin"\n'
        '[dependencies]\n' + deps + "\n", encoding="utf8")
    shutil.copyfile(ROOT / "Cargo.lock", folder / "Cargo.lock")
    with zipfile.ZipFile(TARGET / "m456-before/source.zip") as archive:
        baseline = archive.read(SOURCE).decode("utf8")
    (folder / "before.rs").write_text(instrument(baseline), encoding="utf8", newline="\n")
    (folder / "current.rs").write_text(instrument((ROOT / SOURCE).read_text(encoding="utf8")), encoding="utf8")
    shutil.copytree(ROOT / "src/install/put", folder / "put")
    (folder / "harness.rs").write_text(HARNESS, encoding="utf8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--samples", type=int, default=100)
    parser.add_argument("--build-only", action="store_true")
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    with tempfile.TemporaryDirectory(dir=TARGET, prefix="install-probe-") as tmp:
        folder = Path(tmp)
        prepare(folder)
        fixtures = folder / "fixtures"
        fixtures.mkdir()
        env = dict(os.environ, CARGO_TARGET_DIR=str(TARGET / "install-bench-build"),
                   WR_FIXTURES=str(fixtures), WR_SAMPLES=str(args.samples),
                   TEMP=str(fixtures), TMP=str(fixtures), APPDATA=str(fixtures), LOCALAPPDATA=str(fixtures))
        cmd = ["cargo", "test", "--offline", "--release", "--lib"]
        if args.build_only:
            subprocess.run(cmd + ["--no-run"], cwd=folder, env=env, check=True)
            return
        result = subprocess.run(cmd + ["--", "--exact", "benchmark", "--nocapture"],
                                cwd=folder, env=env, stdout=subprocess.PIPE, text=True)
        print(result.stdout, end="")
        result.check_returncode()
        if result.stdout.count("verified=true") != 6:
            raise RuntimeError("Benchmark did not return all six validated results")
        (TARGET / "install-paired.log").write_text(result.stdout, encoding="utf8")


if __name__ == "__main__":
    main()
