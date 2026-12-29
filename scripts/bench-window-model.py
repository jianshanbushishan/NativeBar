"""Isolated comparison of the Rust focus/title hot paths against 124a75f6.

Run at the repo root with python -X utf8 scripts/bench-window-model.py.
Only the pure event/index/signature/damage algorithms run. A foreground switch
is one delivered batch, a burst is 100 notifications in one batch. Counts are
requests for a settled, single, opaque bar with one listed window per button,
before OS coalescing and animation. No Win32 calls, renderer or live taskbar.
"""
from pathlib import Path
import subprocess
import tempfile

SRC = Path("plugins/topbar/src")


def old(name):
    return subprocess.check_output(["git", "show", f"124a75f6:{SRC.as_posix()}/{name}"]).decode()


def section(text, first, after):
    start = text.index(first)
    return text[start:text.index(after, start)]


def changes(text):
    return section(text, "#[derive(Default)]\nstruct Changes", "pub(crate) unsafe fn schedule_full")


def probe():
    events = old("events.rs")
    baseline = old("buttons/status.rs")
    model = (SRC / "buttons/model.rs").read_text(encoding="utf8").replace("struct WindowModel", "pub struct WindowModel")
    damage = (SRC / "paint/apps_damage.rs").read_text(encoding="utf8").replace("struct AppFrame", "pub struct AppFrame")
    update = section(baseline, "let Some(b) = buttons.iter_mut()", "    });\n    if found")
    sig = section(events, "for b in buttons {", "    });\n    let p = pal();")
    known = section(events, "b.iter().any(|b| b.wins.contains(&w))", ");\n    let top")
    return (HARNESS
            .replace("// BASE_QUEUE", changes(events))
            .replace("// NEXT_QUEUE", changes((SRC / "events.rs").read_text(encoding="utf8")))
            .replace("// BASE_HASH", section(events, "fn hash_windows", "/// Hash of the window"))
            .replace("// BASE_UPDATE", update)
            .replace("// BASE_SIG", sig.replace("IsIconic(w)", "black_box(w.is_null() as i32)"))
            .replace("base_known()", known)
            .replace("// MODEL", section(model, "#[derive(Clone, Copy, Debug", "pub(super) fn replace"))
            .replace("// FRAME", section(damage, "#[derive(Clone, Copy)]\nstruct Slot", "pub(crate) fn forget")))


HARNESS = r"""
#![allow(dead_code)]
use std::{collections::HashMap, hash::{Hash, Hasher}, hint::black_box, ptr::null_mut, time::Instant};
type HWND = *mut std::ffi::c_void;
#[derive(Clone,Copy)]
struct RECT { left:i32, top:i32, right:i32, bottom:i32 }
struct Btn { wins:Vec<HWND>, mon:isize, title:String, pin:Option<usize>, icon:HWND }
#[derive(Default,Debug,PartialEq)]
struct Counts { rebuilds:usize, full:usize, cells:usize, signature_visits:usize }
mod baseline {
    use super::*;
    // BASE_QUEUE
    // BASE_HASH
    fn change(buttons:&mut [Btn], w:HWND, title:Option<String>, focus:bool) -> bool {
        let mon = 0;
        // BASE_UPDATE
    }
    pub fn step(b:&mut [Btn], ws:&[HWND], title:bool, last:&mut u64, c:&mut Counts) {
        let mut changes = Changes::default();
        for &w in ws {
            let known = base_known();
            changes.queue(if title {0x800C} else {3}, w, known);
        }
        if let Some(w) = changes.focus { changes.titles.insert(w); }
        if changes.full || !changes.titles.into_iter().all(|w|
            change(b,w,title.then(|| "edited".into()),changes.focus==Some(w))) { c.rebuilds+=1; }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let buttons = &*b;
        // BASE_SIG
        changes.focus.hash(&mut h);
        let signature = black_box(h.finish());
        c.signature_visits += b.len();
        if *last != signature { c.full += 1; *last = signature; }
    }
}
mod current {
    use super::*;
    // NEXT_QUEUE
    // MODEL
    // FRAME
    pub fn setup(b:&[Btn], split:bool) -> (WindowModel, AppFrame) {
        let mut model = WindowModel::default();
        model.rebuild(&[],b,split,b.last().unwrap().wins[0], |_| (1,false));
        let mut f = AppFrame { ready:true,revision:model.revision,..Default::default() };
        for i in 0..b.len() {
            let left = i as i32 * 36;
            let r = RECT {left,top:0,right:left+32,bottom:40};
            f.slots.insert(i,Slot { index:i,button:r,damage:r,labeled:split });
        }
        (model,f)
    }
    pub fn step(state:&mut (WindowModel,AppFrame), b:&mut [Btn], ws:&[HWND], title:bool,c:&mut Counts) {
        let (model,f)=state;
        let mut changes=Changes::default();
        for &w in ws {
            changes.queue(if title {0x800C} else {3},w,model.target(w).is_some());
        }
        if let Some(w) = changes.focus { changes.updates.insert(w); }
        let samples=changes.updates.iter().map(|&w|Sample {
            w,pid:1,mon:0,iconic:false,title:title.then(||"edited".into())
        }).collect();
        let Some(dirty) = model.apply(b,samples,changes.focus).filter(|_|!changes.full) else { c.rebuilds+=1; return };
        for t in dirty {
            if black_box(f.queue(t.index,model.revision)).is_none() { c.full+=1; }
        }
        c.cells+=f.pending.len();
        f.pending.clear();
    }
}
fn main() {
    for (n,burst,title) in [(50,false,false),(50,true,false),(50,false,true),(500,false,false)] {
        let trace: Vec<_> = (0..100).map(|i| ((i+1)%n+1) as HWND).collect();
        let chunks=if burst {100} else {1};
        for old in [true,false] {
            let mut times=Vec::new();
            let mut counts=Counts::default();
            for run in 0..105 {
                let mut b: Vec<_> = (1..=n).map(|i| Btn {
                    wins:vec![i as HWND],mon:0,pin:None,icon:null_mut(),title:format!("Window {i}")
                }).collect();
                let mut state=current::setup(&b,title);
                counts=Counts::default();
                let mut last=0;
                let start=Instant::now();
                for batch in trace.chunks(chunks) {
                    if old { baseline::step(&mut b,black_box(batch),title,&mut last,&mut counts); }
                    else { current::step(&mut state,&mut b,black_box(batch),title,&mut counts); }
                }
                let elapsed=start.elapsed().as_nanos();
                black_box(&b);
                if run>=5 { times.push(elapsed); }
            }
            times.sort_unstable();
            println!("{} n={n} events=100 batch={chunks} title={title} median_ns={} p95_ns={} {counts:?}",
                if old {"124a75f6"} else {"worktree"}, times[49],times[94]);
            assert_eq!(counts.rebuilds,0);
            assert_eq!(counts.full,if !old {0} else if title {50} else {100/chunks});
            if !old { assert_eq!(counts.cells, if title {50} else if burst {2} else {200}); }
        }
    }
}
"""


if __name__ == "__main__":
    Path("target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir="target") as folder:
        path = Path(folder) / "window_probe.rs"
        path.write_text(probe(), encoding="utf8")
        exe = path.with_suffix(".exe")
        subprocess.run(["rustc", "--edition=2024", "-O", str(path), "-o", str(exe)], check=True)
        subprocess.run([str(exe)], check=True)
