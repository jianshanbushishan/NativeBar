// Injected into the copied Studio window module only. No startup, hooks or shell replacement.
use super::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    io::Write,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    System::{Memory::*, ProcessStatus::*, StationsAndDesktops::*, Threading::*},
    UI::{HiDpi::SetThreadDpiAwarenessContext, Input::Ime::ImmDisableIME},
};

// Count successful allocations without collecting stacks or allocating inside
// the allocator. Counts cover the test harness too. HeapSummary below measures
// the default Windows heap, which overlaps Rust allocations and excludes other heaps.
struct CountingSystem;

#[global_allocator]
static ALLOCATOR: CountingSystem = CountingSystem;
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static LIVE_BLOCKS: AtomicUsize = AtomicUsize::new(0);

fn counted(p: *mut u8, layout: Layout) -> *mut u8 {
    if !p.is_null() {
        LIVE_BYTES.fetch_add(layout.size(), Relaxed);
        LIVE_BLOCKS.fetch_add(1, Relaxed);
    }
    p
}

unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        counted(System.alloc(layout), layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        counted(System.alloc_zeroed(layout), layout)
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let q = System.realloc(p, layout, size);
        if !q.is_null() {
            LIVE_BYTES.fetch_add(size.wrapping_sub(layout.size()), Relaxed);
        }
        q
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        LIVE_BYTES.fetch_sub(layout.size(), Relaxed);
        LIVE_BLOCKS.fetch_sub(1, Relaxed);
        System.dealloc(p, layout);
    }
}

#[test]
fn studio_lifetime() {
    unsafe {
        let name = wide(&format!("NativeBarStudioSoak-{}-{}", std::process::id(), GetTickCount64()));
        let desk = CreateDesktopW(name.as_ptr(), null(), null(), 0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS, null());
        assert!(!desk.is_null());
        let handle = desk as usize;
        let result = std::thread::spawn(move || {
            assert_ne!(SetThreadDesktop(handle as _), 0);
            ImmDisableIME(GetCurrentThreadId());
            assert!(!SetThreadDpiAwarenessContext(-4isize as _).is_null());
            measure();
            // Thread exit detaches from this desktop even if IME or DWrite retains a helper window.
        }).join();
        assert_ne!(CloseDesktop(desk), 0);
        result.unwrap();
    }
}

unsafe fn pump() {
    let mut m: MSG = zeroed();
    while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    GdiFlush();
}

unsafe fn paint(h: HWND) {
    UpdateWindow(h);
    pump();
    STUDIO.with_borrow(|s| {
        assert_eq!(s.hwnd, h);
        assert!(s.frame.is_some() && !s.frame.as_ref().unwrap().dirty);
        assert_eq!(s.view().tokens.metrics.scale, s.dpi_scale);
        assert!(s.focus.nodes().len() > 8);
        assert!(s.scroll.offset <= s.scroll.max_offset());
        let n = s.focus.nodes().iter().find(|n| n.id == 25).unwrap();
        assert_eq!(s.focus.hit_test(n.rect.left+1, n.rect.top+1).unwrap().id, 25);
    });
}

unsafe fn dpi(h: HWND, value: i32) {
    let rect = RECT { left: 4, top: 4, right: 4+960*value/96, bottom: 4+720*value/96 };
    SendMessageW(h, WM_DPICHANGED, value as usize * 0x10001, (&raw const rect) as LPARAM);
    paint(h);
    STUDIO.with_borrow(|s| assert_eq!(s.dpi_scale, value as f32/96.));
}

unsafe fn measure() {
    let root = std::path::PathBuf::from(std::env::var_os("WR_STUDIO_ROOT").unwrap());
    assert_eq!(nativebar_common::style::data_dir().unwrap(), root.join("shared"));
    let mut file = std::fs::File::create_new(std::env::var_os("WR_STUDIO_REPORT").unwrap()).unwrap();
    let drag = std::env::var("WR_DRAG").unwrap() == "1";
    let hold: u64 = std::env::var("WR_HOLD").unwrap().parse().unwrap();
    let settle: u64 = std::env::var("WR_SETTLE").unwrap().parse().unwrap();
    let seconds: u64 = std::env::var("WR_SECONDS").unwrap().parse().unwrap();
    let cycles: usize = std::env::var("WR_CYCLES").unwrap().parse().unwrap();
    writeln!(file, "elapsed_ms,cycle,phase,private,ws,handles,user,gdi,cpu_us,open_us,sequence_us,scroll_checks,scroll_errors,rust_bytes,rust_blocks,heap_allocated,heap_committed").unwrap();
    crate::barmon::apply();
    let start = Instant::now();
    let mut i = 0usize;
    let (mut checks, mut errors) = (0, 0);
    let sample = |file: &mut std::fs::File, cycle, phase: &str, open: u128, seq: u128, checks: usize, errors: usize| {
        let process = GetCurrentProcess();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size, ..Default::default() };
        let mut handles = 0;
        assert_ne!(GetProcessHandleCount(process, &mut handles), 0);
        assert_ne!(K32GetProcessMemoryInfo(process, (&raw mut m).cast(), size), 0);
        let [mut c, mut e, mut k, mut u]: [FILETIME; 4] = zeroed();
        assert_ne!(GetProcessTimes(process,&mut c,&mut e,&mut k,&mut u),0);
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime)<<32) | u64::from(t.dwLowDateTime);
        let cpu = (ticks(k)+ticks(u))/10;
        let mut heap = HEAP_SUMMARY { cb: size_of::<HEAP_SUMMARY>() as u32, ..Default::default() };
        assert_ne!(HeapSummary(GetProcessHeap(), 0, &mut heap), 0);
        writeln!(file,"{},{cycle},{phase},{},{},{handles},{},{},{cpu},{open},{seq},{checks},{errors},{},{},{},{}",
            start.elapsed().as_millis(),m.PrivateUsage,m.WorkingSetSize,
            GetGuiResources(process,GR_USEROBJECTS),GetGuiResources(process,GR_GDIOBJECTS),
            LIVE_BYTES.load(Relaxed),LIVE_BLOCKS.load(Relaxed),heap.cbAllocated,heap.cbCommitted).unwrap();
    };
    sample(&mut file, 0, "initial",0,0,0,0);
    loop {
        i += 1;
        let t = Instant::now();
        open_studio_at(StudioAnchor::Overview);
        let h = STUDIO.with_borrow(|s| s.hwnd);
        assert!(!h.is_null() && IsWindowVisible(h) != 0);
        paint(h);
        let open = t.elapsed().as_micros();
        if i == 1 { eprintln!("pid={} window_dpi={} monitors={:?}", std::process::id(), GetDpiForWindow(h), crate::barmon::all()); }
        STUDIO.with_borrow_mut(|s| s.active_pillar = (i-1)%TAB_COUNT);
        dpi(h, 96);
        SendMessageW(h, WM_MOUSEWHEEL, ((-120i16 as u16) as usize)<<16, 0);
        paint(h);
        let offset = STUDIO.with_borrow(|s| s.scroll.offset);
        let point = |x: i32,y: i32| ((y << 16) | x) as LPARAM;
        let mut has_drag = false;
        if drag && offset > 0 {
            let track = STUDIO.with_borrow(|s| s.layout.unwrap().scrollbar);
            let hit = point(track.left+2,track.top+10);
            SendMessageW(h, WM_LBUTTONDOWN, 1, hit);
            has_drag = STUDIO.with_borrow(|s| s.dragging_scroll.is_some());
            assert!(has_drag);
        }
        for value in [120,144,192,96] {
            dpi(h, value);
            if has_drag {
                let track = STUDIO.with_borrow(|s| s.layout.unwrap().scrollbar);
                let hit = point(track.left+2,track.top+10*value/96);
                SendMessageW(h, WM_MOUSEMOVE, 1, hit);
                paint(h);
                SendMessageW(h, WM_LBUTTONUP, 0, hit);
                has_drag = false;
            }
            STUDIO.with_borrow(|s| {
                let expect = (offset as f32 * s.dpi_scale).round() as i32;
                if offset > 0 && s.scroll.max_offset() >= expect {
                    checks+=1;
                    if (s.scroll.offset-expect).abs()>1 { errors+=1; }
                }
            });
        }
        if i.is_multiple_of(5) {
            ShowWindow(h, SW_MINIMIZE);
            assert!(!can_reclaim());
            ShowWindow(h, SW_RESTORE);
            SendMessageW(h, WM_DISPLAYCHANGE, 32, 0);
            paint(h);
        }
        tray_changed();
        if i.is_multiple_of(7) { open_studio_at(StudioAnchor::Overview); paint(h); }
        sample(&mut file,i,"open",open,t.elapsed().as_micros(),checks,errors);
        SendMessageW(h, WM_CLOSE, 0, 0);
        pump();
        assert_eq!(IsWindow(h),0);
        assert!(can_reclaim());
        STUDIO.with_borrow(|s| assert!(s.hwnd.is_null() && s.frame.is_none() && s.model.is_none()));
        sample(&mut file,i,"closed",open,t.elapsed().as_micros(),checks,errors);
        if cycles > 0 {
            if i>=cycles { break; }
        } else {
            let until = Duration::from_secs(i as u64);
            while start.elapsed()<until {
                pump();
                std::thread::sleep(Duration::from_millis(20));
            }
            if start.elapsed().as_secs() >= seconds { break; }
        }
    }
    if hold>0 {
        open_studio_at(StudioAnchor::Overview);
        let h = STUDIO.with_borrow(|s| s.hwnd);
        paint(h);
        let idle = Instant::now();
        for second in 0..=hold {
            while idle.elapsed().as_secs()<second {
                pump();
                std::thread::sleep(Duration::from_millis(40));
            }
            if second > 0 { crate::residency::on_tick(); }
            sample(&mut file,i,"idle",0,0,checks,errors);
        }
        SendMessageW(h, WM_CLOSE, 0, 0);
        pump();
        assert_eq!(IsWindow(h),0);
    }
    // Exercise only the normal once-per-second residency check. No bar,
    // polling of system settings or test-only shortening of the quiet period.
    let closed = Instant::now();
    for second in 1..=settle {
        while closed.elapsed().as_secs()<second {
            pump();
            std::thread::sleep(Duration::from_millis(40));
        }
        pump();
        crate::residency::on_tick();
        if second < settle { sample(&mut file,i,"quiet",0,0,checks,errors); }
    }
    sample(&mut file,i,"settled",0,0,checks,errors);
    if std::env::var("WR_TRIM").as_deref() == Ok("1") {
        // Test-only A/B after the last normal sample. Request decommit of
        // unused heap pages in this disposable process without freeing objects.
        assert!(crate::residency::reclaim());
        sample(&mut file,i,"trimmed",0,0,checks,errors);
    }
    eprintln!("cycles={i} checks={checks} errors={errors}");
    if i>=9 { assert!(checks>0); }
    assert_eq!(errors,0,"logical scroll position must survive DPI changes");
}
