//! A secondary monitor initially uses the primary icon. Shell work, including WM_GETICON,
//! runs on a short-lived STA. Only copied, owned handles cross the thread boundary.
use super::*;
use std::{sync::mpsc::{self, Receiver, Sender}, time::Duration};

pub(crate) const READY: u32 = WM_APP + 161;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Source {
    Pin(usize),
    Window(usize),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Version { pid: u32, stamp: u64, icon: usize, pixels: i32 }

struct Icon(usize);
impl Drop for Icon {
    fn drop(&mut self) {
        if self.0 != 0 { unsafe { icon_contrast::destroy_tray_icon(self.0 as HICON) }; }
    }
}

enum State { Loading(Receiver<Icon>), Ready(Icon) }
struct Entry { version: Version, state: State }

thread_local! {
    static CACHE: RefCell<HashMap<(Source, u32), Entry>> = RefCell::new(HashMap::new());
}

struct Request {
    source: Source,
    version: Version,
    scale: f32,
    pin: Option<(Vec<u16>, String)>,
    aumid: String,
    send: Sender<Icon>,
}

static WORKER: shared::StaWorker<Request, ()> = shared::StaWorker::new(Duration::from_secs(2), || (), |_, job, _| unsafe {
    SCALE.set(job.scale);
    let icon = match (job.source, job.pin) {
        (Source::Pin(_), Some((link, target))) => lnk_icon(&link, &target),
        (Source::Window(w), _) if tray::window_pid(w as HWND) == job.version.pid => {
            let borrowed = win_icon(w as HWND, &job.aumid);
            if borrowed.is_null() { null_mut() } else { CopyIcon(borrowed) }
        }
        _ => null_mut(),
    };
    // The worker's thread-local source caches can contain icons at different sizes. Only the
    // UI cache is shared between requests. Drop the source handles after making our copy.
    for (_, h) in EXE_ICONS.take() { if !h.is_null() { DestroyIcon(h); } }
    paint::clear_exe_icons();
    if job.send.send(Icon(icon as usize)).is_ok() {
        let bar = BAR.load(Relaxed) as HWND;
        if !bar.is_null() { PostMessageW(bar, READY, 0, 0); }
    }
});

fn version(source: Source, pixels: i32) -> Option<Version> {
    match source {
        Source::Window(w) => {
            let pid = unsafe { tray::window_pid(w as HWND) };
            if pid == 0 { return None; }
            META.with_borrow(|m| m.get(&w).filter(|e| e.0 == pid).map(|e| Version {
                pid, stamp: e.1, icon: e.3 as usize, pixels,
            }))
        }
        Source::Pin(i) => PINS.with_borrow(|pins| pins.get(i).map(|p| Version {
            pid: 0, stamp: key_of((&p.lnk, &p.target)), icon: p.icon as usize, pixels,
        })),
    }
}

pub(super) fn lookup(button: &Btn, fallback: HICON, scale: f32) -> HICON {
    let source = match (button.pin, button.wins.first()) {
        (Some(i), _) => Source::Pin(i),
        (_, Some(&w)) => Source::Window(w as usize),
        _ => return fallback,
    };
    let key = (source, scale.to_bits());
    let Some(current) = version(source, icon_px()) else { return fallback };
    CACHE.with_borrow_mut(|cache| {
        if let Some(entry) = cache.get(&key).filter(|entry| entry.version == current) {
            return match &entry.state {
                State::Ready(icon) if icon.0 != 0 => icon.0 as HICON,
                _ => fallback,
            };
        }
        let (pin, aumid) = match source {
            Source::Pin(i) => (PINS.with_borrow(|p| p.get(i).map(|p| (p.lnk.clone(), p.target.clone()))), String::new()),
            Source::Window(w) => (None, META.with_borrow(|m| m.get(&w).map(|e| e.2.clone()).unwrap_or_default())),
        };
        let (send, recv) = mpsc::channel();
        if WORKER.submit(Request { source, version: current, scale, pin, aumid, send }) {
            // Replacing an entry drops its receiver. Late replies can never populate a reused HWND.
            cache.insert(key, Entry { version: current, state: State::Loading(recv) });
        }
        fallback
    })
}

pub(crate) unsafe fn finish() {
    let mut changed = false;
    CACHE.with_borrow_mut(|cache| cache.retain(|&(source, _), entry| {
        let State::Loading(rx) = &entry.state else { return true };
        match rx.try_recv() {
            Ok(icon) if version(source, entry.version.pixels) == Some(entry.version) => {
                changed |= icon.0 != 0;
                entry.state = State::Ready(icon);
                true
            }
            Err(mpsc::TryRecvError::Empty) => true,
            _ => false,
        }
    }));
    if changed { invalidate(); }
}

pub(crate) fn forget_window(w: HWND) {
    CACHE.with_borrow_mut(|cache| cache.retain(|&(source, _), _| source != Source::Window(w as usize)));
}

pub(crate) fn prune() {
    CACHE.with_borrow_mut(|cache| {
        if cache.is_empty() { return; }
        let live: std::collections::HashSet<_> = BTNS.with_borrow(|buttons| buttons.iter()
            .flat_map(|b| b.wins.iter().map(|&w| w as usize)).collect());
        cache.retain(|&(source, _), entry| match source {
            Source::Window(w) => live.contains(&w),
            Source::Pin(_) => version(source, entry.version.pixels) == Some(entry.version),
        });
    });
}

pub(super) fn reset() { CACHE.with_borrow_mut(HashMap::clear); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_response_cannot_reach_a_reused_window_at_either_scale() {
        let v = Version { pid: 1, stamp: 1, icon: 3, pixels: 24 };
        let mut senders = vec![];
        for scale in [1.25f32, 1.5] {
            let (tx, rx) = mpsc::channel();
            senders.push(tx);
            CACHE.with_borrow_mut(|c| c.insert((Source::Window(42), scale.to_bits()), Entry { version: v, state: State::Loading(rx) }));
        }
        assert_eq!(CACHE.with_borrow(HashMap::len), 2);
        forget_window(42usize as HWND);
        assert!(senders.iter().all(|tx| tx.send(Icon(0)).is_err()));
        assert_ne!(v, Version { pid: 2, ..v });
        assert_ne!(v, Version { stamp: 2, ..v });
        assert_ne!(v, Version { pixels: 36, ..v });
    }
}
