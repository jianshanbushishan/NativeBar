#![allow(unsafe_op_in_unsafe_fn)]
//! Redesigned Start Menu painter matching the V2 frosted glass design:
//! Two-zone architectural shell (Left editorial stage + Right luminous cabin),
//! borderless Pinned Apps grid, Bento widget cards, ultra-clean footer with circular portrait
//! + swatch pill + borderless dark/settings icons + power controls, and authentic 12-theme picker.

use super::*;
use super::start_bento_widgets::{
    paint_media_card, paint_note_card, paint_poetry_card, paint_pomo_card, paint_todo_card,
};
use super::start_weather::paint_weather_card;
use super::start_tiles::{draw_drag_ghost, draw_pin_tile, draw_stack_on_outline, tile_inset};
use crate::fly::start_bento::{BentoLayout, bento_compute, to_phys};

#[allow(clippy::too_many_arguments)]
pub(in crate::fly::draw) unsafe fn paint_start(
    dc: HDC,
    _k: Kind,
    w: i32,
    h: i32,
    f_txt: HFONT,
    f_small: HFONT,
    f_glyph: HFONT,
    f_glyph_sm: HFONT,
    f_semi: HFONT,
    f_title: HFONT,
    f_label: HFONT,
    f_hero: HFONT,
    f_big: HFONT,
    f_tiny: HFONT,
    f_serif: HFONT,
    f_seal: HFONT,
) {
    if app_search::showing() { return app_search::paint(dc, w, h, f_semi, f_tiny); }
    let b = bento_compute();
    let gt = glass_tokens();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| {
        row_glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
    };

    // Clip body area above the footer so tight monitors never draw over footer controls
    let body_clip = SaveDC(dc);
    IntersectClipRect(dc, 0, 0, sc(w), sc(b.footer_y));

    // Architectural two-zone split: subtle luminous Right Cabin with 1px hairline divider
    if b.cabin_x > 0 {
        let cabin_rc = RECT { left: sc(b.cabin_x), top: 0, right: sc(w), bottom: sc(b.footer_y) };
        fill(dc, cabin_rc, gt.cabin_bg, 0);
        fill(dc, RECT { left: sc(b.cabin_x), top: 0, right: sc(b.cabin_x) + 1, bottom: sc(b.footer_y) }, gt.divider, 0);
        // Restore top specular catchlight across the right cabin edge
        draw_top_catchlight(dc, sc(b.cabin_x) + sc(8), sc(w) - sc(20), 1, gt.shell_spec_argb);
    }

    // Skip work before creating GDI+ paths, shaping text or borrowing data. Include the card shadow.
    let visible = |card: Option<RECT>| card.is_some_and(|rc| {
        RectVisible(dc, &r(rc.left - 20, rc.top - 20, rc.right + 20, rc.bottom + 20)) != 0
    });

    // Left stage: Editorial Weather + Museum Poetry + Precision Pomodoro
    if visible(b.weather) { paint_weather_card(dc, &b, &gt, &g, f_small, f_semi, f_hero, f_tiny); }
    if visible(b.poetry) { paint_poetry_card(dc, &b, &gt, &g, over, f_serif, f_big, f_tiny, f_seal, f_glyph_sm); }
    if visible(b.pomo) { paint_pomo_card(dc, &b, &gt, &g, f_txt, f_semi, f_tiny); }

    // Right cabin: Open Pinned Apps grid (no heavy enclosing card border!)
    let apps = apps_arc();
    let active_drag = PIN_DRAG.get().filter(|d| d.active);
    let show_pins = visible(Some(b.pins_card));
    let mut pin_items = Vec::new();
    if show_pins || active_drag.is_some() {
        let (offset, n) = if active_drag.is_some() { (0, usize::MAX) }
            else { (b.pin_tiles.first().map_or(0, |t| t.0), b.pin_tiles.len()) };
        pin_items.extend(lock_pins().items.iter().skip(offset).take(n).cloned());
        paint_pins_section(dc, &b, &gt, &pin_items, offset, &apps, active_drag, &g, over, f_txt, f_small, f_semi, f_title, f_tiny);
    }

    // Right cabin: Today's To-Do + Optional Media + Optional Scratchpad
    if visible(b.todo_card) { paint_todo_card(dc, &b, &gt, &g, over, f_small, f_semi, f_label, f_tiny, f_glyph); }
    if visible(b.media_card) { paint_media_card(dc, &b, &gt, &g, f_small, f_semi, f_glyph); }
    if visible(b.note_card) { paint_note_card(dc, &b, &gt, &g, f_small, f_semi, f_tiny); }

    if b.scroll_max > 0 {
        let fy = b.footer_y;
        let track = (fy - 16).max(1);
        let thumb = (track * fy / (fy + b.scroll_max)).max(16);
        let y = 8 + (track - thumb) * b.scroll_offset / b.scroll_max;
        fill(dc, r(w - 6, y, w - 3, y + thumb), gt.rail, sc(3));
    }

    RestoreDC(dc, body_clip);

    // Footer: Circular Portrait + Name | Swatch Pill · Moon/Sun · Gear ... Power Icons
    if RectVisible(dc, &r(0, b.footer_y - 2, w, h)) != 0 {
        draw_bento_footer(dc, &b, &gt, w, h, f_glyph, f_small, f_semi, f_tiny, over);
    }

    // Hover tooltips & popovers (suppressed while a modal popover or folder is open)
    let has_modal = b.theme_pop.is_some() || b.city_pop.is_some() || b.rem_pop.is_some() || OPEN_PIN_GROUP.get().is_some();
    if !has_modal {
        start_popovers::paint_poetry_note_popover(dc, &b, &gt, over, f_semi, f_small, f_tiny);
        start_popovers::paint_todo_action_tooltip(dc, w, &gt, over, f_tiny);
        start_popovers::paint_power_tooltip(dc, w, h, &gt, over, f_tiny);
    }

    // Floating upward 12-theme MyMusic picker popover
    if b.theme_pop.is_some() {
        paint_theme_popover(dc, &b, &gt, over, f_semi, f_tiny);
    }

    // Floating Custom City search & selection popover
    if b.city_pop.is_some() {
        start_popovers::paint_city_popover(dc, &b, &gt, over, f_small, f_semi, f_tiny);
    }

    // Floating To-Do Date & Time Reminder popover
    if b.rem_pop.is_some() {
        start_popovers::paint_rem_popover(dc, &b, &gt, over, f_semi, f_label, f_small, f_tiny, f_glyph_sm);
    }

    // Floating Pinned Folder overlay (independent layer — never shifts layout underneath)
    let icons = start_icon_sizes();
    paint_open_group(dc, w, h, &apps, gt.card_bg, f_small, f_txt, f_title, icons.pin, active_drag);

    // Drag ghost on top of everything
    if let Some(d) = active_drag {
        draw_drag_ghost(dc, d, &pin_items, &apps, gt.card_bg, f_small, f_txt, icons.pin);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_pins_section(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    pin_items: &[crate::start_pins::StartItem],
    offset: usize,
    apps: &[AppEntry],
    active_drag: Option<PinDrag>,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    over: Option<Act>,
    f_txt: HFONT,
    f_small: HFONT,
    f_semi: HFONT,
    f_title: HFONT,
    f_tiny: HFONT,
) {
    let c = b.pins_card;
    let base_bg = if b.cabin_x > 0 { gt.cabin_bg } else { gt.shell_top };

    let all = start_bento::all_apps_rect(b);
    g(Act::StartAll, all, base_bg, gt.hover_shell, sc(12));
    SelectObject(dc, f_title);
    text(dc, t!("Все приложения ›", "All apps ›", zh: "所有应用 ›"), all, gt.ink, DT_CENTER);
    if c.right - c.left >= 352 || b.pin_pages <= 1 {
        SelectObject(dc, f_tiny);
        text(dc, &b.pin_total.to_string(), r(c.left + 148, c.top, c.left + 182, c.top + 28), gt.sec, DT_CENTER);
    }

    if b.pin_pages > 1 {
        for &(dot, p_idx) in &b.pin_dots {
            let active = p_idx == b.pin_page;
            let cx = (dot.left + dot.right) / 2;
            let cy = (dot.top + dot.bottom) / 2;
            let dw = if active { 14 } else { 6 };
            let dr = r(cx - dw / 2, cy - 3, cx + dw - dw / 2, cy + 3);
            fill(dc, dr, if active { gt.accent } else { gt.rail }, dr.bottom - dr.top);
        }
        SelectObject(dc, f_semi);
        if let Some(prev) = b.pin_prev {
            let prc = to_phys(prev);
            g(Act::StartPinPage(-1), prc, base_bg, gt.hover_shell, sc(12));
            let col = if b.pin_page > 0 { gt.sec } else { mix(gt.sec, base_bg, 0.52) };
            text(dc, "‹", prc, col, DT_CENTER);
        }
        if let Some(next) = b.pin_next {
            let nrc = to_phys(next);
            g(Act::StartPinPage(1), nrc, base_bg, gt.hover_shell, sc(12));
            let col = if b.pin_page + 1 < b.pin_pages { gt.sec } else { mix(gt.sec, base_bg, 0.52) };
            text(dc, "›", nrc, col, DT_CENTER);
        }
    }

    if b.pin_tiles.is_empty() {
        SelectObject(dc, f_small);
        text(
            dc,
            t!(
                "Перетащите приложение на кнопку «Пуск» или на панель, чтобы закрепить",
                "Drag an app or shortcut onto Start to pin it here",
                zh: "将应用或快捷方式拖到“开始”按钮或面板上即可固定",
                tw: "將應用程式或捷徑拖曳到「開始」按鈕或面板上即可釘選"
            ),
            r(c.left + 12, c.top + 44, c.right - 12, c.bottom - 12),
            gt.sec,
            DT_CENTER,
        );
        return;
    }

    let icon_px = bento_pin_icon_px(b.pin_rows);
    let drag_on = active_drag.is_some();
    let drop_preview = active_drag.and_then(|d| pin_drop_preview(b.w, d));
    let now = std::time::Instant::now();

    for &(abs_idx, lrc) in &b.pin_tiles {
        if active_drag.is_some_and(|d| d.src == PinDragSrc::Top(abs_idx)) {
            continue;
        }
        let Some(item) = pin_items.get(abs_idx - offset) else { continue };
        let (gx, gy) = tile_glide_offset(&pin_item_glide_key(item), now);
        let prc = to_phys(lrc);
        let rc = RECT { left: prc.left + gx, top: prc.top + gy, right: prc.right + gx, bottom: prc.bottom + gy };
        if RectVisible(dc, &rc) == 0 { continue; }
        let box_rc = tile_inset(rc);
        let is_hot = !drag_on && over == Some(Act::PinItem(abs_idx));
        row_glow(dc, 2_000_000 + abs_idx as i32, is_hot, box_rc, base_bg, gt.hover_shell, sc(20));
        if is_hot {
            let stroke_rc = RECT { left: box_rc.left, top: box_rc.top, right: box_rc.right - 1, bottom: box_rc.bottom - 1 };
            fill_outline_alpha(dc, stroke_rc, 0, argb(gt.card_border, 220), 1.0, sc(20));
        }
        draw_pin_tile(dc, rc, item, apps, base_bg, f_small, f_txt, icon_px);
    }

    if let Some((_, crate::start_pins::DropAction::StackOn(_), target_rc)) = drop_preview {
        draw_stack_on_outline(dc, target_rc);
    }
}

/// Draws the signature MyMusic 3-dot swatch (`[ink, rail, accent]`, exact V2 `swatchHTML`)
/// with crisp ring cutouts and an optional checkmark inside the accent dot when selected.
unsafe fn draw_three_dots(dc: HDC, left: i32, cy: i32, dots: [u32; 3], ring_col: u32, checked: bool, check_col: u32) {
    let d = sc(11).max(9);
    let step = (d * 58 / 100).max(5);
    let ring_pad = (SCALE.get() * 1.0).max(1.0);
    let mut g: *mut GpGraphics = null_mut();
    let use_gdip = GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null();
    if use_gdip {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    }
    for (idx, col) in dots.iter().enumerate() {
        let x = left + idx as i32 * step;
        let rc = RECT { left: x, top: cy - d / 2, right: x + d, bottom: cy - d / 2 + d };
        if use_gdip {
            let mut rbr: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb(ring_col, 255), &mut rbr) == 0 && !rbr.is_null() {
                GdipFillEllipse(g, rbr as *mut GpBrush, rc.left as f32 - ring_pad, rc.top as f32 - ring_pad, d as f32 + ring_pad * 2.0, d as f32 + ring_pad * 2.0);
                GdipDeleteBrush(rbr as *mut GpBrush);
            }
            let mut fbr: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb(*col, 255), &mut fbr) == 0 && !fbr.is_null() {
                GdipFillEllipse(g, fbr as *mut GpBrush, rc.left as f32, rc.top as f32, d as f32, d as f32);
                GdipDeleteBrush(fbr as *mut GpBrush);
            }
        } else {
            fill(dc, inset(rc, -1), ring_col, d + 2);
            fill(dc, rc, *col, d);
        }
    }
    if checked && use_gdip {
        let ax = (left + 2 * step) as f32;
        let ay = (cy - d / 2) as f32;
        let df = d as f32;
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(check_col, 255), (df * 0.16).max(1.4), UnitPixel, &mut pen) == 0 && !pen.is_null() {
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipDrawLine(g, pen, ax + df * 0.27, ay + df * 0.52, ax + df * 0.44, ay + df * 0.69);
            GdipDrawLine(g, pen, ax + df * 0.44, ay + df * 0.69, ax + df * 0.74, ay + df * 0.34);
            GdipDeletePen(pen);
        }
    }
    if use_gdip {
        GdipDeleteGraphics(g);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_bento_footer(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    w: i32,
    h: i32,
    f_glyph: HFONT,
    f_small: HFONT,
    f_semi: HFONT,
    f_tiny: HFONT,
    over: Option<Act>,
) {
    let fy = b.footer_y;
    let foot_bg = gt.footer_bg;
    fill(dc, RECT { left: 0, top: sc(fy), right: sc(w), bottom: sc(h) }, foot_bg, 0);
    // Clean full-width hairline divider at footer top
    fill(dc, RECT { left: 0, top: sc(fy), right: sc(w), bottom: sc(fy) + 1 }, gt.divider, 0);

    // Circular User Portrait + Username
    if b.divider_x != 0 {
        crate::user_avatar::draw_avatar(dc, to_phys(b.avatar_rc));
        SelectObject(dc, f_semi);
        text(dc, crate::user_avatar::display_name(), to_phys(b.user_rc), gt.ink, DT_LEFT);
    }
    // Vertical hairline divider & 3 sleek relocated controls (exact V2 footer!)
    if !asks_power() {
        if b.divider_x != 0 { fill(dc, r(b.divider_x, fy + 18, b.divider_x + 1, fy + 34), gt.divider, 0); }

        // 1) 配色: compact glass pill with 3 overlapping dots [ink, rail, accent] + theme name
        let t_rc = to_phys(b.theme_btn);
        let t_open = crate::fly::start_bento::theme_open();
        let t_bg = if t_open { gt.pill_accent_bg } else { gt.card_bg };
        let t_border = if t_open { gt.pill_accent_border } else { gt.card_border };
        draw_bordered_pill(dc, t_rc, t_bg, t_border, sc(18));
        row_glow(dc, 1_500_001, over == Some(Act::StartThemeToggle), inset(t_rc, 1), t_bg, gt.hover_card, sc(16));
        let active_preset = winrust_common::style::active_preset();
        let active_dots = active_preset
            .map_or([gt.ink, gt.rail, gt.accent], |pr| [pr.ink, pr.rail, pr.accent]);
        let theme_lbl = active_preset.map_or_else(|| t!("Цвета", "Themes", zh: "配色", tw: "配色"), |pr| pr.title());
        draw_three_dots(dc, t_rc.left + sc(9), (t_rc.top + t_rc.bottom) / 2, active_dots, t_bg, false, gt.on_accent);
        SelectObject(dc, f_tiny);
        if b.divider_x != 0 { text(
            dc,
            theme_lbl,
            RECT { left: t_rc.left + sc(38), right: t_rc.right - sc(7), ..t_rc },
            if t_open { gt.accent } else { gt.sec },
            DT_CENTER,
        ); }

        // 2) 深浅主题: borderless minimal Moon (in Light) / Sun (in Dark) icon button
        let ld_rc = to_phys(b.light_dark_btn);
        let ld_hot = over == Some(Act::StartLightDark);
        row_glow(dc, 1_500_002, ld_hot, ld_rc, foot_bg, gt.hover_shell, sc(16));
        SelectObject(dc, f_glyph);
        // Show Moon in light mode (click -> dark) and Sun in dark mode (click -> light), matching V2
        let glyph = if gt.dark { "\u{E706}" } else { "\u{E708}" };
        text(dc, glyph, ld_rc, if ld_hot { gt.ink } else { gt.sec }, DT_CENTER);

        // 3) 设置: borderless minimal Gear icon button
        let st_rc = to_phys(b.settings_btn);
        let st_hot = over == Some(Act::StartOpenSettings);
        row_glow(dc, 1_500_003, st_hot, st_rc, foot_bg, gt.hover_shell, sc(16));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E713}", st_rc, if st_hot { gt.ink } else { gt.sec }, DT_CENTER);
    }

    // Right side: minimalist monochrome Power buttons + optional confirm prompt
    for (rc, a) in power_rects(w, h) {
        let key = rc.top * 4096 + rc.left + 1_000_000;
        let is_hot = over == Some(a);
        match a {
            Act::Power(pw) => {
                glow(dc, key, is_hot, rc, foot_bg, gt.hover_shell, sc(16));
                SelectObject(dc, f_glyph);
                text(dc, power_face(pw).0, rc, if is_hot { gt.ink } else { gt.sec }, DT_CENTER);
            }
            Act::PowerGo(pw) => {
                let rest = mix(foot_bg, BAD, 0.78);
                fill(dc, rc, rest, sc(16));
                glow(dc, key, is_hot, rc, rest, BAD, sc(16));
                SelectObject(dc, f_small);
                text(dc, crate::power_verb(pw), rc, rgb(255, 255, 255), DT_CENTER);
            }
            Act::PowerNo => {
                let rest = gt.hover_shell;
                draw_bordered_pill(dc, rc, rest, gt.card_border, sc(16));
                glow(dc, key, is_hot, inset(rc, 1), rest, gt.hover_card, sc(14));
                SelectObject(dc, f_small);
                text(dc, crate::power_cancel(), rc, gt.ink, DT_CENTER);
            }
            _ => {}
        }
    }

    // Confirm prompt or status note in middle gap (power hover hints now float above each button)
    let note = NOTE.with_borrow(|n| n.clone());
    let prompt = if asks_power() {
        Some(crate::power_question(CONFIRM.get() as u8).to_string())
    } else if !note.is_empty() {
        Some(note)
    } else {
        None
    };
    if let Some(msg) = prompt {
        let n = power_order().len() as i32;
        let left_edge = if asks_power() { b.divider_x + 8 } else { b.settings_btn.right + 10 };
        let right_edge = if asks_power() { w - 262 } else { w - 22 - 44 * n };
        if right_edge > left_edge + 12 {
            SelectObject(dc, f_tiny);
            text(dc, &msg, r(left_edge, fy + 10, right_edge, fy + 42), if asks_power() { gt.ink } else { gt.sec }, DT_RIGHT);
        }
    }
}

unsafe fn paint_theme_popover(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    over: Option<Act>,
    f_semi: HFONT,
    f_tiny: HFONT,
) {
    let Some(pop) = b.theme_pop else { return };
    winrust_common::dwrite::flush_text_frame();
    let prc = to_phys(pop);
    // Feathered deep elevation shadow + frosted glass popover shell
    draw_soft_shadow(dc, prc, sc(28), gt.dark, true);
    draw_glass_card(dc, prc, gt.shell_top, gt.shell_bot, 90.0, gt.card_border, sc(28), gt);

    SelectObject(dc, f_semi);
    text(dc, t!("Светлые темы", "Light Themes", zh: "☀ 浅色主题（8 款）", tw: "☀ 淺色主題（8 款）"), r(pop.left + 14, pop.top + 10, pop.right - 14, pop.top + 28), gt.sec, DT_LEFT);
    text(dc, t!("Тёмные темы", "Dark Themes", zh: "☾ 深色主题（4 款）", tw: "☾ 深色主題（4 款）"), r(pop.left + 14, pop.top + 108, pop.right - 14, pop.top + 126), gt.sec, DT_LEFT);

    let active_idx = winrust_common::style::active_preset()
        .and_then(|pr| winrust_common::style::preset_index(pr.id));
    for &(irc, idx) in &b.theme_items {
        let preset = winrust_common::style::COLOR_PRESETS[idx];
        let selected = active_idx == Some(idx);
        let hovered = over == Some(Act::StartThemePick(idx));
        let rc = to_phys(irc);
        // Each theme chip renders in ITS OWN curated palette (exact V2 `renderThemeCardHTML`)
        let chip_bg = if selected {
            preset.light
        } else if hovered {
            preset.hover
        } else {
            preset.top
        };
        let chip_border = if selected { preset.accent } else { preset.rail };
        fill(dc, rc, chip_bg, sc(18));
        let stroke_rc = RECT { left: rc.left, top: rc.top, right: rc.right - 1, bottom: rc.bottom - 1 };
        fill_outline_alpha(dc, stroke_rc, 0, argb(chip_border, 255), if selected { 2.0 } else { 1.0 }, sc(18));
        let ring = if preset.dark { preset.top } else { preset.paper };
        let check_col = if preset.dark { preset.paper } else { rgb(255, 255, 255) };
        draw_three_dots(dc, rc.left + sc(8), (rc.top + rc.bottom) / 2, [preset.ink, preset.rail, preset.accent], ring, selected, check_col);
        SelectObject(dc, f_tiny);
        text(dc, preset.title(), RECT { left: rc.left + sc(38), right: rc.right - sc(4), ..rc }, preset.ink, DT_LEFT);
    }
}
