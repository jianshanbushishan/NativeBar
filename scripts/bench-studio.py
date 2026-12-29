"""Paired 960x680 Studio redraws. Only a disposable release test receives the probe."""
from pathlib import Path
import os
import runpy
import subprocess
import tempfile

PROBE = r"""
#[test]
fn paired_studio() {
    let tok = Tokens::for_style(Style::Win11Dark, false, 1.0, 100);
    let mut states = [false, true].map(|_| StudioState { active_pillar: 6, ..Default::default() });
    for pass in 0..3 {
        let mut samples = [[Vec::new(), Vec::new()], [Vec::new(), Vec::new()]];
        for block in 0..31 {
            for idx in [0, 1] {
                let mode = (idx + pass + block) % 2;
                let state = &mut states[mode];
                for _ in 0..10 {
                    let start = std::time::Instant::now();
                    let mut paint = 0;
                    let (frame, audit) = audit_scene(&tok, 960, 680, |ctx| {
                        let start = std::time::Instant::now();
                        if mode == 1 { render_studio(state, ctx); }
                        else { draw_contents(state, ctx); }
                        paint = start.elapsed().as_micros();
                    });
                    let total = start.elapsed().as_micros();
                    assert!(audit.is_ok(), "{:?}", audit.violations);
                    std::hint::black_box(frame);
                    if block > 0 {
                        samples[mode][0].push(total);
                        samples[mode][1].push(paint);
                    }
                }
            }
        }
        for (mode, pair) in samples.iter_mut().enumerate() {
            for (stage, times) in pair.iter_mut().enumerate() {
                times.sort_unstable();
                eprintln!("pass={} renderer={} stage={} frames={} median_us={} p95_us={} p99_us={}",
                    pass + 1, ["immediate","batch"][mode], ["audit","paint"][stage],
                    times.len(), times[149], times[284], times[296]);
            }
        }
    }
}
"""


def main():
    helpers = runpy.run_path(str(Path(__file__).with_name("bench-interaction.py")))
    target = Path("target").resolve()
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="studio-") as tmp:
        root = Path(tmp)
        folder, user = root / "repo", root / "user"
        user.mkdir()
        env = dict(os.environ, APPDATA=str(user), LOCALAPPDATA=str(user),
                   WINRUST_SHORTCUTS=str(user / "shortcuts.txt"),
                   CARGO_TARGET_DIR=str(target / "interaction-build"))
        helpers["snapshot"](folder, None)
        with (folder / "plugins/topbar/src/settings/tests.rs").open("a", encoding="utf8") as out:
            out.write("\n" + PROBE)
        probe = helpers["build_probe"](folder, env)
        cmd = [str(probe), "--nocapture", "--exact", "settings::tests::paired_studio"]
        result = subprocess.run(cmd, cwd=folder / "plugins/topbar", env=env,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        (target / "studio-paired.log").write_bytes(result.stdout)
        print(result.stdout.decode(errors="replace"))
        result.check_returncode()
        if result.stdout.count(b"p95_us=") != 12:
            raise RuntimeError("Incomplete measurements")


if __name__ == "__main__":
    main()
