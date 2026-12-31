//! Main horizontal bar paint routine.

use super::*;
use super::icons::battery_level;
use super::surface::{bg_layer, frame_buffer};
use super::vertical::paint_vert;

pub(crate) unsafe fn paint(hwnd: HWND) {
    let _paint = crate::paint::PaintGuard::enter(hwnd);
    let mut ps: PAINTSTRUCT = zeroed();
    let app_damage = super::apps_damage::check_update(hwnd);
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hwnd, &mut cr);
    let h = cr.bottom;
    if cr.right <= 0 || h <= 0 { EndPaint(hwnd, &ps); return; }
    let alpha = bar_alpha();
    let per_pixel = alpha < 255;
    let dib = per_pixel;
    let previous = FRAME.get().bmp;
    let (dc, bits) = FRAME.with(|slot| frame_buffer(slot, wdc, cr.right, h, dib));
    if dc.is_null() { EndPaint(hwnd, &ps); return; }
    // Keep the other pixels and the animation timers from the last full frame.
    if previous == FRAME.get().bmp && repaint_tray(hwnd, wdc, dc, bits, cr, ps.rcPaint, alpha, false) { EndPaint(hwnd, &ps); return; }
    if app_damage && previous == FRAME.get().bmp && super::apps_damage::repaint(hwnd, wdc, dc, bits, cr, ps.rcPaint, alpha, false) { EndPaint(hwnd, &ps); return; }
    reset_tray(hwnd);
    super::apps_damage::begin(hwnd, cr, alpha);
    BUSY.set(false); super::strip::note_frame(cr, alpha);
    // the background (gradient, facets, hairlines) is the same every frame: drawn once per size / style, then copied
    BitBlt(dc, 0, 0, cr.right, h, bg_layer(wdc, cr), 0, 0, SRCCOPY);
    let bg = if per_pixel { take_background(bits, cr.right, h) } else { Default::default() };
    let _pm = nativebar_common::dwrite::premultiplied_scope(alpha < 255);
    SetBkMode(dc, TRANSPARENT as i32);
    let [f_txt, f_small, f_glyph, f_bold] = bar_fonts();
    let of = SelectObject(dc, f_txt);

    let vertical = vert();
    let l = layout(if vertical { h } else { cr.right });
    'horiz: {

    if vertical {
        paint_vert(dc, cr, [f_txt, f_small, f_glyph, f_bold], &l);
        break 'horiz;
    }
    nativebar_common::dwrite::begin_text_frame(dc, cr.right, h); // the vertical bar sees to its own
    let inset = bar_btn_inset();
    let (top, bot) = (inset, h - inset);
    let mid = (top + bot) / 2;
    let cell = |x: i32, w: i32| RECT { left: x, top, right: x + w, bottom: bot };
    // a button being dragged follows the pointer (drawn last, on top); the others glide to their slots
    let dragging = BUTTON_DRAG.with_borrow(|d| d.as_ref().filter(|d| d.moved).map(|d| (d.button.clone(), d.cur_x - d.grab)));
    let hot = if dragging.is_some() { -1 } else { HOT.get() };

    paint_lead(dc, &l, hot, f_glyph, cell);
    if let Some((a, b)) = l.notes {
        paint_bar_notes(dc, cell(a, b - a), hot == NOTES_I);
    }

    // Start, pinned apps, open windows (center)
    SelectObject(dc, f_txt);
    BTNS.with_borrow(|btns| {
        let n = btns.len().min(PRIMARY_N.get());
        // Hover and clock repaints normally find every app already at its target.
        let settled = dragging.is_none() && SLIDE.with_borrow(|slides| PINS.with_borrow(|pins| {
            row_settled(&btns[..n], pins, slides, |i| l.btn_pos(i))
        }));
        let keys: Vec<Option<DragButton>> = if settled { Vec::new() } else {
            glide_frame(); (0..n).map(|i| if i == 0 { None } else { key_for_button(&btns[i]) }).collect()
        };
        let last = dragging.as_ref().and_then(|(d, _)| keys.iter().position(|k| k.as_ref() == Some(d)));
        for i in (0..n).filter(|&i| Some(i) != last).chain(last) {
            let b = &btns[i];
            let lifted = dragging.as_ref().is_some_and(|(d, _)| keys[i].as_ref() == Some(d));
            if lifted { nativebar_common::dwrite::flush_text_frame(); }
            let x = if lifted {
                let x = dragging.as_ref().map_or(0, |d| d.1).clamp(l.x0, (l.apps.0 - l.bw).max(l.x0));
                SLIDE.with_borrow_mut(|v| if let Some(e) = v.iter_mut().find(|(k, _)| Some(k) == keys[i].as_ref()) { e.1 = x as f32 }); // dropping glides from here
                x
            } else if settled || i == 0 { l.btn_pos(i as i32) } else { slide_x(&keys[i], l.btn_pos(i as i32)) };
            let bw = l.btn_width(i as i32);
            let r = RECT { left: x, top, right: x + bw, bottom: bot };
            let labeled = show_labels() && i > 0 && !b.wins.is_empty() && bw > l.bw + sc(16);
            paint::apps_damage::remember(hwnd, i, b.wins.len() > 1, r, labeled, cr, l.apps.0 - sc(6));
            button(dc, i, b, r, labeled, hot, lifted);
        }
        if !settled {
            SLIDE.with_borrow_mut(|v| {
                v.retain(|(k, _)| keys.iter().any(|x| x.as_ref() == Some(k)));
                // Restore slot order after a drag so the next settled frame can zip the rows.
                if dragging.is_none() { v.sort_unstable_by(|a, b| a.1.total_cmp(&b.1)); }
            });
        }
    });

    // a hairline between the app buttons and the tray side
    fill(dc, RECT { left: l.apps.0 - sc(5), top: mid - sc(9), right: l.apps.0 - sc(5) + 1, bottom: mid + sc(9) }, pal().line, 0);

    // tray apps
    let has_chevron = tray::chevron_shown();
    if has_chevron {
        glow(dc, TAPP, hot == TAPP, cell(l.apps.0, sc(24)), pal().bg, pal().hover, sc(8));
        SelectObject(dc, f_glyph);
        let open_tf = IsWindowVisible(TRAYFLY.get()) != 0;
        let turn = hv(TF_KEY, open_tf); // the chevron turns over as the flyout opens, and back
        let cc = cell(l.apps.0, sc(24));
        chevron(dc, (cc.left + cc.right) / 2, mid, status_sc(5), if at_top() { 180.0 } else { 0.0 } + 180.0 * turn, mix(icon_ink(), pal().accent, turn));
    }
    SelectObject(dc, f_txt);
    let bar = bar_idx();
    TAPPS.with_borrow(|t| {
        for (k, &ix) in bar.iter().enumerate() {
            let (id, ti) = (k + 1, &t[ix]);
            let x = l.apps.0 + tray::tray_slot(k, has_chevron) as i32 * sc(24);
            glow(dc, TAPP + id as i32, hot == TAPP + id as i32, cell(x, sc(24)), pal().bg, pal().hover, sc(8));
            let r = tray::main_icon_bounds(cr, x);
            remember_tray(hwnd, ix, r, hot == TAPP + id as i32, cr, alpha);
            let icon = ti.visible_icon();
            if !icon.is_null() {
                let size = r.right - r.left;
                icon_contrast::draw_tray(dc, r.left, r.top, icon, size);
                tray_attention(dc, ix, r.left, r.top, size);
            }
        }
    });

    tray::note_notify_span(l.apps.0, l.clock.1, cr.right, false);
    // system group: language on its own, then one pill for wifi + volume + battery (like Windows 11: they open one panel)
    let tb = RECT { left: l.sys.0, top, right: l.sys.1, bottom: bot };
    if lang_slot() > 0 {
        glow(dc, LANG, hot == LANG, cell(tb.left, sc(lang_slot())), pal().bg, pal().hover, sc(8));
    }
    let x = tb.left + sc(lang_slot());
    let has_grp = net_slot() > 0 || vol_slot() > 0 || BAT.get().0 >= 0;
    let grp = RECT { left: tb.left + sc(lang_slot() + 2), top, right: tb.right, bottom: bot };
    let (tg, pg) = (hv(SYS_GRP, matches!(hot, WIFI_I | VOL_I | BAT_I) || matches!(fly::open_kind(), Some(fly::Kind::Quick | fly::Kind::Wifi))), press_t(WIFI_I).max(press_t(VOL_I)).max(press_t(BAT_I)));
    if has_grp && (tg > 0.01 || pg > 0.0) { fill(dc, grp, mix(mix(pal().bg, tray::hover::color(), tg), pal().accent, 0.5 * pg), sc(8)); }
    SelectObject(dc, f_bold);
    if lang_slot() > 0 { paint_language(dc, cell(tb.left, sc(lang_slot())), pal().text); }
    let f_stat = symbol_font(status_sc(16), f_glyph);
    if net_slot() > 0 { net_icon(dc, x + sc(SYS_WIFI) / 2, mid, status_sc(17), f_stat); }
    SelectObject(dc, f_stat);
    let xv = x + sc(net_slot());
    if vol_slot() > 0 {
        let (vg, muted) = volume_icon(VOL.get());
        text(dc, vg, cell(xv, sc(SYS_VOL)), if muted { BAD } else { icon_ink() }, DT_CENTER);
    }
    let (pct, ac) = BAT.get();
    if pct >= 0 {
        let x = xv + sc(vol_slot());
        let col = battery_color(pct, ac, SAVER.load(Relaxed), icon_ink());
        let (bw, bh) = (status_sc(SYS_BAT_W).min(sc(SYS_BAT_W)), status_sc(11).min(sc(11)));
        let by = mid - bh / 2;
        fill(dc, RECT { left: x, top: by, right: x + bw, bottom: by + bh }, col, sc(4)); // outline
        fill(dc, RECT { left: x + sc(1), top: by + sc(1), right: x + bw - sc(1), bottom: by + bh - sc(1) }, mix(pal().bg, pal().hover, tg), sc(3));
        battery_level(dc, RECT { left: x, top: by, right: x + bw, bottom: by + bh }, pct, ac, col);
        fill(dc, RECT { left: x + bw + sc(1), top: by + sc(3), right: x + bw + sc(3), bottom: by + bh - sc(3) }, col, sc(1)); // terminal nub
        SelectObject(dc, f_txt);
        text(dc, &format!("{pct}%"), cell(x + bw + sc(8), sc(SYS_BAT_PCT)), pal().text, DT_LEFT);
    }

    if let Some((a, b)) = l.pomo {
        paint_bar_pomo(dc, cell(a, b - a), hot == POMO_I, false, f_bold, f_small);
    }
    // time (semibold) over the date (dimmed); the cell is as wide as the wider line, so both get the same air
    if l.clock.1 > l.clock.0 {
        let cb = cell(l.clock.0, l.clock.1 - l.clock.0);
        super::apps_damage::clock(hwnd, dc, cb, hot, false, f_bold, f_small);
    }
    nativebar_common::dwrite::finish_text_frame();
    }

    let presented = if per_pixel {
        let result = present(hwnd, wdc, dc, bits, &bg, cr, alpha, per_pixel); BG_SNAP.set(bg);
        result
    } else {
        present(hwnd, wdc, dc, bits, &Default::default(), cr, alpha, per_pixel)
    };
    if presented { events::primary_frame_presented(l.pomo); }
    paint::apps_damage::finish(hwnd, presented && !BUSY.get() && !BUTTON_DRAG.with_borrow(|d| d.is_some()));
    SelectObject(dc, of);
    if BUSY.get() {
        nativebar_common::frames::next(hwnd, 4); // next animation frame
    } else {
        KillTimer(hwnd, 4);
    }
    EndPaint(hwnd, &ps);
}

/// Compare borrowed identities in slot order, skipping Start. Even a fractional offset
/// needs slide_x to finish the glide before we can skip updating the slide list.
pub(super) fn row_settled(btns: &[Btn], pins: &[Pin], slides: &[(DragButton, f32)], target: impl Fn(i32) -> i32) -> bool {
    slides.len() == btns.len().saturating_sub(1) && btns.iter().skip(1).zip(slides).enumerate().all(|(i, (b, (key, x)))| {
        *x == target(i as i32 + 1) as f32 && match (b.pin, key) {
            (Some(p), DragButton::Pin(path)) => pins.get(p).is_some_and(|pin| pin.lnk == *path),
            (None, DragButton::Window(w)) => b.wins.first().is_some_and(|&hwnd| hwnd as isize == *w),
            _ => false,
        }
    })
}

pub(crate) unsafe fn button(dc: HDC, i: usize, b: &Btn, r: RECT, labeled: bool, hot: i32, lifted: bool) {
    let fg = buttons::model::foreground();
    let (x, top, bw, bot) = (r.left, r.top, r.right - r.left, r.bottom);
    let mid = (top + bot) / 2;
    let active_bg = mix(pal().active, pal().accent, 0.12); // the focused app's button: a hint of the accent, not plain grey
    let rad = bar_btn_rad();
    let mark_gap = bar_mark_gap();
    let act = b.wins.contains(&fg);
    let att = !act && flash_phase() && flashing_in(&b.wins); // flashing: blinks until it is activated (#129)
    let (th, ta, tp) = (if lifted { 1.0 } else { hv(i as i32, hot == i as i32) }, hv(2000 + i as i32, act), press_t(i as i32));
    if th > 0.01 || ta > 0.01 || tp > 0.0 {
        let base = if labeled { mix(pal().bg, pal().text, 0.05) } else { pal().bg };
        fill(dc, r, mix(mix(mix(base, pal().hover, th), active_bg, ta), pal().accent, 0.5 * tp), rad);
    } else if labeled {
        fill(dc, r, mix(pal().bg, pal().text, 0.05), rad);
    }
    if att {
        fill(dc, r, mix(pal().bg, pal().accent, 0.4), rad);
    }
    if i == 0 {
        // Windows logo in four tiles, lit from the top left; grows a little on hover, squeezes on click
        start_logo(dc, r, th, tp);
        return;
    }
    if labeled {
        let full = icon_px().min(labeled_icon_cap()).min((bot - top - sc(8)).max(sc(12)));
        let isz = (full as f32 * (1.0 - 0.10 * tp)) as i32;
        let (pl, gl) = bar_label_pad();
        let ix = x + pl;
        let icon = icon_service::button(b, full);
        task_icon(dc, icon.handle(), ix, mid - isz / 2 - sc(1) - (sc(1) as f32 * th) as i32, isz, att, &b.wins);
        let min = buttons::model::minimized(b);
        let tc = if act || att { pal().text } else if min { mix(pal().dim, pal().text, 0.3) } else { mix(pal().text, pal().dim, 0.15) };
        text(dc, &b.title, RECT { left: ix + isz + gl, top, right: x + bw - pl, bottom: bot - sc(2) }, tc, DT_LEFT);
        let pw = sc(8) + (sc(16) as f32 * ta) as i32;
        let py = bot - mark_gap;
        let col = if act || att { pal().accent } else if min { mix(pal().dim, pal().bg, 0.45) } else { pal().dim };
        app_mark(dc, RECT { left: x + (bw - pw) / 2, top: py, right: x + (bw + pw) / 2, bottom: py + sc(3) }, bw, &b.wins, col, act || att, false);
    } else {
        // squeezes a little on click, lifts a pixel on hover; the size itself never changes
        let want = bar_compact_icon();
        let full = want.min(bw - sc(6)).min(bot - top - sc(4));
        let isz = (full as f32 * (1.0 - 0.10 * tp)) as i32;
        let icon = icon_service::button(b, full);
        task_icon(dc, icon.handle(), x + (bw - isz) / 2, mid - isz / 2 - sc(2) - (sc(1) as f32 * th) as i32, isz, att, &b.wins);
        if !b.wins.is_empty() {
            let min = buttons::model::minimized(b);
            let pw = sc(6) + (sc(12) as f32 * ta) as i32; // the running-app pill stretches when its window is active
            let py = bot - mark_gap;
            let col = if act || att { pal().accent } else if min { mix(pal().dim, pal().bg, 0.45) } else { pal().dim };
            app_pill(dc, RECT { left: x + (bw - pw) / 2, top: py, right: x + (bw + pw) / 2, bottom: py + sc(3) }, bw, &b.wins, col, act || att);
        }
    }
}

/// Headless horizontal bar renderer for README visual showcase (`render_readme_assets`).
/// Reuses the exact live bar painters with zero Win32 window creation or desktop modification.
#[cfg(test)]
pub(crate) unsafe fn render_bar_bgra(w: i32, h: i32, alpha: u8) -> Vec<u8> {
    let wdc = GetDC(null_mut());
    let slot = Cell::new(FrameBuf::EMPTY);
    let (dc, bits) = frame_buffer(&slot, wdc, w, h, true);
    assert!(!dc.is_null() && !bits.is_null());
    let cr = RECT { left: 0, top: 0, right: w, bottom: h };
    // Clear BG cache so style/floating switches always repaint fresh pixels.
    let (old_dc, old_bmp, _) = BG.replace((null_mut(), null_mut(), 0));
    if !old_dc.is_null() { DeleteDC(old_dc); }
    if !old_bmp.is_null() { DeleteObject(old_bmp); }
    BitBlt(dc, 0, 0, w, h, bg_layer(wdc, cr), 0, 0, SRCCOPY);
    let bg = if alpha < 255 { take_background(bits, w, h) } else { Default::default() };
    let _pm = nativebar_common::dwrite::premultiplied_scope(alpha < 255);
    SetBkMode(dc, TRANSPARENT as i32);
    let [f_txt, f_small, f_glyph, f_bold] = bar_fonts();
    let of = SelectObject(dc, f_txt);
    let l = layout(w);
    nativebar_common::dwrite::begin_text_frame(dc, w, h);
    let inset = bar_btn_inset();
    let (top, bot) = (inset, h - inset);
    let mid = (top + bot) / 2;
    let cell = |x: i32, cw: i32| RECT { left: x, top, right: x + cw, bottom: bot };
    let hot = -1;
    paint_lead(dc, &l, hot, f_glyph, cell);
    if let Some((a, b)) = l.notes {
        paint_bar_notes(dc, cell(a, b - a), false);
    }
    SelectObject(dc, f_txt);
    BTNS.with_borrow(|btns| {
        let n = btns.len().min(PRIMARY_N.get());
        for i in 0..n {
            let b = &btns[i];
            let x = l.btn_pos(i as i32);
            let bw = l.btn_width(i as i32);
            let r = RECT { left: x, top, right: x + bw, bottom: bot };
            let labeled = show_labels() && i > 0 && !b.wins.is_empty() && bw > l.bw + sc(16);
            button(dc, i, b, r, labeled, hot, false);
        }
    });
    fill(dc, RECT { left: l.apps.0 - sc(5), top: mid - sc(9), right: l.apps.0 - sc(5) + 1, bottom: mid + sc(9) }, pal().line, 0);
    // Tray chevron
    SelectObject(dc, f_glyph);
    let cc = cell(l.apps.0, sc(24));
    chevron(dc, (cc.left + cc.right) / 2, mid, status_sc(5), 0.0, icon_ink());
    // System group (language, wifi, volume, battery)
    let tb = RECT { left: l.sys.0, top, right: l.sys.1, bottom: bot };
    SelectObject(dc, f_bold);
    if lang_slot() > 0 { paint_language(dc, cell(tb.left, sc(lang_slot())), pal().text); }
    let x = tb.left + sc(lang_slot());
    let f_stat = symbol_font(status_sc(16), f_glyph);
    if net_slot() > 0 { net_icon(dc, x + sc(SYS_WIFI) / 2, mid, status_sc(17), f_stat); }
    SelectObject(dc, f_stat);
    let xv = x + sc(net_slot());
    if vol_slot() > 0 {
        let (vg, muted) = volume_icon(VOL.get());
        text(dc, vg, cell(xv, sc(SYS_VOL)), if muted { BAD } else { icon_ink() }, DT_CENTER);
    }
    let (pct, ac) = BAT.get();
    if pct >= 0 {
        let bx = xv + sc(vol_slot());
        let col = battery_color(pct, ac, false, icon_ink());
        let (bw, bh) = (status_sc(SYS_BAT_W).min(sc(SYS_BAT_W)), status_sc(11).min(sc(11)));
        let by = mid - bh / 2;
        fill(dc, RECT { left: bx, top: by, right: bx + bw, bottom: by + bh }, col, sc(4));
        fill(dc, RECT { left: bx + sc(1), top: by + sc(1), right: bx + bw - sc(1), bottom: by + bh - sc(1) }, pal().bg, sc(3));
        battery_level(dc, RECT { left: bx, top: by, right: bx + bw, bottom: by + bh }, pct, ac, col);
        fill(dc, RECT { left: bx + bw + sc(1), top: by + sc(3), right: bx + bw + sc(3), bottom: by + bh - sc(3) }, col, sc(1));
        SelectObject(dc, f_txt);
        text(dc, &format!("{pct}%"), cell(bx + bw + sc(8), sc(SYS_BAT_PCT)), pal().text, DT_LEFT);
    }
    if let Some((a, b)) = l.pomo {
        paint_bar_pomo(dc, cell(a, b - a), false, false, f_bold, f_small);
    }
    if l.clock.1 > l.clock.0 {
        let cb = cell(l.clock.0, l.clock.1 - l.clock.0);
        super::apps_damage::draw_clock(dc, cb, hot, false, f_bold, f_small);
    }
    nativebar_common::dwrite::finish_text_frame();
    SelectObject(dc, of);
    GdiFlush();
    let mut out = std::slice::from_raw_parts(bits, (w * h) as usize).to_vec();
    if alpha < 255 {
        bg.composite(&mut out, alpha);
    } else {
        for p in &mut out { *p |= 0xFF00_0000; }
    }
    slot.get().release();
    ReleaseDC(null_mut(), wdc);
    out.into_iter().flat_map(|px| px.to_le_bytes()).collect()
}
