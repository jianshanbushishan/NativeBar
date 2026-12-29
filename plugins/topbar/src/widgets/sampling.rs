//! Slow widget probes run independently. A tick never waits for a probe or queues a backlog.
use std::sync::{Mutex, mpsc::{self, SyncSender, TrySendError}};
use std::time::Duration;
use windows_sys::Win32::System::Performance::*;

pub(super) struct Sampler<T> {
    wake: Mutex<Option<SyncSender<()>>>,
    last: Mutex<Option<T>>,
}

impl<T: Copy + Send + 'static> Sampler<T> {
    pub(super) const fn new() -> Self {
        Self { wake: Mutex::new(None), last: Mutex::new(None) }
    }

    /// The zero-capacity channel accepts a tick only when the worker is waiting.
    /// Build thread-affine resources on that worker and release them after two missed
    /// battery-saver intervals (e.g. during a game or when a widget is turned off).
    pub(super) fn read<F: FnMut() -> T>(&'static self, init: impl FnOnce() -> F + Send + 'static) -> Option<T> {
        let mut wake = self.wake.lock().unwrap();
        let last = *self.last.lock().unwrap();
        if let Some(tx) = wake.as_ref() {
            match tx.try_send(()) {
                Ok(()) | Err(TrySendError::Full(())) => return last,
                Err(TrySendError::Disconnected(())) => {}
            }
        }
        let (tx, rx) = mpsc::sync_channel(0);
        *wake = crate::shared::spawn(move || {
            let mut sample = init();
            loop {
                let value = sample();
                *self.last.lock().unwrap() = Some(value);
                if rx.recv_timeout(Duration::from_secs(12)).is_err() { break; }
            }
        }).then_some(tx);
        last
    }
}

struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    buffer: Vec<u64>,
}

impl Drop for Gpu {
    fn drop(&mut self) { unsafe { PdhCloseQuery(self.query); } }
}

impl Gpu {
    fn open() -> Option<Self> {
        unsafe {
            let mut query = std::ptr::null_mut();
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 { return None; }
            let mut gpu = Self { query, counter: std::ptr::null_mut(), buffer: Vec::new() };
            let path = crate::wide(r"\GPU Engine(*)\Utilization Percentage");
            (PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut gpu.counter) == 0).then_some(gpu)
        }
    }

    fn sample(&mut self) -> u32 {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 { return 0; }
            // Reuse the aligned array. Ask for more space only if the instance list grew.
            let mut count = 0;
            let mut size = (self.buffer.len() * 8) as u32;
            let mut items = if size == 0 { std::ptr::null_mut() } else { self.buffer.as_mut_ptr().cast() };
            let mut status = PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, items);
            if status == PDH_MORE_DATA && size > 0 {
                self.buffer.resize((size as usize).div_ceil(8) + 8, 0);
                items = self.buffer.as_mut_ptr().cast();
                status = PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, items);
            }
            if status != 0 || items.is_null() { return 0; }
            let entries = std::slice::from_raw_parts(items, count as usize);
            busiest_engine(entries.iter().filter_map(|it| {
                if it.szName.is_null() || it.FmtValue.CStatus != 0 { return None; }
                let n = (0..).take_while(|&n| *it.szName.add(n) != 0).count();
                Some((std::slice::from_raw_parts(it.szName, n), it.FmtValue.Anonymous.doubleValue))
            }))
        }
    }
}

pub(super) fn gpu_load() -> u32 {
    static GPU: Sampler<u32> = Sampler::new();
    GPU.read(|| {
        let mut gpu = Gpu::open();
        move || gpu.as_mut().map_or(0, Gpu::sample)
    }).unwrap_or(0)
}

/// Sum processes on the same engine. Borrow only for this sample, before PDH can overwrite the array.
fn busiest_engine<'a>(items: impl Iterator<Item = (&'a [u16], f64)>) -> u32 {
    const LUID: [u16; 5] = [108, 117, 105, 100, 95]; // "luid_"
    let mut sum = std::collections::HashMap::new();
    for (name, v) in items {
        let engine = name.windows(LUID.len()).position(|w| w == LUID).map_or(name, |i| &name[i..]);
        *sum.entry(engine).or_insert(0.0) += v;
    }
    sum.into_values().fold(0.0, f64::max).clamp(0.0, 100.0).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processes_of_one_engine_add_up() {
        let v = [("pid_1_luid_A_eng_0_engtype_3D", 20.0), ("pid_2_luid_A_eng_0_engtype_3D", 30.0),
            ("pid_1_luid_A_eng_1_engtype_Copy", 40.0), ("other", 35.0), ("different", 25.0)]
            .map(|(n, x)| (n.encode_utf16().collect::<Vec<_>>(), x));
        assert_eq!(busiest_engine(v.iter().map(|(n, x)| (n.as_slice(), *x))), 50);
        assert_eq!(busiest_engine([(&[][..], 150.0)].into_iter()), 100);
    }

    #[test]
    fn slow_read_returns_cached_value_and_reuses_one_worker_without_backlog() {
        static SAMPLE: Sampler<u32> = Sampler::new();
        *SAMPLE.last.lock().unwrap() = Some(7);
        let (go, wait) = mpsc::channel();
        let (started, events) = mpsc::channel();
        assert_eq!(SAMPLE.read(move || move || {
            started.send(std::thread::current().id()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).unwrap()
        }), Some(7));
        let worker = events.recv_timeout(Duration::from_secs(2)).unwrap();
        for _ in 0..100 { assert_eq!(SAMPLE.read(|| || 99), Some(7)); }
        go.send(9).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            assert!(std::time::Instant::now() < deadline);
            if let Ok(next) = events.recv_timeout(Duration::from_millis(5)) {
                assert_eq!(worker, next);
                assert_eq!(*SAMPLE.last.lock().unwrap(), Some(9));
                break;
            }
            SAMPLE.read(|| || 99);
        }
        SAMPLE.wake.lock().unwrap().take();
        go.send(11).unwrap();
    }
}
