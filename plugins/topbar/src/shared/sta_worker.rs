//! An on-demand shell worker. Its STA and local state live for a burst of requests.
use std::{sync::{Mutex, mpsc::{Receiver, Sender, channel}}, time::Duration};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

struct Apartment(bool);

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 { unsafe { CoUninitialize() }; }
    }
}

pub(crate) struct StaWorker<T, S> {
    sender: Mutex<Option<Sender<T>>>,
    idle: Duration,
    init: fn() -> S,
    handle: fn(&mut S, T, &Receiver<T>),
}

impl<T: Send + 'static, S: 'static> StaWorker<T, S> {
    pub(crate) const fn new(idle: Duration, init: fn() -> S, handle: fn(&mut S, T, &Receiver<T>)) -> Self {
        Self { sender: Mutex::new(None), idle, init, handle }
    }

    pub(crate) fn submit(&'static self, mut item: T) -> bool {
        let mut slot = self.sender.lock().unwrap();
        if let Some(tx) = slot.as_ref() {
            match tx.send(item) {
                Ok(()) => return true,
                Err(err) => item = err.0,
            }
        }
        let (tx, rx) = channel();
        *slot = super::spawn(move || {
            let _com = Apartment(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() });
            let mut state = (self.init)();
            (self.handle)(&mut state, item, &rx);
            while let Some(next) = rx.recv_timeout(self.idle).ok().or_else(|| self.retire_if_empty(&rx)) {
                (self.handle)(&mut state, next, &rx);
            }
        }).then_some(tx);
        slot.is_some()
    }

    /// A sender may have queued work just after the timeout. Recheck under the
    /// same lock as submit so every arrival reaches this worker or starts a new one.
    fn retire_if_empty(&self, rx: &Receiver<T>) -> Option<T> {
        let mut slot = self.sender.lock().unwrap();
        let item = rx.try_recv().ok();
        if item.is_none() { *slot = None; }
        item
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::{self, ThreadId};

    #[test]
    fn arrival_between_timeout_and_retirement_is_not_lost() {
        let worker = StaWorker::new(Duration::ZERO, || (), |_, _: u8, _| {});
        let (tx, rx) = channel();
        *worker.sender.lock().unwrap() = Some(tx.clone());
        tx.send(7).unwrap();
        assert_eq!(worker.retire_if_empty(&rx), Some(7));
        assert!(worker.sender.lock().unwrap().is_some());
        assert_eq!(worker.retire_if_empty(&rx), None);
        assert!(worker.sender.lock().unwrap().is_none());
    }

    #[test]
    fn burst_reuses_the_sta_then_releases_state_and_restarts() {
        struct State(Option<Sender<ThreadId>>);
        impl Drop for State {
            fn drop(&mut self) {
                if let Some(tx) = self.0.take() { let _ = tx.send(thread::current().id()); }
            }
        }
        struct Job { reply: Sender<ThreadId>, wait: Option<Receiver<()>> }
        const LIMIT: Duration = Duration::from_secs(5);
        static WORK: StaWorker<Job, State> = StaWorker::new(Duration::ZERO, || State(None), |s, job, _| {
            job.reply.send(thread::current().id()).unwrap();
            s.0 = Some(job.reply);
            if let Some(rx) = job.wait { rx.recv_timeout(LIMIT).unwrap(); }
        });
        let (reply, events) = channel();
        let (resume, wait) = channel();
        assert!(WORK.submit(Job { reply: reply.clone(), wait: Some(wait) }));
        let first = events.recv_timeout(LIMIT).unwrap();
        assert!(WORK.submit(Job { reply: reply.clone(), wait: None }));
        resume.send(()).unwrap();
        assert_eq!(events.recv_timeout(LIMIT).unwrap(), first);
        assert_eq!(events.recv_timeout(LIMIT).unwrap(), first); // state dropped
        assert!(WORK.submit(Job { reply, wait: None }));
        let second = events.recv_timeout(LIMIT).unwrap();
        assert_ne!(first, second);
        assert_eq!(events.recv_timeout(LIMIT).unwrap(), second);
    }
}
