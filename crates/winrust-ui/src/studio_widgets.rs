//! Specialized commercial Studio widgets: color swatch cards, 24h AutoDark timeline bar,
//! monitor topology cards, rich tray rows with privacy chips, and progress bars.

use winrust_common::style::mix;

use crate::canvas::TextAlign;
use crate::focus::UiRole;
use crate::layout::{FlexRow, RectI, grid_cells};
use crate::tokens::ensure_contrast;
use crate::widgets::UiCtx;

/// Clickable style swatch card used in AutoDark Fixed mode (`4-col` grid).
pub fn draw_color_swatch_card(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    label: &str,
    swatch_bg: u32,
    swatch_accent: u32,
    selected: bool,
    enabled: bool,
) {
    let focused = ctx.register(id, UiRole::CardOption, label, r, enabled, Some(selected));
    let m = ctx.tok.metrics;
    let fill = if selected {
        ctx.tok.bg_card_active
    } else if enabled && ctx.is_hovered(id) {
        ctx.tok.bg_card_hover
    } else {
        ctx.tok.bg_input
    };
    let border = if selected {
        (ctx.tok.accent, 1.5 * m.scale)
    } else {
        (ctx.tok.border_subtle, 1.0 * m.scale)
    };
    ctx.cv.round_box(r, m.radius_ctrl, Some(fill), Some(border));

    let inner = r.inset(m.px(8), m.px(4));
    let sw_s = m.px(22).min((inner.h() - m.px(2)).max(14));
    let (sw_area, lbl_r) = inner.split_left(sw_s, m.px(8));
    let sw_r = RectI::from_xywh(sw_area.left, r.top + (r.h() - sw_s) / 2, sw_s, sw_s);
    ctx.cv.round_box(sw_r, m.px(5) as f32, Some(swatch_bg), Some((swatch_accent, 1.8 * m.scale)));
    let fg = if selected || enabled { ctx.tok.ink_primary } else { ctx.tok.ink_secondary };
    ctx.cv.text(label, lbl_r, m.font_caption, if selected { 650 } else { 550 }, fg, TextAlign::Left, false);

    if focused {
        ctx.cv.focus_ring(r, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

/// 24-hour visual day/night schedule bar (amber daytime segment over slate nighttime background),
/// supporting overnight wrap when `dark_mins < light_mins`.
pub fn draw_timeline_bar(ctx: &mut UiCtx<'_>, r: RectI, light_mins: u16, dark_mins: u16) {
    let m = ctx.tok.metrics;
    let bh = m.px(8).min(r.h().max(4));
    let by = r.top + (r.h() - bh) / 2;
    let track = RectI::from_xywh(r.left, by, r.w(), bh);
    let night_col = 0x003B_291E; // #1E293B slate-800 (BGR COLORREF)
    let day_col = 0x0024_BFFB; // #FBBF24 amber-400 (BGR COLORREF)
    ctx.cv.round_box(track, m.radius_pill, Some(night_col), Some((ctx.tok.border_subtle, 1.0)));

    let w = track.w() as f32;
    let l = (light_mins % 1440) as f32 / 1440.0;
    let d = (dark_mins % 1440) as f32 / 1440.0;
    if l < d {
        let x0 = track.left + (w * l).round() as i32;
        let x1 = track.left + (w * d).round() as i32;
        if x1 > x0 {
            ctx.cv.round_box(RectI::new(x0, track.top, x1, track.bottom), m.radius_pill, Some(day_col), None);
        }
    } else if l > d {
        let x_end = track.left + (w * d).round() as i32;
        if x_end > track.left {
            ctx.cv.round_box(RectI::new(track.left, track.top, x_end, track.bottom), m.radius_pill, Some(day_col), None);
        }
        let x_start = track.left + (w * l).round() as i32;
        if track.right > x_start {
            ctx.cv.round_box(RectI::new(x_start, track.top, track.right, track.bottom), m.radius_pill, Some(day_col), None);
        }
    }
}

/// Clickable monitor topology card showing display name, pixel resolution, and active badge.
pub fn draw_monitor_card(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    title: &str,
    resolution: &str,
    primary_badge: Option<&str>,
    selected: bool,
    enabled: bool,
) {
    let focused = ctx.register(id, UiRole::CardOption, title, r, enabled, Some(selected));
    let m = ctx.tok.metrics;
    let fill = if selected {
        ctx.tok.bg_card_active
    } else if enabled && ctx.is_hovered(id) {
        ctx.tok.bg_card_hover
    } else {
        ctx.tok.bg_input
    };
    let border = if selected {
        (ctx.tok.accent, 1.5 * m.scale)
    } else {
        (ctx.tok.border_subtle, 1.0 * m.scale)
    };
    ctx.cv.round_box(r, m.radius_card, Some(fill), Some(border));

    let inner = r.inset(m.px(12), m.px(8));
    let (top_r, bot_r) = inner.split_top(m.px(22), m.px(2));
    if let Some(badge) = primary_badge {
        let (tw, _) = ctx.cv.measure(badge, m.font_caption, 650, 0, false);
        let bw = (tw + m.px(14)).min(top_r.w() / 2);
        let (lbl_r, b_raw) = top_r.split_right(bw, m.px(6));
        let bh = m.px(18).min(top_r.h());
        let br = RectI::from_xywh(b_raw.left, top_r.top + (top_r.h() - bh) / 2, bw, bh);
        ctx.cv.round_box(br, m.radius_pill, Some(ctx.tok.accent), None);
        ctx.cv.text(badge, br, m.font_caption, 650, ctx.tok.on_accent, TextAlign::Center, false);
        ctx.cv.text(title, lbl_r, m.font_body, 650, ctx.tok.ink_primary, TextAlign::Left, false);
    } else {
        ctx.cv.text(title, top_r, m.font_body, 650, ctx.tok.ink_primary, TextAlign::Left, false);
    }
    ctx.cv.text(resolution, bot_r, m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, false);

    if focused {
        ctx.cv.focus_ring(r, m.radius_card, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

/// Deterministic saturated monogram color (`0x00BBGGRR`) from an application key.
pub fn monogram_color(key: &str) -> u32 {
    const PAL: [u32; 8] = [
        0x005E_C522, // #22c55e green
        0x00F6_823B, // #3b82f6 blue
        0x00D4_B606, // #06b6d4 cyan
        0x0016_CC84, // #84cc16 lime
        0x00F1_6663, // #6366f1 indigo
        0x005E_3FE1, // #e13f5e rose
        0x000B_9EF5, // #f59e0b amber
        0x00F6_5C8B, // #8b5cf6 violet
    ];
    let hash = key.bytes().fold(5381usize, |h, b| h.wrapping_mul(33) ^ b.to_ascii_lowercase() as usize);
    PAL[hash % PAL.len()]
}

/// Rich system tray rule row: colored initial monogram avatar, app title + exe key, clickable
/// non-overlapping privacy toggle chip, and 3-state segmented control (`Bar` / `Drawer` / `Hidden`).
pub fn draw_tray_row_ex(
    ctx: &mut UiCtx<'_>,
    base_id: u32,
    privacy_id: u32,
    r: RectI,
    app_title: &str,
    exe_key: &str,
    monogram_bg: u32,
    sensitive: bool,
    privacy_label: &str,
    selected_slot: usize,
    slot_labels: [&str; 3],
    enabled: bool,
) {
    let m = ctx.tok.metrics;
    let inner = r.inset(m.px(10), m.px(4));
    let seg_w = (inner.w() * 34 / 100).clamp(m.px(140), m.px(186));
    let (left_area, seg_area) = inner.split_right(seg_w, m.px(10));

    let av_s = m.px(26).min((inner.h() - m.px(2)).max(18));
    let (av_slot, text_and_priv) = left_area.split_left(av_s, m.px(8));
    let av_r = RectI::from_xywh(av_slot.left, r.top + (r.h() - av_s) / 2, av_s, av_s);
    ctx.cv.round_box(av_r, m.px(7) as f32, Some(monogram_bg), None);
    let initial: String = app_title.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    let mono_fg = ensure_contrast(0x00FF_FFFF, monogram_bg, 3.0);
    ctx.cv.text(&initial, av_r, m.font_caption, 700, mono_fg, TextAlign::Center, false);

    let (pw_txt, _) = ctx.cv.measure(privacy_label, m.font_caption, 600, 0, false);
    let priv_w = (pw_txt + m.px(14)).max(m.px(40));
    let (label_r, priv_raw) = text_and_priv.split_right(priv_w, m.px(6));
    let mid = label_r.top + (label_r.h() * 54) / 100;
    ctx.cv.text(app_title, RectI::new(label_r.left, label_r.top, label_r.right, mid), m.font_body, 550, ctx.tok.ink_primary, TextAlign::Left, false);
    ctx.cv.text(exe_key, RectI::new(label_r.left, mid, label_r.right, label_r.bottom), m.font_caption, 400, ctx.tok.ink_secondary, TextAlign::Left, false);

    let priv_h = m.px(22).min(r.h() - m.px(6));
    let priv_r = RectI::from_xywh(priv_raw.left, r.top + (r.h() - priv_h) / 2, priv_w, priv_h);
    let pf = ctx.register(privacy_id, UiRole::Segment, format!("{app_title}: {privacy_label}"), priv_r, enabled, Some(sensitive));
    let p_bg = if sensitive {
        mix(ctx.tok.bg_card, ctx.tok.warn, if ctx.tok.is_light { 0.16 } else { 0.22 })
    } else if enabled && ctx.is_hovered(privacy_id) {
        ctx.tok.bg_card_hover
    } else {
        ctx.tok.bg_input
    };
    let p_border = if sensitive { (ctx.tok.warn, 1.0) } else { (ctx.tok.border_subtle, 1.0) };
    let p_fg = if sensitive { ensure_contrast(ctx.tok.warn, p_bg, 4.6) } else { ctx.tok.ink_secondary };
    ctx.cv.round_box(priv_r, m.radius_pill, Some(p_bg), Some(p_border));
    ctx.cv.text(privacy_label, priv_r, m.font_caption, 600, p_fg, TextAlign::Center, false);
    if pf {
        ctx.cv.focus_ring(priv_r, m.radius_pill, ctx.tok.focus_ring, m.focus_ring_w);
    }

    let ch = m.ctrl_h.min(r.h() - m.px(6));
    let group_r = RectI::from_xywh(seg_area.left, r.top + (r.h() - ch) / 2, seg_area.w(), ch);
    ctx.cv.round_box(group_r, m.radius_ctrl, Some(ctx.tok.bg_input), Some((ctx.tok.border_subtle, 1.0)));
    let pad_group = group_r.inset(m.px(2), m.px(2));
    let cells = grid_cells(pad_group, 3, pad_group.h(), m.px(2), 0, 3);
    for (idx, (&opt, &cell)) in slot_labels.iter().zip(cells.iter()).enumerate() {
        let id = base_id + idx as u32;
        let is_sel = idx == selected_slot.min(2);
        let focused = ctx.register(id, UiRole::Segment, format!("{app_title}: {opt}"), cell, enabled, Some(is_sel));
        if is_sel {
            ctx.cv.round_box(cell, m.radius_ctrl - 1.0, Some(ctx.tok.accent), None);
        } else if enabled && ctx.is_hovered(id) {
            ctx.cv.round_box(cell, m.radius_ctrl - 1.0, Some(ctx.tok.bg_card_hover), None);
        }
        let fg = if is_sel { ctx.tok.on_accent } else { ctx.tok.ink_secondary };
        ctx.cv.text(opt, cell.inset(m.px(3), 0), m.font_caption, if is_sel { 650 } else { 500 }, fg, TextAlign::Center, false);
        if focused {
            ctx.cv.focus_ring(cell, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
        }
    }
}

/// Horizontal rounded progress bar (used in the Sandbox Trial sidebar card).
pub fn draw_progress_bar(ctx: &mut UiCtx<'_>, r: RectI, frac: f32, fill_col: u32) {
    let m = ctx.tok.metrics;
    let bh = m.px(6).min(r.h().max(4));
    let by = r.top + (r.h() - bh) / 2;
    let track = RectI::from_xywh(r.left, by, r.w(), bh);
    ctx.cv.round_box(track, m.radius_pill, Some(ctx.tok.bg_input), None);
    let fw = ((track.w() as f32) * frac.clamp(0.02, 1.0)).round() as i32;
    if fw > 0 {
        ctx.cv.round_box(RectI::from_xywh(track.left, track.top, fw.min(track.w()), bh), m.radius_pill, Some(fill_col), None);
    }
}

/// Compact key-value diff row used inside the Share Code Pre-Import Diff preview box.
pub fn draw_diff_row(ctx: &mut UiCtx<'_>, r: RectI, key: &str, old_val: &str, new_val: &str) {
    let m = ctx.tok.metrics;
    let mut row = FlexRow::new(r.inset(m.px(10), 0), m.px(6));
    let key_r = row.take_left(m.px(96));
    let changed = old_val != new_val;
    let val_area = row.remaining();
    let half = (val_area.w() - m.px(18)).max(1) / 2;
    let (old_r, rest) = val_area.split_left(half, m.px(4));
    let (arrow_r, new_r) = rest.split_left(m.px(14), m.px(4));
    ctx.cv.text(key, key_r, m.font_caption, 600, ctx.tok.ink_primary, TextAlign::Left, false);
    ctx.cv.text(old_val, old_r, m.font_caption, 450, ctx.tok.ink_secondary, TextAlign::Left, false);
    ctx.cv.text("→", arrow_r, m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Center, false);
    let new_fg = if changed { ensure_contrast(ctx.tok.accent, ctx.tok.bg_card, 4.6) } else { ctx.tok.ink_secondary };
    ctx.cv.text(new_val, new_r, m.font_caption, if changed { 700 } else { 450 }, new_fg, TextAlign::Left, false);
}
