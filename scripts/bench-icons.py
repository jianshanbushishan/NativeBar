"""Paired pin icon benchmark and USER/GDI reclamation, in isolated test processes.

Run with python -X utf8 scripts/bench-icons.py. Pass --release for optimized Rust.
20 distinct fixture shortcuts point to the same test executable. Four warmups,
then 20 alternating pairs on a warm Shell cache. The baseline is the synchronous
pre-M4 lnk_icon_known call with the same path, target, ID and 24px size. async_ui
includes cold service lookup, enqueue and fallback, async_ready also includes
STA extraction and draining via a message-only window (no repaint timer).
No product startup, real desktop windows, live settings or taskbar changes.
"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
(root / "target").mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(dir=root / "target", prefix="icons-") as fixture:
    command = ["cargo", "test", "--locked", "-p", "nativebar", "--bin", "NativeBar"]
    if "--release" in sys.argv:
        command.append("--release")
    for test in ("bench_icon_handles", "bench_icon_pairs"):
        subprocess.run(command + [f"icon_service::tests::{test}", "--", "--ignored", "--exact", "--nocapture"],
                       cwd=root, env=dict(os.environ, NATIVEBAR_ICON_FIXTURE=fixture), check=True)
