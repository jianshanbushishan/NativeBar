//! Compact high-density controls for NativeBar Studio.
//! Re-exported from `widgets` so callers share one unified import surface while keeping
//! `widgets.rs` cohesive and well under ADR-0002's deep-module threshold.

use nativebar_common::style::mix;

use crate::canvas::TextAlign;
use crate::focus::UiRole;
use crate::layout::{FlexRow, RectI, grid_cells};
use crate::tokens::ensure_contrast;
use crate::widgets::{ButtonKind, UiCtx, draw_button};

/// Compact sidebar navigation item supporting an optional trailing pill badge (e.g. tray count or conflict dot).
pub fn draw_sidebar_tab_badge(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    glyph: char,
    label: &str,
    active: bool,
    badge: Option<(&str, u32)>,
) {
    let focused = ctx.register(id, UiRole::Tab, label, r, true, Some(active));
    let hovered = ctx.is_hovered(id);
    let m = ctx.tok.metrics;

    let fill = if active {
        Some(ctx.tok.bg_card_active)
    } else if hovered {
        Some(ctx.tok.bg_card_hover)
    } else {
        None
    };
    let border = active.then(|| (mix(ctx.tok.border_subtle, ctx.tok.accent, 0.45), 1.0));
    if fill.is_some() || border.is_some() {
        ctx.cv.round_box(r, m.radius_ctrl, fill, border);
    }
    if active {
        let pill_h = (r.h() / 2).max(m.px(12));
        let pill_top = r.top + (r.h() - pill_h) / 2;
        let pill = RectI::new(r.left + m.px(3), pill_top, r.left + m.px(6), pill_top + pill_h);
        ctx.cv.round_box(pill, m.radius_pill, Some(ctx.tok.accent), None);
    }
    let inner = r.inset(m.px(8), 0);
    let mut row = FlexRow::new(inner, m.px(6));
    let icon_r = row.take_left(m.px(22));
    if let Some((btxt, bcol)) = badge {
        if btxt.is_empty() {
            let dot_r = row.take_right(m.px(12));
            ctx.cv.circle(
                (dot_r.left + dot_r.right) as f32 * 0.5,
                (dot_r.top + dot_r.bottom) as f32 * 0.5,
                3.5 * m.scale,
                Some(bcol),
                None,
            );
        } else {
            let (tw, _) = ctx.cv.measure(btxt, m.font_caption, 650, 0, false);
            let bw = (tw + m.px(12)).max(m.px(22));
            let bh = m.px(18).min((r.h() - m.px(6)).max(16));
            let raw_b = row.take_right(bw);
            let br = RectI::from_xywh(raw_b.left, r.top + (r.h() - bh) / 2, bw, bh);
            let bg = mix(ctx.tok.bg_sidebar, bcol, if ctx.tok.is_light { 0.14 } else { 0.22 });
            let fg = ensure_contrast(bcol, bg, 4.6);
            ctx.cv.round_box(br, m.radius_pill, Some(bg), None);
            ctx.cv.text(btxt, br, m.font_caption, 650, fg, TextAlign::Center, false);
        }
    }
    let fg = if active { ctx.tok.ink_primary } else { ctx.tok.ink_secondary };
    ctx.cv.glyph(glyph, icon_r, m.font_body, if active { ctx.tok.accent } else { fg });
    ctx.cv.text(label, row.remaining(), m.font_body, if active { 650 } else { 500 }, fg, TextAlign::Left, false);

    if focused {
        ctx.cv.focus_ring(r, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

/// Compact 2-column switch card tile used across all dense Studio views to keep pages ~1 screen tall.
pub fn draw_switch_tile(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    title: &str,
    subtitle: &str,
    on: bool,
    thumb_t: f32,
    enabled: bool,
) {
    let focused = ctx.register(id, UiRole::Switch, title, r, enabled, Some(on));
    let m = ctx.tok.metrics;
    let fill = if enabled && ctx.is_hovered(id) {
        ctx.tok.bg_card_hover
    } else {
        ctx.tok.bg_input
    };
    let border_col = if on && enabled {
        mix(ctx.tok.border_subtle, ctx.tok.accent, 0.45)
    } else {
        ctx.tok.border_subtle
    };
    ctx.cv.round_box(r, m.radius_ctrl, Some(fill), Some((border_col, 1.0 * m.scale)));

    let inner = r.inset(m.px(10), m.px(4));
    let sw_w = m.px(38);
    let sw_h = m.px(20);
    let (label_r, right_r) = inner.split_right(sw_w, m.px(8));
    let title_fg = if enabled { ctx.tok.ink_primary } else { ctx.tok.ink_secondary };
    if subtitle.is_empty() {
        ctx.cv.text(title, label_r, m.font_caption, 600, title_fg, TextAlign::Left, false);
    } else {
        let mid = label_r.top + (label_r.h() * 54) / 100;
        ctx.cv.text(title, RectI::new(label_r.left, label_r.top + m.px(1), label_r.right, mid), m.font_caption, 600, title_fg, TextAlign::Left, false);
        ctx.cv.text(subtitle, RectI::new(label_r.left, mid, label_r.right, label_r.bottom - m.px(1)), m.font_caption, 400, ctx.tok.ink_secondary, TextAlign::Left, false);
    }

    let pill_r = RectI::from_xywh(right_r.left, r.top + (r.h() - sw_h) / 2, sw_w, sw_h);
    let t = thumb_t.clamp(0.0, 1.0);
    let track_bg = if enabled {
        mix(ctx.tok.bg_card, ctx.tok.accent, t)
    } else {
        mix(ctx.tok.bg_card, ctx.tok.border_subtle, 0.35)
    };
    let track_border = if on && enabled { ctx.tok.accent } else { ctx.tok.border_strong };
    ctx.cv.round_box(pill_r, m.radius_pill, Some(track_bg), Some((track_border, 1.0 * m.scale)));

    let pad = 2.5 * m.scale;
    let rad = (sw_h as f32 * 0.5 - pad).max(3.5);
    let cx = pill_r.left as f32 + pad + rad + (sw_w as f32 - (pad + rad) * 2.0) * t;
    let cy = pill_r.top as f32 + sw_h as f32 * 0.5;
    let thumb_col = if enabled && t > 0.5 { ctx.tok.on_accent } else { ctx.tok.ink_secondary };
    ctx.cv.circle(cx, cy, rad, Some(thumb_col), None);

    if focused {
        ctx.cv.focus_ring(r, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

/// Toggle/filter pill chip button.
pub fn draw_chip_button(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    label: &str,
    selected: bool,
    enabled: bool,
) {
    let focused = ctx.register(id, UiRole::Segment, label, r, enabled, Some(selected));
    let m = ctx.tok.metrics;
    let fill = if selected {
        ctx.tok.accent_soft
    } else if enabled && ctx.is_hovered(id) {
        ctx.tok.bg_card_hover
    } else {
        ctx.tok.bg_input
    };
    let border = if selected {
        (ctx.tok.accent, 1.2 * m.scale)
    } else {
        (ctx.tok.border_subtle, 1.0 * m.scale)
    };
    let fg = if !enabled {
        ctx.tok.ink_secondary
    } else if selected {
        ensure_contrast(ctx.tok.accent, fill, 4.6)
    } else {
        ctx.tok.ink_secondary
    };
    ctx.cv.round_box(r, m.radius_pill, Some(fill), Some(border));
    ctx.cv.text(label, r.inset(m.px(6), 0), m.font_caption, 600, fg, TextAlign::Center, false);
    if focused {
        ctx.cv.focus_ring(r, m.radius_pill, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

/// Inline keyboard shortcut recorder with optional Replace / Swap conflict resolution buttons.
pub fn draw_hotkey_recorder_row_ex(
    ctx: &mut UiCtx<'_>,
    record_id: u32,
    clear_id: u32,
    replace_id: u32,
    swap_id: u32,
    r: RectI,
    action_title: &str,
    binding_label: &str,
    recording: bool,
    conflict: Option<&str>,
    labels: [&str; 3], // [clear, replace, swap]
    enabled: bool,
) {
    let m = ctx.tok.metrics;
    let inner = r.inset(m.px(12), m.px(3));
    let ch = m.ctrl_h.min(r.h() - m.px(6));
    let cy = r.top + (r.h() - ch) / 2;
    let has_cf = conflict.is_some();
    let right_w = if has_cf {
        m.px(344).min(inner.w() * 66 / 100)
    } else {
        m.px(224).min(inner.w() * 54 / 100)
    };
    let (label_r, right_r) = inner.split_right(right_w, m.px(8));
    if let Some(msg) = conflict {
        let mid = label_r.top + (label_r.h() * 52) / 100;
        ctx.cv.text(action_title, RectI::new(label_r.left, label_r.top, label_r.right, mid), m.font_body, 550, ctx.tok.ink_primary, TextAlign::Left, false);
        ctx.cv.text(msg, RectI::new(label_r.left, mid, label_r.right, label_r.bottom), m.font_caption, 600, ctx.tok.warn, TextAlign::Left, false);
    } else {
        ctx.cv.text(action_title, label_r, m.font_body, 550, ctx.tok.ink_primary, TextAlign::Left, false);
    }

    let mut row = FlexRow::new(RectI::from_xywh(right_r.left, cy, right_r.w(), ch), m.px(5));
    let clr_r = row.take_right(m.px(66));
    if has_cf {
        let sw_r = row.take_right(m.px(48));
        let rp_r = row.take_right(m.px(48));
        draw_button(ctx, replace_id, rp_r, labels[1], ButtonKind::Secondary, enabled);
        draw_button(ctx, swap_id, sw_r, labels[2], ButtonKind::Secondary, enabled);
    }
    let rec_r = row.remaining();
    let focused = ctx.register(record_id, UiRole::HotkeyRecorder, action_title, rec_r, enabled, Some(recording));
    let rec_bg = if recording { ctx.tok.accent_soft } else { ctx.tok.bg_input };
    let rec_border = if recording {
        (ctx.tok.accent, 1.8 * m.scale)
    } else if has_cf {
        (ctx.tok.warn, 1.4 * m.scale)
    } else {
        (ctx.tok.border_strong, 1.0 * m.scale)
    };
    ctx.cv.round_box(rec_r, m.radius_ctrl, Some(rec_bg), Some(rec_border));
    ctx.cv.text(
        binding_label,
        rec_r.inset(m.px(6), 0),
        m.font_caption,
        650,
        if recording { ctx.tok.accent } else { ctx.tok.ink_primary },
        TextAlign::Center,
        false,
    );
    if focused {
        ctx.cv.focus_ring(rec_r, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
    }
    draw_button(ctx, clear_id, clr_r, labels[0], ButtonKind::Subtle, enabled);
}

/// Subtle collapsible disclosure row ("More settings ▾" / "Less ▴") for progressive disclosure.
pub fn draw_expander_row(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    label: &str,
    hint: &str,
    expanded: bool,
) {
    let focused = ctx.register(id, UiRole::Button, label, r, true, Some(expanded));
    let m = ctx.tok.metrics;
    let hovered = ctx.is_hovered(id);
    let fill = if hovered {
        ctx.tok.bg_card_hover
    } else if expanded {
        ctx.tok.bg_input
    } else {
        ctx.tok.bg_card
    };
    let border_col = if expanded || hovered { ctx.tok.border_strong } else { ctx.tok.border_subtle };
    ctx.cv.round_box(r, m.radius_ctrl, Some(fill), Some((border_col, 1.0 * m.scale)));

    let inner = r.inset(m.px(12), 0);
    let mut row = FlexRow::new(inner, m.px(6));
    let chev_r = row.take_right(m.px(18));
    let glyph = if expanded { '\u{E70E}' } else { '\u{E70D}' };
    ctx.cv.glyph(glyph, chev_r, m.font_caption, if expanded { ctx.tok.accent } else { ctx.tok.ink_secondary });
    if !hint.is_empty() {
        let (hw, _) = ctx.cv.measure(hint, m.font_caption, 450, 0, false);
        let hr = row.take_right(hw.min(inner.w() / 2));
        ctx.cv.text(hint, hr, m.font_caption, 450, ctx.tok.ink_secondary, TextAlign::Right, false);
    }
    let fg = if expanded { ctx.tok.ink_primary } else { ctx.tok.ink_secondary };
    ctx.cv.text(label, row.remaining(), m.font_caption, 600, fg, TextAlign::Left, false);
    if focused {
        ctx.cv.focus_ring(r, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

/// Helper to lay out a compact grid row without boilerplate.
pub fn row_cells(r: RectI, cols: usize, gap: i32) -> Vec<RectI> {
    grid_cells(r, cols, r.h(), gap, 0, cols)
}
