//! Resource tests use only private icon copies. Benchmarks stay in a test
//! process, never start the bar and never modify taskbar settings.
use super::*;
use std::{hint::black_box, time::Instant};

fn path(n: u16, px: i32) -> Key {
    Key::Image(Source::Start(Arc::from([n, 0]), 42), px)
}

fn copy() -> Owned {
    let icon = unsafe { CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION)) };
    assert!(!icon.is_null());
    Owned(icon as usize)
}

fn released(icon: HICON) -> bool {
    let mut info = ICONINFO::default();
    unsafe {
        if GetIconInfo(icon, &mut info) == 0 { return true; }
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        false
    }
}

#[test]
fn wxwork_first_empty_registration_gets_an_icon_without_hover_and_real_frames_win() {
    unsafe {
        let w = CreateWindowExW(0, wide("STATIC").as_ptr(), null(), 0, 0, 0, 0, 0,
            HWND_MESSAGE, null_mut(), GetModuleHandleW(null()), null());
        assert!(!w.is_null());
        EXE_CACHE.with_borrow_mut(|c| c.insert(w as usize, (tray::window_pid(w), r"c:\app\wxwork.exe".into())));
        let previous = TAPPS.take();
        attach(w);
        let work = SERVICE.with_borrow(|s| s.work.clone());
        work.lock().unwrap().running = true; // Deliver controlled worker results through the real drain.
        let send = |op, flags, icon: HICON| {
            let mut m = [0u8; 964];
            m[4] = op;
            m[12..16].copy_from_slice(&(w as i32).to_le_bytes());
            m[16] = 7;
            m[20] = flags;
            m[28..32].copy_from_slice(&(icon as i32).to_le_bytes());
            let data = Cds { dw: 1, cb: m.len() as u32, p: m.as_ptr() };
            assert_eq!(tray::tray_proc(w, WM_COPYDATA, 0, &data as *const _ as LPARAM), 1);
        };
        let deliver = || {
            prune(); // No matching taskbar button.
            let mut q = work.lock().unwrap();
            let job = q.fifo.pop_front().unwrap();
            assert!(matches!(job.key, Key::Tray(..)));
            assert!(q.finish(job, Some(ResultData::Icon(copy()))));
            drop(q);
            drain(w);
        };
        let visible = || TAPPS.with_borrow(|icons| icons[0].visible_icon());
        let transparent = CreateIcon(null_mut(), 16, 16, 1, 1, [255; 32].as_ptr(), [0; 32].as_ptr());
        assert!(!transparent.is_null());
        send(0, 2, transparent);
        send(0, 2, null_mut());
        assert!(visible().is_null());
        deliver();
        let fallback = visible();
        assert!(!fallback.is_null() && !released(fallback));
        send(1, 2, transparent);
        assert_eq!(visible(), fallback);
        send(1, 2, LoadIconW(null_mut(), IDI_INFORMATION));
        assert!(!visible().is_null() && visible() != fallback);
        send(2, 0, null_mut());

        send(0, 0, null_mut()); // No NIF_ICON. A valid MODIFY beats the queued result.
        send(1, 2, LoadIconW(null_mut(), IDI_INFORMATION));
        let real = visible();
        deliver();
        assert_eq!(visible(), real);
        send(2, 0, null_mut());
        send(0, 2, -1isize as HICON);
        send(2, 0, null_mut());
        deliver();
        assert!(TAPPS.with_borrow(|icons| icons.is_empty()));
        TAPPS.set(previous);
        shutdown();
        EXE_CACHE.with_borrow_mut(|c| c.remove(&(w as usize)));
        DestroyIcon(transparent);
        DestroyWindow(w);
    }
}

#[test]
fn promotion_coalesces_and_pending_includes_unclaimed_results() {
    let mut q = Queue::default();
    for i in 0..4096 { q.request(path(i, 48), 1, false, Input::default); }
    assert_eq!(q.pending.len(), WORK_CAP);
    assert!(q.request(path(15, 48), 1, true, || panic!("duplicate")));
    assert_eq!(q.fifo.front().unwrap().key, path(15, 48));
    assert!(q.request(path(4097, 48), 1, true, Input::default));
    assert_eq!(q.fifo.front().unwrap().key, path(4097, 48));
    assert!(q.request(path(15, 36), 1, true, Input::default));
    let mut notifications = 0;
    while let Some(job) = q.fifo.pop_front() {
        assert!(q.request(job.key.clone(), 1, true, || panic!("already loading")));
        notifications += q.finish(job, Some(ResultData::Icon(Owned(0)))) as usize;
    }
    assert_eq!(notifications, 1);
    assert!(q.request(path(15, 48), 1, true, || panic!("already ready")));
    assert!(q.fifo.is_empty());
    assert!(!q.request(path(5000, 48), 1, true, Input::default));
    assert_eq!(q.drain(true).len(), WORK_CAP);
    assert!(q.request(path(5000, 48), 1, true, Input::default));
}

#[test]
fn cancellation_drops_late_handles_even_if_the_same_identity_is_reused() {
    let win = Window { hwnd: 7, pid: 1 };
    assert_ne!(Key::Inspect(win), Key::Inspect(Window { pid: 2, ..win }));
    for key in [Key::Inspect(win), path(1, 48), Key::Image(Source::Pin(4), 24)] {
        let mut q = Queue::default();
        assert!(q.request(key.clone(), 1, true, Input::default));
        let old = q.fifo.pop_front().unwrap();
        q.cancel(|_| true);
        assert!(q.request(key.clone(), 2, true, Input::default));
        let icon = copy();
        let handle = icon.0 as HICON;
        assert!(!q.finish(old, Some(ResultData::Icon(icon))));
        assert!(released(handle));
        assert!(q.pending.contains_key(&key));
        assert_eq!(q.fifo.len(), 1);
        assert!(q.ready.is_empty());
    }
}

#[test]
fn metadata_recheck_does_not_invalidate_shared_images_at_either_dpi() {
    let mut s = IconService::default();
    let win = Window { hwnd: 9, pid: 1 };
    let art = |name: &str| {
        let mut art = Artwork::default();
        art.id = name.into();
        Arc::new(art)
    };
    assert_eq!(s.update(win, art("a"), 21, copy(), 1), (true, true));
    let held = s.windows[&win].fallback.raw();
    for px in [24, 36] { s.bar.insert(Key::Image(Source::App(art("a")), px), copy()); }
    assert_eq!(s.update(win, art("a"), 21, copy(), 9_001), (false, false));
    assert_eq!(s.windows[&win].fallback.raw(), held);
    for px in [24, 36] {
        let key = Key::Image(Source::App(s.windows[&win].art.clone()), px);
        assert!(s.bar.lookup(&key, true).unwrap().0.is_some());
    }
    assert_eq!(s.update(win, art("a"), 22, copy(), 18_000), (false, true));
    assert_eq!(s.update(win, art("b"), 22, copy(), 27_000), (true, true));
    assert!(s.bar.lookup(&Key::Image(Source::App(art("b")), 24), true).is_none());
}

#[test]
fn cache_caps_transient_failures_per_size_and_retains_recent_entries() {
    let mut cache = Cache::default();
    for i in 0..4096 { cache.insert(path(i, 48), Owned(0)); }
    assert_eq!(cache.entries.len(), CACHE_CAP);
    assert!(!cache.entries.contains_key(&path(0, 48)));
    let k = path(3900, 48);
    assert!(cache.lookup(&k, true).is_none());
    cache.insert(k.clone(), Owned(0));
    assert!(cache.lookup(&k, true).is_none());
    cache.insert(k.clone(), Owned(0));
    assert!(cache.lookup(&k, true).unwrap().0.is_none());
    assert!(cache.lookup(&path(3900, 24), true).is_none());
    cache.trim();
    assert_eq!(cache.entries.len(), CLOSED_CAP);
    assert!(cache.entries.contains_key(&k));
    cache.entries.get_mut(&k).unwrap().retry_at = 0;
    assert!(cache.lookup(&k, true).is_none(), "retry after cooldown");
    cache.insert(k.clone(), copy());
    assert!(cache.lookup(&k, true).unwrap().0.is_some());
}

#[test]
fn a_dpi_change_reuses_the_last_good_image_until_the_next_one_is_ready() {
    let source = Source::Pin(42);
    SERVICE.with_borrow_mut(|s| {
        s.bar.insert(Key::Image(source.clone(), 24), copy());
        s.work.lock().unwrap().request(Key::Image(source.clone(), 30), 1, true, Input::default);
    });
    size_changed();
    SERVICE.with_borrow_mut(|s| {
        assert!(s.work.lock().unwrap().pending.is_empty());
        let previous = s.image(source.clone(), 24, true, Input::default);
        assert!(previous.0.is_some());
        assert_eq!(s.image(source.clone(), 36, true, Input::default).raw(), previous.raw());
        s.bar.insert(Key::Image(source.clone(), 36), copy());
        assert_ne!(s.image(source, 36, true, Input::default).raw(), previous.raw());
    });
    shutdown();
}

#[test]
fn start_icon_reuses_existing_cached_size_while_new_size_loads() {
    let source = Source::Start(Arc::from([b'a' as u16, 0]), 7);
    let mut s = IconService::default();
    s.start.insert(Key::Image(source.clone(), 48), copy());
    let cached = s.image(source.clone(), 48, true, Input::default);
    assert!(cached.0.is_some());
    // Requesting a folder mini-icon or denser row size immediately falls back to the cached icon
    // instead of flashing the generic application placeholder while the exact size renders.
    let fallback = s.image(source.clone(), 22, true, Input::default);
    assert_eq!(fallback.raw(), cached.raw());
    // Background prefetch (visible = false) still returns empty without false hits.
    assert!(s.image(source.clone(), 22, false, Input::default).0.is_none());
    // Once the exact size arrives, it supersedes the fallback.
    s.start.insert(Key::Image(source.clone(), 22), copy());
    assert_ne!(s.image(source, 22, true, Input::default).raw(), cached.raw());
}

#[test]
fn dying_window_reuses_cached_icon_without_queueing_new_work() {
    let mut s = IconService { host: 1, ..Default::default() };
    let live = Window { hwnd: 77, pid: 1234 };
    let mut art = Artwork::default();
    art.id = "studio".into();
    let art = Arc::new(art);
    s.update(live, art.clone(), 1, copy(), 100);
    let fallback_raw = s.windows[&live].fallback.raw();
    // Window just closed: GetWindowThreadProcessId returns pid 0 before timer 8 rebuilds BTNS.
    let dead = Window { hwnd: 77, pid: 0 };
    assert_eq!(s.window(dead, 24).raw(), fallback_raw);
    assert!(s.work.lock().unwrap().pending.is_empty(), "must not enqueue work for a dead HWND");
    // When a rendered image exists for an app with `has_image() == true`, prefer it over fallback.
    let mut app = Artwork::default();
    app.id = "app".into();
    // `is_app_frame` makes `has_image()` true without touching the filesystem.
    let live2 = Window { hwnd: 88, pid: 5678 };
    let mut art2 = Artwork::default();
    art2.id = "uwp".into();
    let art2 = Arc::new(art2);
    s.update(live2, art2.clone(), 2, copy(), 100);
    s.bar.insert(Key::Image(Source::App(art2), 32), copy());
    assert!(s.window(Window { hwnd: 88, pid: 0 }, 24).0.is_some());
    assert!(s.work.lock().unwrap().pending.is_empty());
}

#[test]
fn a_live_menu_or_card_outlives_eviction_and_shares_the_same_handle() {
    let mut cache = Cache::default();
    cache.insert(path(42, 48), copy());
    let first = cache.lookup(&path(42, 48), true).unwrap();
    let second = cache.lookup(&path(42, 48), true).unwrap();
    let handle = first.raw();
    assert_eq!(handle, second.raw());
    cache.entries.clear();
    drop(first);
    assert!(!released(handle));
    drop(second);
    assert!(released(handle));
}

#[test]
#[ignore = "process-wide USER/GDI counts, run in isolation"]
fn bench_icon_handles() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetGuiResources, GR_USEROBJECTS, GR_GDIOBJECTS};
    let objects = || unsafe {
        [GR_USEROBJECTS, GR_GDIOBJECTS].map(|kind| GetGuiResources(GetCurrentProcess(), kind))
    };
    drop(copy());
    let before = objects();
    let mut cache = Cache::default();
    for i in 0..4096 { cache.insert(path(i, 48), copy()); }
    let full = objects();
    assert_eq!(full[0] - before[0], CACHE_CAP as u32);
    let mut q = Queue::default();
    for i in 0..WORK_CAP as u16 {
        q.request(path(i, 48), 1, false, Input::default);
        let job = q.fifo.pop_front().unwrap();
        q.finish(job, Some(ResultData::Icon(copy())));
    }
    let pending = objects();
    assert_eq!(pending[0] - full[0], WORK_CAP as u32);
    q.cancel(|_| true);
    cache.trim();
    let closed = objects();
    assert_eq!(closed[0] - before[0], CLOSED_CAP as u32);
    drop(cache);
    println!("USER/GDI before={before:?} full={full:?} pending={pending:?} closed={closed:?} released={:?}", objects());
    assert_eq!(objects(), before);
}

/// Alternate the old synchronous call with a cold service lookup and wait
/// for the exact same Shell work to finish. The invisible message-only HWND
/// receives READY, no topbar window procedure, shell hooks or settings involved.
#[test]
#[ignore = "isolated paired shell benchmark"]
fn bench_icon_pairs() {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let host = CreateWindowExW(0, wide("STATIC").as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), null_mut(), null());
        assert!(!host.is_null());
        let mut service = IconService { host: host as usize, ..Default::default() };
        let target = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        let dir = PathBuf::from(std::env::var_os("NATIVEBAR_ICON_FIXTURE").unwrap());
        let mut pins = Vec::new();
        let mut buttons = Vec::new();
        for i in 0..20 {
            let file = dir.join(format!("test-{i}.lnk"));
            assert!(!file.exists());
            let lnk = wide(&file.to_string_lossy());
            let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            sl.SetPath(PCWSTR(wide(&target).as_ptr())).unwrap();
            sl.cast::<IPersistFile>().unwrap().Save(PCWSTR(lnk.as_ptr()), true).unwrap();
            pins.push(Pin { lnk, target: target.clone(), args: String::new(), aumid: String::new(), revision: next_pin() });
            buttons.push(Btn { pin: Some(i), wins: vec![], title: String::new(), mon: 0 });
        }
        PINS.set(pins);
        let mut samples = [const { Vec::new() }; 4];
        for round in 0..24 {
            for side in [round % 2, 1 - round % 2] {
                let mut baseline = Vec::with_capacity(20);
                service.bar.entries.clear();
                let start = Instant::now();
                if side == 0 {
                    PINS.with_borrow(|pins| {
                        for p in pins {
                            let raw = lnk_icon_known(&p.lnk, &p.target, &p.aumid, 24);
                            assert!(!raw.is_null());
                            baseline.push(Owned(raw as usize));
                        }
                    });
                    if round >= 4 { samples[0].push(start.elapsed().as_micros()); }
                    continue;
                }
                for b in &buttons { black_box(service.button(b, 24).handle()); }
                if round >= 4 { samples[1].push(start.elapsed().as_micros()); }
                while service.bar.entries.len() < buttons.len() {
                    let mut msg: MSG = zeroed();
                    if PeekMessageW(&mut msg, host, READY, READY, PM_REMOVE) != 0 {
                        for (key, result) in service.work.lock().unwrap().drain(false) {
                            let ResultData::Icon(icon) = result else { panic!() };
                            assert_ne!(icon.0, 0);
                            service.bar.insert(key, icon);
                        }
                    } else {
                        assert!(start.elapsed() < Duration::from_secs(15));
                        std::thread::sleep(Duration::from_micros(100));
                    }
                }
                if round >= 4 { samples[2].push(start.elapsed().as_micros()); }
                let hit = Instant::now();
                for b in &buttons { assert!(black_box(service.button(b, 24)).0.is_some()); }
                if round >= 4 { samples[3].push(hit.elapsed().as_micros()); }
            }
        }
        for (name, mut times) in ["sync_ui", "async_ui", "async_ready", "hit_ui"].into_iter().zip(samples) {
            times.sort_unstable();
            println!("20 pinned shortcuts at 24px {name} median_us={} p95_us={}", times[9], times[18]);
        }
        PINS.take();
        DestroyWindow(host);
        windows::Win32::System::Com::CoUninitialize();
    }
}
