"""Exercise Studio on a private desktop with a disposable release test binary.

From the repo root run python -X utf8 scripts/soak-studio.py --seconds 600
Use --cycles N for unpaced repetition. No installed product is launched.
Use --settle 26 --trim to observe normal reclamation after 20 quiet seconds
and then measure the effect of a separate explicit trim in the test process.
Rust allocation counts include the test harness and overlap the default
Windows heap. Compare each signal across cycles, without adding them together.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target"


def build(folder):
    files = subprocess.check_output(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=ROOT)
    for name in files.decode().split("\0"):
        src = ROOT / name
        if not name or not src.is_file():
            continue
        dest = folder / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, dest)
    ipc = folder / "common/src/ipc.rs"
    text = ipc.read_text(encoding="utf8")
    start = text.index("{", text.index("pub fn sandbox_config_root()")) + 1
    end = text.index("\n}", start)
    ipc.write_text(text[:start] + '\n    Some(std::env::var_os("WR_STUDIO_ROOT").unwrap().into())' + text[end:], encoding="utf8")
    wnd = folder / "apps/bar/src/settings/wnd.rs"
    with wnd.open("a", encoding="utf8") as f:
        f.write("\n#[cfg(test)] mod soak {\n")
        f.write((ROOT / "scripts/probes/studio-soak.rs").read_text(encoding="utf8"))
        f.write("\n}\n")
    cmd = ["cargo", "test", "--offline", "--locked", "--release", "--manifest-path",
           str(folder / "Cargo.toml"), "-p", "NativeBar", "--bin", "NativeBar",
           "--no-run", "--message-format=json-render-diagnostics"]
    env = dict(os.environ, CARGO_TARGET_DIR=str(TARGET / "studio-window-build"))
    artifacts = [json.loads(line) for line in subprocess.check_output(cmd, env=env).splitlines()]
    executable, = [m["executable"] for m in artifacts
                   if m.get("reason") == "compiler-artifact" and m.get("executable")
                   and m["profile"]["test"] and m["target"]["name"] == "NativeBar"]
    probe = folder / "interaction-test.exe"
    shutil.copyfile(executable, probe)
    return probe


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--seconds", type=int, default=600)
    p.add_argument("--cycles", type=int, default=0)
    p.add_argument("--drag", action="store_true", help="Change DPI while dragging the scrollbar")
    p.add_argument("--trim", action="store_true", help="After the settled sample, ask Windows to trim the probe's heaps and sample again")
    p.add_argument("--hold", type=int, default=0, help="Leave one more window open and pump messages, in seconds")
    p.add_argument("--settle", type=int, default=3, help="Seconds to pump the normal residency tick after closing Studio")
    p.add_argument("--label", default="studio")
    p.add_argument("--reuse", action="store_true", help="Run the last compiled probe without rebuilding")
    opts = p.parse_args()
    if min(opts.seconds, opts.cycles, opts.hold, opts.settle) < 0 or not (opts.seconds or opts.cycles) or not opts.label.replace("-", "").isalnum():
        p.error("invalid duration or label")
    target = TARGET / "soak-studio"
    target.mkdir(parents=True, exist_ok=True)
    out = target / (opts.label + ".csv")
    if out.exists() or out.with_suffix(".log").exists():
        p.error("label already used, choose another --label")
    cached = target / "studio-probe.exe"
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        folder = Path(tmp)
        if opts.reuse:
            probe = shutil.copyfile(cached, folder / "interaction-test.exe")
        else:
            probe = build(folder)
            shutil.copyfile(probe, cached)
        root = folder / "fixture"
        (root / "user/NativeBar").mkdir(parents=True)
        (root / "shared").mkdir()
        (root / "temp").mkdir()
        print("Writing", out, flush=True)
        env = dict(os.environ, WR_STUDIO_ROOT=str(root), WR_STUDIO_REPORT=str(out),
                   WR_DRAG=str(int(opts.drag)), WR_HOLD=str(opts.hold), WR_TRIM=str(int(opts.trim)),
                   WR_SECONDS=str(opts.seconds), WR_CYCLES=str(opts.cycles), WR_SETTLE=str(opts.settle),
                   APPDATA=str(root/"user"), LOCALAPPDATA=str(root/"user"), TEMP=str(root/"temp"),
                   TMP=str(root/"temp"), NATIVEBAR_SHORTCUTS=str(root/"user/NativeBar/shortcuts.txt"),
                   NATIVEBAR_STYLE="win11-dark")
        result = subprocess.run([str(probe), "--exact", "settings::wnd::soak::studio_lifetime", "--nocapture"],
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, cwd=folder,
                       timeout=120+opts.seconds+opts.cycles*5+opts.hold+opts.settle)
        out.with_suffix(".log").write_bytes(result.stdout)
        print(result.stdout.decode(errors="replace"))
        result.check_returncode()
        if "1 passed" not in result.stdout.decode(errors="replace"):
            raise RuntimeError("Missing probe result")
        if not out.exists() or len(out.read_text().splitlines()) < 3:
            raise RuntimeError("No samples")


if __name__ == "__main__":
    main()
