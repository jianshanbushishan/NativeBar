use super::icons::{battery_color, battery_fill};
use super::surface::{FrameBuf, frame_buffer, present, replace_dc_bitmap, take_background};
use crate::BG_SNAP;
use std::cell::Cell;
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetCurrentObject, GetDC, OBJ_BITMAP, ReleaseDC, SelectObject};

#[test]
fn battery_colour_prefers_charging_and_low_over_the_power_saver() {
    let (normal, good, warn, bad) = (0x0011_2233, crate::GOOD, crate::WARN, crate::BAD);
    // plugged in: green, though the saver is on and the level is low
    assert_eq!(battery_color(80, true, true, normal), good);
    assert_eq!(battery_color(15, true, false, normal), good);
    // 15 % or less on battery: red, even with the saver on
    assert_eq!(battery_color(15, false, true, normal), bad);
    assert_eq!(battery_color(15, false, false, normal), bad);
    // the saver turns the battery yellow above the warning level
    assert_eq!(battery_color(16, false, true, normal), warn);
    assert_eq!(battery_color(80, false, true, normal), warn);
    // nothing on: the bar's text colour
    assert_eq!(battery_color(80, false, false, normal), normal);
}

#[test]
fn battery_fill_is_static_and_clamped_to_the_available_pixels() {
    assert_eq!(battery_fill(15, -1), 0);
    assert_eq!(battery_fill(15, 50), 8);
    assert_eq!(battery_fill(15, 101), 15);
}

#[test]
fn replacing_cached_bg_bitmap_swaps_safely_and_keeps_old_on_null() {
    unsafe {
        let scr = GetDC(null_mut());
        let dc = CreateCompatibleDC(scr);
        let first = CreateCompatibleBitmap(scr, 16, 16);
        let second = CreateCompatibleBitmap(scr, 32, 16);
        ReleaseDC(null_mut(), scr);
        assert!(!dc.is_null() && !first.is_null() && !second.is_null());

        let stock = SelectObject(dc, first);
        assert_eq!(replace_dc_bitmap(dc, first, null_mut()), first);
        assert_eq!(GetCurrentObject(dc, OBJ_BITMAP as u32), first);

        let active = replace_dc_bitmap(dc, first, second);
        assert_eq!(active, second);
        assert_eq!(GetCurrentObject(dc, OBJ_BITMAP as u32), second);

        SelectObject(dc, stock);
        DeleteObject(second);
        DeleteDC(dc);
    }
}

#[test]
fn frame_buffer_reuses_same_size_and_reallocates_on_change() {
    unsafe {
        let scr = GetDC(null_mut());
        let slot = Cell::new(FrameBuf::EMPTY);

        let (dc1, bits1) = frame_buffer(&slot, scr, 64, 24, false);
        assert!(!dc1.is_null() && bits1.is_null());
        let bmp1 = slot.get().bmp;

        let (dc2, bits2) = frame_buffer(&slot, scr, 64, 24, false);
        assert_eq!(dc2, dc1);
        assert!(bits2.is_null());
        assert_eq!(slot.get().bmp, bmp1);

        let (dc3, bits3) = frame_buffer(&slot, scr, 64, 24, true);
        assert_eq!(dc3, dc1);
        assert!(!bits3.is_null());
        let bmp3 = slot.get().bmp;
        assert_ne!(bmp3, bmp1);

        let (dc4, bits4) = frame_buffer(&slot, scr, 96, 24, true);
        assert_eq!(dc4, dc1);
        assert!(!bits4.is_null());
        assert_ne!(slot.get().bmp, bmp3);

        let other = Cell::new(FrameBuf::EMPTY);
        let (dc5, _) = frame_buffer(&other, scr, 120, 32, false);
        assert!(!dc5.is_null() && dc5 != dc4);
        assert_eq!(frame_buffer(&slot, scr, 96, 24, true), (dc4, bits4));
        assert_eq!(frame_buffer(&other, scr, 120, 32, false).0, dc5);
        other.get().release();
        let final_buf = slot.get();
        DeleteDC(final_buf.dc);
        DeleteObject(final_buf.bmp);
        ReleaseDC(null_mut(), scr);
    }
}

#[test]
fn settled_row_requires_exact_positions_and_current_button_identities() {
    use super::bar::row_settled;
    use crate::{Btn, DragButton, Pin};
    let pins = [Pin {
        lnk: vec![65, 0], target: String::new(), args: String::new(), aumid: String::new(),
        revision: 1,
    }];
    let button = |pin, wins| Btn { pin, wins, mon: 0, title: String::new() };
    let btns = [button(None, vec![]), button(Some(0), vec![]), button(None, vec![null_mut()])];
    let mut slides = [(DragButton::Pin(vec![65, 0]), 40.0), (DragButton::Window(0), 80.0)];
    let settled = |row: &[(DragButton, f32)]| row_settled(&btns, &pins, row, |i| i * 40);
    assert!(settled(&slides));
    assert!(!settled(&slides[..1]));
    assert!(!row_settled(&btns[..2], &pins, &slides, |i| i * 40));
    slides[1].1 = 79.9;
    assert!(!settled(&slides));
    slides[1].1 = 80.0;
    slides[0].0 = DragButton::Pin(vec![66, 0]);
    assert!(!settled(&slides));
    slides[0].0 = DragButton::Pin(vec![65, 0]);
    slides[1].0 = DragButton::Window(1);
    assert!(!settled(&slides));
}

#[test]
fn bar_alpha_and_ulw_error_predicate() {
    use super::surface::{bar_alpha_of, should_reset_layered_on_ulw_err};
    assert_eq!(bar_alpha_of(100), 255);
    assert_eq!(bar_alpha_of(85), 216);
    assert_eq!(bar_alpha_of(70), 178);
    assert_eq!(bar_alpha_of(55), 140);
    assert_eq!(bar_alpha_of(40), 102);
    assert_eq!(bar_alpha_of(0), 1); // stays clickable at 0 %
    assert_eq!(bar_alpha_of(150), 255);
    assert!(should_reset_layered_on_ulw_err(87)); // ERROR_INVALID_PARAMETER
    assert!(!should_reset_layered_on_ulw_err(0));
    assert!(!should_reset_layered_on_ulw_err(5));
}

#[test]
fn present_recovers_from_silent_opacity_switches_without_calling_layer() {
    use super::surface::{back_buffer, bar_alpha_of, composite_pixel, layer, layer_matches, present};
    use crate::{RECT, wide};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SW_SHOWNOACTIVATE, ShowWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_POPUP,
    };
    unsafe {
        let w = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            wide("STATIC").as_ptr(), null_mut(), WS_POPUP, -30000, -30000, 64, 24,
            null_mut(), null_mut(), null_mut(), null_mut(),
        );
        assert!(!w.is_null());
        ShowWindow(w, SW_SHOWNOACTIVATE);
        // Start in constant-alpha mode (100 %), exactly like startup -> place -> layer(false).
        layer(w, false);
        assert!(layer_matches(w, false));
        let wdc = GetDC(w);
        let dc = CreateCompatibleDC(wdc);
        let (bmp, bits) = back_buffer(wdc, 64, 24, true);
        assert!(!wdc.is_null() && !dc.is_null() && !bmp.is_null() && !bits.is_null());
        let old = SelectObject(dc, bmp);
        let cr = RECT { left: 0, top: 0, right: 64, bottom: 24 };
        // Cycle opacity without calling layer(): simulates dropped NativeBarStyleChanged / stale cache refresh.
        for pct in [100u8, 85, 70, 55, 40, 0, 100, 0, 100] {
            let alpha = bar_alpha_of(pct);
            let per_pixel = alpha < 255;
            std::slice::from_raw_parts_mut(bits, 64 * 24).fill(0x0012_3456);
            let bg = if per_pixel { take_background(bits, 64, 24) } else { Default::default() };
            *bits = 0x00EE_F2FF; // simulated drawn icon/text pixel
            assert!(present(w, wdc, dc, bits, &bg, cr, alpha, per_pixel), "pct={pct} present failed");
            assert!(layer_matches(w, per_pixel), "pct={pct} layered mode mismatch");
            if per_pixel {
                BG_SNAP.set(bg);
            } else {
                assert_eq!(BG_SNAP.with_borrow(|b| b.colors.capacity()), 0, "opaque bars release the snapshot");
            }
            if pct == 0 {
                assert_eq!(composite_pixel(0x0012_3456, 0x0012_3456, alpha) >> 24, 1);
                assert_eq!(composite_pixel(0x0012_3456, 0x00EE_F2FF, alpha) >> 24, 255);
            }
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(w, wdc);
        DestroyWindow(w);
    }
}

/// Two bars of different sizes: the smaller one asks a window for its icon, and the larger one paints before the answer.
#[test]
fn a_bar_painted_inside_another_bars_frame_leaves_its_background_alone() {
    unsafe {
        let scr = GetDC(null_mut());
        let (upper, lower) = (Cell::new(FrameBuf::EMPTY), Cell::new(FrameBuf::EMPTY));
        let (dc, bits) = frame_buffer(&upper, scr, 40, 20, true);
        let (_, other) = frame_buffer(&lower, scr, 60, 30, true);
        std::slice::from_raw_parts_mut(bits, 800).fill(0x0011_2233);
        std::slice::from_raw_parts_mut(other, 1800).fill(0x0044_5566);
        let bg = take_background(bits, 40, 20);
        let inner = take_background(other, 60, 30);
        assert_eq!(inner.colors.len(), 30);
        BG_SNAP.set(inner);
        assert!(bg.colors.len() == 20 && bg.colors.iter().all(|&p| p == 0x0011_2233), "the outer frame keeps its own background");
        let gone = 1usize as windows_sys::Win32::Foundation::HWND; // no such window: nothing on the screen is repainted
        let cr = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 40, bottom: 20 };
        assert!(!present(gone, scr, dc, bits, &BG_SNAP.take(), cr, 102, true), "a background of another size is refused");
        frame_buffer(&upper, scr, 50, 20, true); // a resize inside the frame frees `bits`
        assert!(!present(gone, scr, dc, bits, &bg, cr, 102, true), "pixels that are gone are not touched");
        upper.get().release();
        lower.get().release();
        ReleaseDC(null_mut(), scr);
    }
}

#[test]
fn only_idle_large_dibs_are_released_and_recreated_after_nested_paints() {
    use super::{FRAME, FRAME_DUE, PaintGuard, release_idle_frames};
    unsafe {
        let scr = GetDC(null_mut());
        let outer = PaintGuard::enter(null_mut());
        let (_, bits) = FRAME.with(|s| frame_buffer(s, scr, 3840, 96, true));
        assert!(!bits.is_null());
        drop(PaintGuard::enter(null_mut()));
        release_idle_frames(u64::MAX);
        assert!(!FRAME.get().bmp.is_null());
        drop(outer);
        let due = FRAME_DUE.get().unwrap();
        release_idle_frames(due - 1);
        assert!(!FRAME.get().bmp.is_null());
        release_idle_frames(due);
        assert!(FRAME.get().bmp.is_null() && FRAME.get().dc.is_null());
        assert_eq!(FRAME_DUE.get(), None);
        let (dc, bits) = FRAME.with(|s| frame_buffer(s, scr, 3840, 96, true));
        assert!(!dc.is_null() && !bits.is_null());
        FRAME.replace(FrameBuf::EMPTY).release();
        for (w, h) in [(1920, 48), (48, 1920), (2048, 32)] {
            let slot = Cell::new(FrameBuf::EMPTY);
            frame_buffer(&slot, scr, w, h, true);
            assert!(super::surface::release_large_dib(&slot));
            assert!(slot.get().bmp.is_null());
            assert!(!super::surface::release_large_dib(&slot));
        }
        for (w, h, dib) in [(2047, 32, true), (3840, 96, false)] {
            let slot = Cell::new(FrameBuf::EMPTY);
            frame_buffer(&slot, scr, w, h, dib);
            assert!(!super::surface::release_large_dib(&slot));
            slot.get().release();
        }
        ReleaseDC(null_mut(), scr);
    }
}

#[test]
fn quiet_panels_and_retained_buffers_release_text_without_another_paint() {
    use super::{FRAME, FRAME_DUE, PaintGuard, panel_closed, release_idle_frames};
    use nativebar_common::dwrite::{canvas_layout, release_idle_resources};
    let layout = || canvas_layout("12:00", "Segoe UI", 16, 400, 0, 100, 32).is_some();
    assert!(layout() && release_idle_resources());
    unsafe {
        let scr = GetDC(null_mut());
        for (w, h, dib) in [(1280, 48, true), (3840, 96, false)] {
            let guard = PaintGuard::enter(null_mut());
            FRAME.with(|s| frame_buffer(s, scr, w, h, dib));
            let bitmap = FRAME.get().bmp;
            assert!(!bitmap.is_null() && layout());
            panel_closed();
            assert_eq!(FRAME_DUE.get(), Some(0));
            drop(guard);
            let due = FRAME_DUE.get().unwrap();
            release_idle_frames(due - 1);
            assert!(release_idle_resources());
            assert!(layout());
            release_idle_frames(due);
            assert!(!release_idle_resources());
            assert_eq!(FRAME.get().bmp, bitmap);
            FRAME.replace(FrameBuf::EMPTY).release();
        }
        ReleaseDC(null_mut(), scr);
    }
    assert!(layout());
    panel_closed();
    release_idle_frames(u64::MAX);
    assert!(!release_idle_resources());
    assert_eq!(FRAME_DUE.get(), None);
}

#[test]
fn scheduled_heap_sweep_collects_only_quiet_frames_and_defers_nested_paint() {
    use super::{FRAME_DUE, FRAME_QUIET_MS, PaintGuard, before_heap_sweep};
    let guard = PaintGuard::enter(null_mut());
    assert!(!before_heap_sweep(u64::MAX));
    assert_eq!(FRAME_DUE.get(), Some(0));
    drop(guard);
    let deadline = 10_000 + FRAME_QUIET_MS;
    FRAME_DUE.set(Some(deadline));
    assert!(before_heap_sweep(13_999));
    assert_eq!(FRAME_DUE.get(), Some(deadline));
    assert!(before_heap_sweep(14_000));
    assert_eq!(FRAME_DUE.get(), None);
}

#[test]
fn dispatch_releases_an_isolated_minute_but_keeps_active_frames() {
    use super::{FRAME, FRAME_DUE, PaintGuard, after_paint_dispatch};
    let guard = PaintGuard { outer: true, minute_only: true };
    FRAME_DUE.set(Some(0));
    unsafe {
        let (_, bits) = FRAME.with(|s| frame_buffer(s, null_mut(), 3840, 96, true));
        assert!(!bits.is_null());
        after_paint_dispatch();
        assert!(!FRAME.get().bmp.is_null());
        drop(guard);
        after_paint_dispatch();
        assert!(FRAME.get().bmp.is_null() && FRAME_DUE.get().is_none());
        drop(PaintGuard { outer: true, minute_only: false });
        let due = FRAME_DUE.get();
        after_paint_dispatch();
        assert!(due.is_some() && FRAME_DUE.get() == due);
        FRAME_DUE.set(None);
    }
}
