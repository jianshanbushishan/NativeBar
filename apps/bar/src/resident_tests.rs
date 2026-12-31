//! Isolate process-wide costs in a fresh test process, without registering a bar or changing the desktop.
//! cargo test --release -p nativebar bench_resident -- --ignored --nocapture --test-threads=1
//! Set NATIVEBAR_BENCH_NO_RADIOS=1 to avoid WLAN and WinRT permission requests during remote work.
use super::*;
use windows_sys::Win32::System::{
    Diagnostics::ToolHelp::*, ProcessStatus::*, Threading::{GetCurrentProcess, GetCurrentProcessId},
};

fn sample(stage: &str) {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        assert_ne!(snapshot, INVALID_HANDLE_VALUE);
        let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as _, ..Default::default() };
        let mut count = 0;
        let mut more = Thread32First(snapshot, &mut entry);
        while more != 0 {
            if entry.th32OwnerProcessID == GetCurrentProcessId() { count += 1; }
            more = Thread32Next(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let mut m = PROCESS_MEMORY_COUNTERS_EX2 { cb: size, ..Default::default() };
        if K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut m).cast(), size) == 0 {
            m.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            assert_ne!(K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut m).cast(), m.cb), 0);
        }
        let mib = |bytes: usize| bytes as f64 / 1048576.;
        let private = if m.PrivateWorkingSetSize == 0 { "n/a".to_string() } else { format!("{:.2} MiB", mib(m.PrivateWorkingSetSize)) };
        eprintln!("{stage:20} WS {:6.2} MiB  commit {:6.2} MiB  private resident {private}  threads {count}", mib(m.WorkingSetSize), mib(m.PrivateUsage));
    }
}

unsafe fn frame(w: i32, h: i32) -> surface::Surface {
    let mut s = surface::Surface::default();
    assert!(s.resize(null_mut(), w, h, true));
    let font = s.font("Segoe UI", 18, 400);
    let old = SelectObject(s.dc, font);
    PatBlt(s.dc, 0, 0, w, h, BLACKNESS);
    i18n::dwrite::begin_text_frame(s.dc, w, h);
    for top in (0..h).step_by(40) {
        let r = RECT { left: 8, top, right: w, bottom: top + 40 };
        assert!(i18n::dwrite::draw_text(s.dc, "NativeBar 任务栏 12:34", r, 0xffffff, DT_SINGLELINE));
    }
    i18n::dwrite::finish_text_frame();
    SelectObject(s.dc, old);
    GdiFlush();
    s
}

#[test]
#[ignore = "local Windows memory probe with application catalog, network, audio and WinRT reads"]
fn bench_resident() {
    let radios = std::env::var_os("NATIVEBAR_BENCH_NO_RADIOS").as_deref() != Some(std::ffi::OsStr::new("1"));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        sample("STA");
        let bar = frame(3840, 96);
        sample("bar");
        if radios { read_wifi(); }
        read_volume();
        sample(if radios { "network + audio" } else { "audio only" });
        let panel = frame(840, 960);
        sample("panel");
        drop(panel);
        sample("panel closed");
        let started = std::time::Instant::now();
        thread::spawn(fly::load_apps).join().unwrap();
        eprintln!("catalog elapsed {:?}", started.elapsed());
        thread::sleep(std::time::Duration::from_secs(2));
        sample("Start catalog");
        if radios {
            quick::refresh();
            thread::sleep(std::time::Duration::from_secs(3));
            sample("quick settings");
        } else {
            eprintln!("Skipped WLAN and Quick Settings (NATIVEBAR_BENCH_NO_RADIOS=1)");
        }
        assert!(residency::reclaim());
        sample("after heap reclaim");
        drop(bar);
        i18n::dwrite::release_idle_resources();
        assert!(residency::reclaim());
        sample("after graphics idle");
        let started = std::time::Instant::now();
        let _bar = frame(3840, 96);
        eprintln!("first frame after idle {:?}", started.elapsed());
        sample("bar redrawn");
    }
}
