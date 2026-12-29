//! topbar: built-in CPU, RAM, GPU and network speed widgets on the bar (#205).
//! They sit as small pills between the tray icons and the system group. Not on a side bar: text does not fit.
//!
//! A pill keeps the room it was given so changing digits ("CPU 9%" vs "CPU 100%") never shifts icons sideways (#466).
use super::*;
use std::sync::{Arc, LazyLock, Mutex};

mod net;
mod sampling;
use sampling::gpu_load;
use net::{NetUnit, Rates, format_rate, net_octets, rates};

static OWN: LazyLock<Mutex<Arc<[String]>>> = LazyLock::new(|| Mutex::new(Arc::default()));
static TIMES: Mutex<(u64, u64)> = Mutex::new((0, 0));

/// Percent busy between two (idle, total) readings.
fn busy(was: (u64, u64), now: (u64, u64)) -> u64 {
    let (idle, total) = (now.0.saturating_sub(was.0), now.1.saturating_sub(was.1));
    if total == 0 { 0 } else { (total.saturating_sub(idle) * 100 + total / 2) / total }
}

fn net_text(mode: u32) -> String {
    static LAST: Mutex<Rates> = Mutex::new(None);
    let unit = NetUnit::from_opt(mode);
    let (down, up) = rates(&mut LAST.lock().unwrap(), net_octets()).unwrap_or((0, 0));
    format!("↓{} ↑{}", format_rate(down, unit), format_rate(up, unit))
}

const HISTORY: usize = 6;
static LOAD: Mutex<[u8; HISTORY]> = Mutex::new([0; HISTORY]);

fn record(samples: &mut [u8; HISTORY], percent: u8) -> bool {
    let before = *samples;
    samples.rotate_left(1);
    samples[HISTORY - 1] = percent;
    *samples != before
}

pub(crate) fn meter_width() -> i32 {
    if crate::opt(Opt::CpuWidget) == 2 && !vert() { sc(30) } else { 0 }
}

pub(crate) fn cpu_tip() -> String {
    format!("CPU {}%", LOAD.lock().unwrap()[HISTORY - 1])
}

unsafe fn paint_meter(dc: HDC, left: i32, mid: i32, w: i32) {
    let p = pal();
    let samples = *LOAD.lock().unwrap();
    let h = sc(18);
    let start = left + (w - sc(23)) / 2;
    for (i, &pct) in samples.iter().enumerate() {
        let x = i as i32 * 4;
        let r = RECT { left: start + sc(x), right: start + sc(x + 3), top: mid - h / 2, bottom: mid - h / 2 + h };
        fill(dc, r, mix(p.bg, p.text, 0.14), sc(2));
        let height = ((h * pct as i32 + 50) / 100).max(sc(2));
        let color = if i == HISTORY - 1 { p.text } else { p.accent };
        fill(dc, RECT { top: r.bottom - height, ..r }, color, sc(2));
    }
}

fn cpu_times() -> (u64, u64) {
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let mut t: [FILETIME; 3] = unsafe { zeroed() };
    let [idle, kernel, user] = &mut t;
    unsafe { GetSystemTimes(idle, kernel, user) };
    let n = |f: &FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    (n(&t[0]), n(&t[1]) + n(&t[2]))
}

fn mem_load() -> u32 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    unsafe { GlobalMemoryStatusEx(&mut m) };
    m.dwMemoryLoad
}

/// Main and secondary bars share the same edge. Neither vertical layout renders telemetry.
pub(crate) fn visible() -> bool { enabled() && !vert() }

pub(crate) fn enabled() -> bool {
    [Opt::CpuWidget, Opt::MemWidget, Opt::GpuWidget, Opt::NetWidget].into_iter().any(|o| opt(o) != 0)
}

fn own() -> (Vec<String>, bool) {
    let mut changed = false;
    let mut v = Vec::new();
    let mut cpu: Option<String> = None;
    if crate::opt(Opt::CpuWidget) != 0 {
        let now = cpu_times();
        let was = std::mem::replace(&mut *TIMES.lock().unwrap(), now);
        let pct = busy(was, now) as u8;
        if crate::opt(Opt::CpuWidget) == 2 {
            changed = record(&mut LOAD.lock().unwrap(), pct);
        } else {
            cpu = Some(format!("CPU {pct}%"));
        }
    }
    let mut ram: Option<String> = None;
    if crate::opt(Opt::MemWidget) != 0 {
        ram = Some(format!("RAM {}%", mem_load()));
    }
    match (cpu, ram) {
        (Some(c), Some(r)) if crate::opt(Opt::CompactStats) != 0 => v.push(format!("{c}\n{r}")),
        (c, r) => {
            v.extend(c);
            v.extend(r);
        }
    }
    if crate::opt(Opt::GpuWidget) != 0 {
        v.push(format!("GPU {}%", gpu_load()));
    }
    let net_mode = crate::opt(Opt::NetWidget);
    static LAST_NET: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if LAST_NET.swap(net_mode, std::sync::atomic::Ordering::Relaxed) != net_mode {
        SLOTS.lock().unwrap().0.clear();
    }
    if net_mode != 0 {
        v.push(net_text(net_mode));
    }
    (v, changed)
}

fn texts() -> Arc<[String]> {
    OWN.lock().unwrap().clone()
}

/// Once a second: true when a widget's text changed.
pub(crate) fn poll() -> bool {
    if vert() { return false; }
    let (new, meter_changed) = own();
    let mut current = OWN.lock().unwrap();
    if **current == new { return meter_changed; }
    *current = new.into();
    true
}

/// The widest a built-in pill can get so percentage changes never wobble the bar.
fn sample(s: &str) -> &str {
    let reading = |name: &str| s.strip_prefix(name).and_then(|v| v.strip_suffix('%')).is_some_and(|v| v.parse::<u8>().is_ok());
    if s.contains('\n') {
        "CPU 100%\nRAM 100%"
    } else if reading("CPU ") {
        "CPU 100%"
    } else if reading("RAM ") {
        "RAM 100%"
    } else if reading("GPU ") {
        "GPU 100%"
    } else if s.starts_with('↓') {
        if s.contains("Mb/s") {
            "↓9999Mb/s ↑9999Mb/s"
        } else if s.contains("MB/s") {
            "↓999MB/s ↑999MB/s"
        } else {
            "↓999M ↑999M"
        }
    } else {
        s
    }
}

const PAD: i32 = 10;
const GAP: i32 = 4;

/// At most four active font/scale combinations, matching the bar's font cache.
/// Readings change every second but their widest samples normally stay identical.
#[derive(Default)]
struct SlotCache(Vec<SlotMetrics>);

struct SlotMetrics {
    scale: u32,
    font: clock_width::FontId,
    samples: Vec<String>,
    widths: Arc<[i32]>,
}

static SLOTS: Mutex<SlotCache> = Mutex::new(SlotCache(Vec::new()));

impl SlotCache {
    fn get(&self, scale: u32, font: clock_width::FontId, t: &[String]) -> Option<Arc<[i32]>> {
        self.0.iter().find(|m| m.scale == scale && m.font == font
            && m.samples.iter().map(String::as_str).eq(t.iter().map(|s| sample(s)))).map(|m| m.widths.clone())
    }

    fn insert(&mut self, scale: u32, font: clock_width::FontId, t: &[String], mut widths: Vec<i32>) -> Arc<[i32]> {
        if let Some(i) = self.0.iter().position(|m| m.scale == scale && m.font == font) {
            let last = self.0.swap_remove(i);
            if last.widths.len() == widths.len() {
                for (w, &old) in widths.iter_mut().zip(last.widths.iter()) { *w = (*w).max(old); }
            }
        }
        if self.0.len() == 4 { self.0.remove(0); }
        let widths: Arc<[i32]> = widths.into();
        self.0.push(SlotMetrics { scale, font, samples: t.iter().map(|s| sample(s).to_owned()).collect(), widths: widths.clone() });
        widths
    }
}

unsafe fn slots(dc: HDC, f: HFONT, t: &[String]) -> Arc<[i32]> {
    let scale = display_scale().to_bits();
    let font = clock_width::font_id(f);
    if let Some(id) = font && let Some(hit) = SLOTS.lock().unwrap().get(scale, id, t) { return hit; }

    // Keep GDI/DirectWrite work outside the cache lock. Layout needs a DC only on a miss.
    let own_dc = dc.is_null();
    let dc = if own_dc { CreateCompatibleDC(null_mut()) } else { dc };
    if dc.is_null() { return Arc::default(); }
    let cell = text_size(dc, f, "0").0.max(1);
    let widths: Vec<_> = t.iter().map(|s| {
        let want = sample(s).lines().map(|l| text_size(dc, f, l).0).max().unwrap_or(0) + 2 * sc(PAD);
        (want + cell - 1) / cell * cell
    }).collect();
    if own_dc { DeleteDC(dc); }
    match font {
        Some(id) => SLOTS.lock().unwrap().insert(scale, id, t, widths),
        None => widths.into(),
    }
}

/// The width the widgets take on the bar (0 without any, or on a side bar).
pub(crate) fn width() -> i32 {
    let t = texts();
    if t.is_empty() || vert() {
        return meter_width();
    }
    unsafe {
        let [_, f_small, _, _] = bar_fonts();
        let w = slots(null_mut(), f_small, &t).iter().map(|w| w + sc(GAP)).sum::<i32>() + sc(GAP);
        w + meter_width()
    }
}

pub(crate) unsafe fn paint(dc: HDC, x0: i32, top: i32, bot: i32) {
    if !vert() { paint_for(dc, x0, top, bot, bar_alpha()); }
}

pub(crate) unsafe fn paint_for(dc: HDC, x0: i32, top: i32, bot: i32, alpha: u8) {
    let meter = meter_width();
    if meter > 0 { paint_meter(dc, x0, (top + bot) / 2, meter); }
    let t = texts();
    if t.is_empty() { return; }
    let [_, f_small, _, _] = bar_fonts();
    let ws = slots(dc, f_small, &t);
    let mut x = x0 + meter + sc(GAP);
    let (pt, pb) = (top + sc(4), bot - sc(4));
    for (i, s) in t.iter().enumerate() {
        let w = ws.get(i).copied().unwrap_or(0);
        let r = RECT { left: x, top: pt, right: x + w, bottom: pb };
        let pill = mix(pal().bg, pal().hover, 0.8);
        if alpha == 255 { fill(dc, r, pill, sc(8)); }
        SelectObject(dc, f_small);
        if s.contains('\n') {
            let slot = (pb - pt) / s.lines().count() as i32;
            for (k, l) in s.lines().enumerate() {
                let lt = pt + k as i32 * slot;
                text(dc, l, RECT { top: lt, bottom: lt + slot, ..r }, pal().text, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        } else {
            text(dc, s, r, pal().text, DT_CENTER);
        }
        x = r.right + sc(GAP);
    }
}

#[cfg(test)]
mod tests {
    /// Offscreen layout work only. Run separately so global widget readings are isolated.
    /// cargo test --release -p topbar bench_bar_layout -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_bar_layout() {
        use super::*;
        let scale = SCALE.replace(1.25);
        let apps = TAPPS.replace((1..=24).map(|uid| {
            let guid = [uid as u8; 16];
            TIcon { hwnd: null_mut(), uid, guid, pid: 0, icon: null_mut(), cb: 0, ver: 0, hidden: false,
                standard_tip: false, tip: String::new(), key: format!("bench{uid}.exe"), overflow_key: format!("{:032x}", u128::from_be_bytes(guid)) }
        }).collect());
        let all = tray::TEST_SHOW_ALL.replace(Some(true));
        let old = std::mem::replace(&mut *OWN.lock().unwrap(), ["CPU 12%", "RAM 56%", "GPU 4%", "↓12K ↑3M"].map(String::from).into());
        fn run<T>(label: &str, f: impl Fn() -> T) {
            std::hint::black_box(f());
            let mut times = [0u128; 5];
            for time in &mut times {
                let start = std::time::Instant::now();
                for _ in 0..2000 { std::hint::black_box(f()); }
                *time = start.elapsed().as_nanos() / 2000;
            }
            times.sort_unstable();
            eprintln!("{label} median {} ns/call {times:?}", times[2]);
        }
        run("clock", clock_width_for);
        run("widgets", width);
        run("tray", tray_count);
        run("layout", || layout(2560));
        *OWN.lock().unwrap() = old;
        tray::TEST_SHOW_ALL.set(all);
        TAPPS.set(apps);
        SCALE.set(scale);
    }

    #[test]
    fn rates_are_short() {
        let rate = |b| super::format_rate(b, super::NetUnit::Auto);
        assert_eq!(rate(0), "0B");
        assert_eq!(rate(999), "999B");
        assert_eq!(rate(1000), "1K");
        assert_eq!(rate(34 * 1024), "34K");
        assert_eq!(rate(1_500_000), "1.4M");
        assert_eq!(rate(120 * 1048576), "120M");
        assert_eq!(rate(u64::MAX), "999M");
    }

    #[test]
    fn processor_load_is_the_share_not_idle() {
        assert_eq!(super::busy((100, 200), (150, 400)), 75);
        assert_eq!(super::busy((0, 0), (0, 0)), 0);
    }

    #[test]
    fn meter_keeps_six_samples_and_stops_repainting_at_rest() {
        let mut samples = [0; super::HISTORY];
        for v in [100, 0, 25, 50, 75, 99, 30] {
            assert!(super::record(&mut samples, v));
        }
        assert_eq!(samples, [0, 25, 50, 75, 99, 30]);
        for _ in 0..5 { assert!(super::record(&mut samples, 30)); }
        assert!(!super::record(&mut samples, 30));
    }

    #[test]
    fn a_built_in_pill_is_measured_at_its_widest() {
        assert_eq!(super::sample("CPU 9%"), "CPU 100%");
        assert_eq!(super::sample("RAM 7%"), "RAM 100%");
        assert_eq!(super::sample("GPU 5%"), "GPU 100%");
        assert_eq!(super::sample("CPU 100%"), "CPU 100%");
        assert_eq!(super::sample("↓34K ↑12K"), "↓999M ↑999M");
        assert_eq!(super::sample("↓1.4MB/s ↑0.2MB/s"), "↓999MB/s ↑999MB/s");
        assert_eq!(super::sample("↓12Mb/s ↑1.6Mb/s"), "↓9999Mb/s ↑9999Mb/s");
    }

    #[test]
    fn bars_of_different_scales_keep_their_own_widths() {
        let mut cache = super::SlotCache::default();
        let font = (-12, 400, 0, [0; 32]);
        let t = ["CPU 5%".to_owned(), "RAM 25%".to_owned()];
        cache.insert(1, font, &t, vec![70, 75]);
        cache.insert(2, font, &t, vec![100, 110]);
        let next = ["CPU 100%".to_owned(), "RAM 3%".to_owned()];
        assert_eq!(&*cache.get(1, font, &next).unwrap(), &[70, 75]);
        assert_eq!(&*cache.get(2, font, &next).unwrap(), &[100, 110]);
        assert!(cache.get(1, (-14, 400, 0, [0; 32]), &next).is_none());
        assert!(cache.get(1, font, &next[..1]).is_none());
        let gpu = ["GPU 1%".to_owned(), "RAM 80%".to_owned()];
        assert!(cache.get(1, font, &gpu).is_none());
        assert_eq!(&*cache.insert(1, font, &gpu, vec![65, 80]), &[70, 80]);
        assert_eq!(&*cache.insert(1, font, &gpu[..1], vec![65]), &[65]);
        for scale in 3..50 { cache.insert(scale, font, &t, vec![70, 75]); }
        assert_eq!(cache.0.len(), 4);
    }

    #[test]
    fn the_compact_pill_is_measured_at_both_lines_widest() {
        assert_eq!(super::sample("CPU 9%\nRAM 7%"), "CPU 100%\nRAM 100%");
        assert!(super::sample("CPU 9%\nRAM 7%").lines().all(|l| super::sample(l) == l));
    }
}
