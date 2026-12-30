use super::icons::{battery_color, charge_moves};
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
fn the_battery_moves_only_while_charging_with_the_animation_on() {
    assert!(charge_moves(0, true, true, false) && charge_moves(99, true, true, false));
    assert!(!charge_moves(100, true, true, false)); // full
    assert!(!charge_moves(80, true, false, false)); // held by a charge limit
    assert!(!charge_moves(80, false, false, false)); // on battery
    assert!(!charge_moves(-1, true, true, false)); // no battery
    assert!((-1..=100).all(|pct| !charge_moves(pct, true, true, true))); // the animation is off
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
        // Cycle opacity without calling layer(): simulates dropped WinRustStyleChanged / stale cache refresh.
        for pct in [100u8, 85, 70, 55, 40, 0, 100, 0, 100] {
            let alpha = bar_alpha_of(pct);
            let per_pixel = alpha < 255;
            std::slice::from_raw_parts_mut(bits, 64 * 24).fill(0x0012_3456);
            let bg = if per_pixel { take_background(bits, 64, 24) } else { Vec::new() };
            *bits = 0x00EE_F2FF; // simulated drawn icon/text pixel
            assert!(present(w, wdc, dc, bits, &bg, cr, alpha, per_pixel), "pct={pct} present failed");
            assert!(layer_matches(w, per_pixel), "pct={pct} layered mode mismatch");
            if per_pixel {
                BG_SNAP.set(bg);
            } else {
                assert_eq!(BG_SNAP.with_borrow(Vec::capacity), 0, "opaque bars release the snapshot");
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
        assert_eq!(inner.len(), 1800);
        BG_SNAP.set(inner);
        assert!(bg.len() == 800 && bg.iter().all(|&p| p == 0x0011_2233), "the outer frame keeps its own background");
        let gone = 1usize as windows_sys::Win32::Foundation::HWND; // no such window: nothing on the screen is repainted
        let cr = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 40, bottom: 20 };
        assert!(!present(gone, scr, dc, bits, &vec![0; 1800], cr, 102, true), "a background of another size is refused");
        frame_buffer(&upper, scr, 50, 20, true); // a resize inside the frame frees `bits`
        assert!(!present(gone, scr, dc, bits, &bg, cr, 102, true), "pixels that are gone are not touched");
        upper.get().release();
        lower.get().release();
        ReleaseDC(null_mut(), scr);
    }
}
