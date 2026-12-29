"""Compare 124a75f6 and the worktree without starting either taskbar.

Run python -X utf8 scripts/bench-schedule.py from the repo root.
Simulation counts main timer callbacks in [60s, 660s) at exact deadlines,
without shell events, handler latency, OS timer rounding or other timers.
The first 60s are interactive. Once settled the tray is populated, Explorer
is up, no flyouts or trial are active. Phase is wall time at startup.

Measured timings cover only warmed poll_due calls with future reminders.
Neither polling nor scheduling may read the profile or write any files.
"""

from pathlib import Path
import re
import subprocess
import tempfile

SRC = Path("plugins/topbar/src")
BASE = "124a75f6"


def old(name):
    return subprocess.check_output(["git", "show", f"{BASE}:{SRC.as_posix()}/{name}"]).decode()


def current(name):
    return (SRC / name).read_text(encoding="utf8")


def probe():
    interval = re.search(r"SetTimer\(hwnd, 1, (\d+), None\)", old("startup.rs"))[1]
    status = re.search(r"status_ms: if interactive \{ \d+ \} else \{ (\d+) \}", current("bar_timer.rs"))[1]
    assert "let due_todos = todo::poll_due" in old("bar_timer.rs")
    return (HARNESS
            .replace("BASE_INTERVAL", interval)
            .replace("SETTLED_STATUS", status)
            .replace("// SCHEDULER", current("bar_timer/scheduler.rs"))
            .replace("// POMODORO", current("pomodoro.rs"))
            .replace("// OLD_POMO", old("pomodoro.rs"))
            .replace("// OLD_TODO", old("todo.rs"))
            .replace("// TODO", current("todo.rs"))
            .replace("// SEED", SEED))


SEED = """
    pub fn seed(n: u64) {
        let mut s = STORE.lock().unwrap();
        s.loaded = true;
        s.items = (0..n).map(|id| TodoItem {
            id, date: (2026, 12, 29), text: format!("task {id}"), done: false,
            reminder: Some((18, 30)), reminded: false, pomos: 0,
        }).collect();
    }
"""

HARNESS = r"""
#![allow(dead_code, non_snake_case)]
use std::{hint::black_box, time::Instant};
extern crate self as winrust_common;
macro_rules! t { ($ru:literal, $($rest:tt)*) => { $ru }; }
mod style {
    use std::{io, path::Path};
    pub fn read_or_missing(_: &Path) -> io::Result<String> { panic!("unexpected read") }
    pub fn write_atomic_bytes(_: &Path, _: &[u8]) -> io::Result<()> { panic!("unexpected write") }
}
fn appdata_file(_: &str) -> std::path::PathBuf { panic!("unexpected path lookup") }
mod bar_timer { pub fn wake() { panic!("unexpected wake") } }
struct Time { wYear:u16, wMonth:u16, wDay:u16 }
unsafe fn display_now() -> Time { panic!("unexpected wall clock read") }
mod baseline {
    // OLD_TODO
    // SEED
}
mod todo {
    // TODO
    // SEED
    pub fn index() {
        let mut s = STORE.lock().unwrap();
        s.next_due = s.items.iter().filter_map(TodoItem::due).min();
    }
}
mod scheduler {
    // SCHEDULER
}
mod old_pomo {
    // OLD_POMO
    pub fn remaining(trace: &[u64]) -> u32 {
        let mut p = STATE.lock().unwrap();
        p.running = true;
        for _ in trace {
            assert!(tick_state(&mut p,(2026,12,29)).is_none());
        }
        p.remaining
    }
}
mod pomodoro {
    // POMODORO
    pub fn remaining(trace: &[u64]) -> u32 {
        let mut p = PomoState::new();
        let start = Instant::now();
        p.toggle(start);
        for &at in trace {
            assert!(p.tick(start + Duration::from_secs(at)).is_none());
        }
        p.snapshot(start + Duration::from_secs(*trace.last().unwrap())).remaining
    }
    pub fn simulate(mode: &str, phase: u64, seconds: bool, sample_ms: Option<u32>) -> (u32,u32,u32,u32) {
        let mut p = PomoState::new();
        let start = Instant::now();
        if matches!(mode,"running"|"paused") { p.toggle(start); }
        let mut scheduler = crate::scheduler::Scheduler::default();
        scheduler.start(0);
        let (mut at, mut callbacks, mut status, mut polls, mut ticks) = (0u64,0,0,0,0);
        while at < 660_000 {
            let time = start + Duration::from_millis(at);
            let wall = at + phase;
            let stamp = [2026, 12, 29, 8, (wall / 60_000) as u16];
            let demand = crate::scheduler::Demand {
                status_ms: if at < 60_000 { 1000 } else { SETTLED_STATUS },
                seconds, sample_ms, trial: false,
            };
            let pause = mode == "paused" && at >= 30_000 && p.deadline.is_some();
            if pause { p.toggle(time); }
            let work = scheduler.due(at, stamp, (wall/1000 % 60) as u16, demand, at == 0 || pause);
            if work.pomo { assert!(p.tick(time).is_none()); }
            if at >= 60_000 {
                callbacks += 1;
                polls += u32::from(work.minute);
                status += u32::from(work.status);
                ticks += u32::from(work.pomo);
            }
            at += u64::from(scheduler.next(at, (wall % 60_000) as u32, demand, p.countdown(time)));
        }
        assert_eq!(polls, 10);
        if mode == "paused" { assert!(p.snapshot(start).paused); }
        (callbacks,status,polls,ticks)
    }
}
fn measure(old: bool) -> u128 {
    let start = Instant::now();
    for i in 0..1000 {
        let day = black_box((2026,12,29));
        let minute = black_box((i % 60) as u8);
        if old { assert!(black_box(baseline::poll_due(day,8,minute)).is_empty()); }
        else { assert!(black_box(todo::poll_due(day,8,minute)).is_empty()); }
    }
    start.elapsed().as_nanos()
}
fn main() {
    let baseline = 600_000 / BASE_INTERVAL;
    println!("SIMULATED 600s: (main_timer_callbacks, status, todo_polls, pomo_ticks)");
    for (mode, seconds, sample) in [
        ("idle",false,None), ("seconds",true,None), ("paused",false,None),
        ("running",false,None), ("running",true,Some(1000)),
        ("widgets",false,Some(1000)), ("battery_widgets",false,Some(5000)),
    ] {
        for phase in [0,317] {
            let counts = pomodoro::simulate(mode,phase,seconds,sample);
            let before = (baseline,baseline,baseline,baseline);
            println!("{mode} seconds={seconds} sample_ms={sample:?} phase_ms={phase} 124a75f6={before:?} worktree={counts:?}");
        }
    }
    let trace = [1, 2, 3, 4, 5, 60];
    let old = old_pomo::remaining(&trace);
    let new = pomodoro::remaining(&trace);
    assert_eq!((old,new), (1494,1440));
    println!("SIMULATED 25min focus callbacks_at_s={trace:?} remaining_s: 124a75f6={old} worktree={new}");
    println!("MEASURED hot poll_due: ns per 1000 calls, 100 alternating pairs after 6 warmups");
    for n in [10,1000] {
        baseline::seed(n);
        todo::seed(n);
        todo::index();
        let mut times = [Vec::new(),Vec::new()];
        for i in 0..106 {
            for j in [i%2,1-i%2] {
                let ns = measure(j == 0);
                if i >= 6 { times[j].push(ns); }
            }
        }
        for (version, mut samples) in ["124a75f6","worktree"].into_iter().zip(times) {
            samples.sort_unstable();
            println!("{version} items={n} median_ns={} p95_ns={}", samples[49], samples[94]);
        }
    }
}
"""


if __name__ == "__main__":
    Path("target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir="target") as folder:
        path = Path(folder) / "schedule_probe.rs"
        path.write_text(probe(), encoding="utf8")
        exe = path.with_suffix(".exe")
        subprocess.run(["rustc", "--edition=2024", "-O", str(path), "-o", str(exe)], check=True)
        subprocess.run([str(exe)], check=True)
