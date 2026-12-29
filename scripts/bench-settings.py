"""Paired release probes for Studio settings, 124a75f6 vs the working tree.

Run from the repository root with python -X utf8 scripts/bench-settings.py.
The probes use disposable copies of common, local files and a private mutex.
No product binaries run. Broadcasts are removed in the copies. All samples
exclude thread creation, window callbacks, contrast math, painting and timers.

prepare measures UI-side preparation of an undoable accent change, without
persistence. The old push_undo copied a whole snapshot but omitted colors.
Today the worker captures the inverse at commit. accent includes both stages
sequentially, so its cost includes that work and one real shared file write.
reapply repeats the same profile after warming the files and caches, including
undo preparation. Old numeric slots are already equal in memory. Today's full
patch verifies all 78 options on disk. Writes count atomic temp-file attempts.
"""
import argparse
import io
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

BASE = "124a75f6"

HARNESS = r"""
use std::{hint::black_box, sync::atomic::Ordering::Relaxed, time::Instant};
use winrust_common::{profile::{ProfileSnapshot, TrayRule, WorkspacePreset}, shortcuts, style, BENCH_WRITES};
// REVISION

fn sample(mut f: impl FnMut(usize), name: &str, n: usize, batch: usize) {
    let mut ns = Vec::with_capacity(n);
    for i in 0..8 { f(i); }
    BENCH_WRITES.store(0, Relaxed);
    for i in 0..n {
        let start = Instant::now();
        for j in 0..batch { f(i * batch + j); }
        ns.push(start.elapsed().as_nanos() / batch as u128);
    }
    ns.sort_unstable();
    let writes = BENCH_WRITES.load(Relaxed);
    println!("stage={name} samples={n} batch={batch} median_ns={} p95_ns={} writes={writes}",
        ns[n/2], ns[(n*95).div_ceil(100)-1]);
    let per_call = match name { "accent" => 1, "reapply" => PROFILE_WRITES, _ => 0 };
    assert_eq!(writes, n * batch * per_call);
}

fn main() {
    let root = std::path::PathBuf::from(std::env::var_os("WR_BENCH_ROOT").unwrap());
    assert_eq!(style::data_dir().unwrap(), root.join("shared"));
    assert_eq!(winrust_common::profile::tray_rules_path(), root.join("user/WinRust/tray-rules.txt"));
    assert_eq!(shortcuts::file().unwrap(), root.join("user/WinRust/shortcuts.txt"));
    let mut snap = ProfileSnapshot::for_preset(WorkspacePreset::DevTopbar);
    snap.tray_rules = (0..48).map(|i| (format!("app-{i}.exe"), TrayRule::Overflow)).collect();
    snap.shortcuts = vec![(shortcuts::Action::BarHdr.id().into(), "none".into())];
    let mut state = State::default();
    state.seed(&snap);
    let color = |i: usize| 0x112233 + (i & 1) as u32;
    sample(|i| state.prepare(color(i)), "prepare", 101, 100);
    sample(|i| state.accent(color(i)), "accent", 100, 1);
    assert_eq!(style::custom_colors().unwrap()[4], color(99));
    state.seed(&snap);
    sample(|_| state.reapply(black_box(&snap)), "reapply", 100, 1);
    assert_eq!(winrust_common::profile::tray_rules().len(), 48);
    assert_eq!(shortcuts::cached(shortcuts::Action::BarHdr), shortcuts::NONE);
}
"""

BEFORE = r"""
use winrust_common::profile::bar_options::{OPTS, Opt, opt_name};
const PROFILE_WRITES: usize = 14;
static SLOTS: [std::sync::atomic::AtomicU32; OPTS.len()] =
    [const { std::sync::atomic::AtomicU32::new(0) }; OPTS.len()];
fn opt(o: Opt) -> u32 { SLOTS[o as usize].load(Relaxed) }
// CAPTURE
// OPTIONS
#[derive(Default)]
struct State { undo_stack: Vec<ProfileSnapshot> }
impl State {
    // UNDO
    fn seed(&mut self, s: &ProfileSnapshot) {
        for (o, v) in profile_opts(&s.bar_opts) { SLOTS[o as usize].store(v, Relaxed); }
        s.apply_shared().unwrap();
    }
    fn prepare(&mut self, _: u32) { self.push_undo(); black_box(&self.undo_stack); }
    fn accent(&mut self, c: u32) { self.push_undo(); style::try_set_custom_color(4, Some(c)).unwrap(); }
    fn reapply(&mut self, s: &ProfileSnapshot) {
        self.push_undo();
        for (o, v) in profile_opts(&s.bar_opts) { assert_eq!(opt(o), v); }
        s.apply_shared().unwrap();
    }
}
"""

AFTER = r"""
use winrust_common::profile::ConfigPatch;
const PROFILE_WRITES: usize = 0;
#[derive(Default)]
struct State { undo_stack: Vec<ConfigPatch> }
impl State {
    fn seed(&mut self, s: &ProfileSnapshot) { ConfigPatch::profile(s).commit().unwrap(); }
    fn prepare(&mut self, c: u32) { black_box(ConfigPatch::default().color(4, c)); }
    fn accent(&mut self, c: u32) {
        let applied = ConfigPatch::default().color(4, c).commit().unwrap();
        assert!(!applied.undo.is_empty());
        self.undo_stack.push(applied.undo);
        if self.undo_stack.len() > 12 { self.undo_stack.remove(0); }
    }
    fn reapply(&mut self, s: &ProfileSnapshot) {
        assert!(ConfigPatch::profile(s).commit().unwrap().undo.is_empty());
    }
}
"""


def snapshot(folder, base):
    if base:
        paths = ["Cargo.toml", "Cargo.lock", ".cargo", "common", "plugins/topbar/Cargo.toml",
                 "plugins/topbar/src/settings/mod.rs", "ReShell/Cargo.toml", "crates/winrust-ui/Cargo.toml"]
        data = subprocess.check_output(["git", "archive", "--format=zip", BASE, *paths])
        with zipfile.ZipFile(io.BytesIO(data)) as files:
            files.extractall(folder)
    else:
        for name in ["Cargo.toml", "Cargo.lock", ".cargo/config.toml", "plugins/topbar/Cargo.toml",
                     "ReShell/Cargo.toml", "crates/winrust-ui/Cargo.toml"]:
            (folder / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(name, folder / name)
        shutil.copytree("common", folder / "common")
    # Cargo discovers implicit workspace targets, but only builds common.
    for path in ["build.rs", "ReShell/build.rs", "plugins/topbar/build.rs", "src/main.rs", "plugins/topbar/src/main.rs", "ReShell/src/main.rs", "crates/winrust-ui/src/lib.rs"]:
        (folder / path).parent.mkdir(parents=True, exist_ok=True)
        (folder / path).touch()


def prepare(folder, base):
    snapshot(folder, base)
    src = folder / "common/src"
    ipc = src / "ipc.rs"
    code = ipc.read_text(encoding="utf8")
    start = code.index("{", code.index("pub fn sandbox_config_root()")) + 1
    end = code.index("\n}", start)
    code = code[:start] + '\n    Some(std::env::var_os("WR_BENCH_ROOT").unwrap().into())' + code[end:]
    ipc.write_text(code, encoding="utf8")
    for path in ["style/mod.rs", "shortcuts/store.rs", "startmenu.rs"]:
        file = src / path
        lines = file.read_text(encoding="utf8").splitlines()
        sends = [i for i, line in enumerate(lines) if "PostMessageW(" in line]
        if not sends or any("HWND_BROADCAST" not in lines[i] for i in sends):
            raise RuntimeError(f"Unexpected broadcast in {file}")
        for i in sends:
            lines[i] = ""
        lines = [line.replace("HWND_BROADCAST, ", "").replace("PostMessageW, ", "") for line in lines]
        file.write_text("\n".join(lines).replace("WinRust-ShortcutsSave", f"WR-Bench-{os.getpid()}"), encoding="utf8")
    with (src / "lib.rs").open("a", encoding="utf8") as lib:
        lib.write("\npub static BENCH_WRITES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);\n")
    storage = src / "style/storage.rs"
    code = storage.read_text(encoding="utf8")
    start = code.index("{", code.index("fn write_tmp(")) + 1
    storage.write_text(code[:start] + "\n    crate::BENCH_WRITES.fetch_add(1, Relaxed);" + code[start:], encoding="utf8")
    variant = AFTER
    if base:
        old = (folder / "plugins/topbar/src/settings/mod.rs").read_text(encoding="utf8")
        def function(name, indent=""):
            start = old.index(f"fn {name}(")
            end = old.index("\n" + indent + "}", start)
            return old[start:end] + "\n}"
        variant = (BEFORE.replace("// CAPTURE", function("capture_bar_opts"))
                   .replace("// OPTIONS", function("profile_opts"))
                   .replace("// UNDO", function("push_undo", "    ")))
    example = folder / "common/examples/bench_settings.rs"
    example.parent.mkdir(exist_ok=True)
    example.write_text(HARNESS.replace("// REVISION", variant), encoding="utf8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rounds", type=int, default=3)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("rounds must be positive")
    target = Path("target").resolve()
    target.mkdir(exist_ok=True)
    cache = target / "settings-bench-build"
    env = dict(os.environ, CARGO_TARGET_DIR=str(cache))
    for key in ["WINRUST_SHORTCUTS", "WINRUST_STYLE", "WINRUST_TEST_ROOT"]:
        env.pop(key, None)
    with tempfile.TemporaryDirectory(dir=target, prefix="settings-") as tmp:
        probes = []
        for label in (BASE, "working"):
            folder = Path(tmp) / label
            prepare(folder, label == BASE)
            subprocess.run(["cargo", "build", "--offline", "--locked", "--release", "-p",
                            "winrust-common", "--example", "bench_settings"], cwd=folder, env=env, check=True)
            probe = folder / "settings-probe.exe"
            shutil.copyfile(cache / "release/examples/bench_settings.exe", probe)
            probes.append(probe)
        with (target / "settings-paired.log").open("w", encoding="utf8") as log:
            for i in range(args.rounds):
                for probe in probes[::1 if i % 2 == 0 else -1]:
                    root = probe.parent / f"fixture-{i}"
                    (root / "user/WinRust").mkdir(parents=True)
                    (root / "shared").mkdir()
                    isolated = dict(env, WR_BENCH_ROOT=str(root), APPDATA=str(root / "user"),
                                    LOCALAPPDATA=str(root / "user"))
                    result = subprocess.check_output([str(probe)], cwd=probe.parent, env=isolated, text=True)
                    for line in result.splitlines():
                        record = f"round={i+1} source={probe.parent.name} {line}"
                        print(record, flush=True)
                        print(record, file=log, flush=True)


if __name__ == "__main__":
    main()
