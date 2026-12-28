//! Compact high-density controls for WinRust Studio's 9-tab + sub-tab architecture.
//! Re-exported from `widgets` so callers share one unified import surface while keeping
//! `widgets.rs` cohesive and well under ADR-0002's deep-module threshold.

use winrust_common::style::mix;

use crate::canvas::TextAlign;
use crate::focus::UiRole;
use crate::layout::{FlexRow, RectI, grid_cells};
use crate::tokens::ensure_contrast;
use crate::widgets::{ButtonKind, StageZoneSpec, UiCtx, draw_button};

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

/// Horizontal pill sub-tab strip rendered below the preview stage on multi-view tabs.
pub fn draw_subtab_bar(
    ctx: &mut UiCtx<'_>,
    base_id: u32,
    r: RectI,
    labels: &[&str],
    active: usize,
) {
    if labels.is_empty() {
        return;
    }
    let m = ctx.tok.metrics;
    ctx.cv.hline(r.left as f32, r.right as f32, (r.bottom - 1) as f32, ctx.tok.border_subtle, 1.0);
    let mut x = r.left;
    let gap = m.px(6);
    let ph = (r.h() - m.px(8)).clamp(m.px(26), m.px(32));
    let py = r.top + (r.h() - m.px(6) - ph) / 2;
    for (idx, &label) in labels.iter().enumerate() {
        let (tw, _) = ctx.cv.measure(label, m.font_caption, 650, 0, false);
        let pw = (tw + m.px(26)).min((r.right - x).max(0));
        if pw < 24 {
            break;
        }
        let pr = RectI::from_xywh(x, py, pw, ph);
        x += pw + gap;

        let id = base_id + idx as u32;
        let is_act = idx == active;
        let focused = ctx.register(id, UiRole::Tab, label, pr, true, Some(is_act));
        let fill = if is_act {
            ctx.tok.accent
        } else if ctx.is_hovered(id) {
            ctx.tok.bg_card_hover
        } else {
            ctx.tok.bg_card
        };
        let border = if is_act {
            (ctx.tok.accent, 1.0 * m.scale)
        } else {
            (ctx.tok.border_subtle, 1.0 * m.scale)
        };
        let fg = if is_act { ctx.tok.on_accent } else { ctx.tok.ink_secondary };
        ctx.cv.round_box(pr, m.radius_pill, Some(fill), Some(border));
        ctx.cv.text(label, pr.inset(m.px(8), 0), m.font_caption, 650, fg, TextAlign::Center, false);
        if focused {
            ctx.cv.focus_ring(pr, m.radius_pill, ctx.tok.focus_ring, m.focus_ring_w);
        }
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

/// Enhanced preset card supporting top-edge bar preview, checkmark badge, and disabled state.
pub fn draw_preset_card_ex(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    title: &str,
    subtitle: &str,
    preview_bg: u32,
    preview_accent: u32,
    floating_preview: bool,
    top_edge: bool,
    active: bool,
    enabled: bool,
) {
    let focused = ctx.register(id, UiRole::CardOption, title, r, enabled, Some(active));
    let m = ctx.tok.metrics;
    let fill = if active {
        ctx.tok.bg_card_active
    } else if enabled && ctx.is_hovered(id) {
        ctx.tok.bg_card_hover
    } else {
        ctx.tok.bg_input
    };
    let border = if active {
        (ctx.tok.accent, 1.6 * m.scale)
    } else if enabled && ctx.is_hovered(id) {
        (ctx.tok.border_strong, 1.0 * m.scale)
    } else {
        (ctx.tok.border_subtle, 1.0 * m.scale)
    };
    ctx.cv.round_box(r, m.radius_card, Some(fill), Some(border));

    let inner = r.inset(m.px(10), m.px(8));
    let (mini_r, text_r) = inner.split_top(m.px(32), m.px(6));
    ctx.cv.round_box(mini_r, m.px(6) as f32, Some(ctx.tok.bg_stage), Some((ctx.tok.border_subtle, 1.0)));
    let pad_x = if floating_preview { m.px(18) } else { m.px(4) };
    let bar_h = m.px(10);
    let bar_top = if top_edge { mini_r.top + m.px(4) } else { mini_r.bottom - m.px(4) - bar_h };
    let bar_r = RectI::new(mini_r.left + pad_x, bar_top, mini_r.right - pad_x, bar_top + bar_h);
    ctx.cv.round_box(bar_r, m.px(4) as f32, Some(preview_bg), None);
    let dot_r = RectI::from_xywh(bar_r.left + m.px(5), bar_r.top + m.px(2), m.px(12), bar_r.h() - m.px(4));
    ctx.cv.round_box(dot_r, m.radius_pill, Some(preview_accent), None);

    let (t_r, s_r) = text_r.split_top(m.px(18), m.px(2));
    if active {
        let chk_s = m.px(18);
        let (lbl_r, chk_r) = t_r.split_right(chk_s, m.px(6));
        ctx.cv.text(title, lbl_r, m.font_body, 650, ctx.tok.ink_primary, TextAlign::Left, false);
        let cr = RectI::from_xywh(chk_r.left, t_r.top + (t_r.h() - chk_s) / 2, chk_s, chk_s);
        ctx.cv.round_box(cr, m.radius_pill, Some(ctx.tok.accent), None);
        ctx.cv.glyph('\u{E73E}', cr, m.font_caption, ctx.tok.on_accent);
    } else {
        ctx.cv.text(title, t_r, m.font_body, 650, if enabled { ctx.tok.ink_primary } else { ctx.tok.ink_secondary }, TextAlign::Left, false);
    }
    ctx.cv.text(subtitle, s_r, m.font_caption, 400, ctx.tok.ink_secondary, TextAlign::Left, false);

    if focused {
        ctx.cv.focus_ring(r, m.radius_card, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

/// Interactive miniature monitor with 4 clickable edges (`0=Bottom, 1=Top, 2=Left, 3=Right`).
pub fn draw_edge_picker(
    ctx: &mut UiCtx<'_>,
    base_id: u32,
    r: RectI,
    current_idx: usize,
    labels: [&str; 4],
    enabled: bool,
) {
    let m = ctx.tok.metrics;
    ctx.cv.round_box(r, m.radius_card, Some(ctx.tok.bg_input), Some((ctx.tok.border_strong, 1.4 * m.scale)));
    let pad = m.px(6);
    let edge_h = m.px(22).min(r.h() / 4);
    let edge_w = m.px(42).min(r.w() / 3);
    let h_inset = (edge_w + m.px(6)).min(r.w() / 3);
    let v_inset = (edge_h + m.px(6)).min(r.h() / 3);

    let bot_r = RectI::new(r.left + h_inset, r.bottom - pad - edge_h, r.right - h_inset, r.bottom - pad);
    let top_r = RectI::new(r.left + h_inset, r.top + pad, r.right - h_inset, r.top + pad + edge_h);
    let left_r = RectI::new(r.left + pad, r.top + v_inset, r.left + pad + edge_w, r.bottom - v_inset);
    let right_r = RectI::new(r.right - pad - edge_w, r.top + v_inset, r.right - pad, r.bottom - v_inset);

    for (idx, (er, lbl)) in [(bot_r, labels[0]), (top_r, labels[1]), (left_r, labels[2]), (right_r, labels[3])].into_iter().enumerate() {
        let id = base_id + idx as u32;
        let sel = idx == current_idx;
        let focused = ctx.register(id, UiRole::Segment, lbl, er, enabled, Some(sel));
        let fill = if sel {
            ctx.tok.accent
        } else if enabled && ctx.is_hovered(id) {
            ctx.tok.bg_card_hover
        } else {
            ctx.tok.bg_card
        };
        let fg = if sel { ctx.tok.on_accent } else { ctx.tok.ink_secondary };
        ctx.cv.round_box(er, m.px(5) as f32, Some(fill), None);
        ctx.cv.text(lbl, er, m.font_caption, 600, fg, TextAlign::Center, false);
        if focused {
            ctx.cv.focus_ring(er, m.px(5) as f32, ctx.tok.focus_ring, m.focus_ring_w);
        }
    }
}

/// Minimalist Studio Live Bar Stage (`side_idx`: 0=Bottom, 1=Top, 2=Left, 3=Right) with collapse toggle.
pub fn draw_studio_live_stage(
    ctx: &mut UiCtx<'_>,
    r: RectI,
    title: &str,
    collapse_id: u32,
    collapse_label: &str,
    collapsed: bool,
    zones: &[StageZoneSpec<'_>],
    side_idx: usize,
    floating: bool,
    flat: bool,
    bar_bg: u32,
    bar_fg: u32,
    bar_accent: u32,
) {
    let m = ctx.tok.metrics;
    ctx.cv.round_box(r, m.radius_card, Some(ctx.tok.bg_card), Some((ctx.tok.border_subtle, 1.0)));
    let inner = r.inset(m.px(12), m.px(7));
    let hdr_h = m.px(22);
    let (hdr_r, stage_r) = if collapsed {
        (inner, RectI::default())
    } else {
        inner.split_top(hdr_h, m.px(6))
    };
    let (ttl_r, btn_r) = hdr_r.split_right(m.px(54), m.px(8));
    ctx.cv.text(title, ttl_r, m.font_caption, 650, ctx.tok.ink_secondary, TextAlign::Left, false);
    draw_button(ctx, collapse_id, btn_r, collapse_label, ButtonKind::Subtle, true);
    if collapsed || stage_r.is_empty() {
        return;
    }

    ctx.cv.round_box(stage_r, m.radius_ctrl, Some(ctx.tok.bg_stage), Some((ctx.tok.border_subtle, 1.0)));
    let bar_pad = m.px(5);
    let is_vert = side_idx == 2 || side_idx == 3;
    let bar_rad = if floating { m.radius_card } else { m.px(6) as f32 };
    let bar_border = if flat { None } else { Some((mix(bar_bg, bar_fg, 0.22), 1.0)) };

    let zone_strip = if is_vert {
        let strip_w = m.px(12);
        let strip_r = if side_idx == 2 {
            RectI::new(stage_r.left + bar_pad, stage_r.top + bar_pad, stage_r.left + bar_pad + strip_w, stage_r.bottom - bar_pad)
        } else {
            RectI::new(stage_r.right - bar_pad - strip_w, stage_r.top + bar_pad, stage_r.right - bar_pad, stage_r.bottom - bar_pad)
        };
        ctx.cv.round_box(strip_r, m.radius_pill, Some(bar_accent), None);
        let content_l = if side_idx == 2 { strip_r.right + m.px(8) } else { stage_r.left + bar_pad };
        let content_r = if side_idx == 2 { stage_r.right - bar_pad } else { strip_r.left - m.px(8) };
        let bh = m.px(30).min((stage_r.h() - bar_pad * 2).max(20));
        let top = stage_r.top + (stage_r.h() - bh) / 2;
        let bar_r = RectI::new(content_l, top, content_r, top + bh);
        ctx.cv.round_box(bar_r, bar_rad, Some(bar_bg), bar_border);
        bar_r
    } else {
        let mx = if floating { m.px(24) } else { bar_pad };
        let bh = m.px(30).min((stage_r.h() - bar_pad * 2).max(20));
        let top = if side_idx == 1 { stage_r.top + bar_pad } else { stage_r.bottom - bar_pad - bh };
        let bar_r = RectI::new(stage_r.left + mx, top, stage_r.right - mx, top + bh);
        ctx.cv.round_box(bar_r, bar_rad, Some(bar_bg), bar_border);
        bar_r
    };

    if zones.is_empty() {
        return;
    }
    let slots = zone_strip.inset(m.px(5), m.px(3));
    let gap = m.px(5);
    let total_w: i32 = zones.iter().map(|z| z.weight.max(1)).sum();
    let avail_w = (slots.w() - gap * (zones.len() as i32 - 1)).max(zones.len() as i32);
    let mut cx = slots.left;
    for (idx, z) in zones.iter().enumerate() {
        let w = if idx + 1 == zones.len() { (slots.right - cx).max(0) } else { (avail_w * z.weight.max(1)) / total_w };
        let zr = RectI::new(cx, slots.top, cx + w, slots.bottom);
        cx += w + gap;
        draw_stage_zone(ctx, z, zr, bar_bg, bar_fg, bar_accent);
    }
}

fn draw_stage_zone(ctx: &mut UiCtx<'_>, z: &StageZoneSpec<'_>, zr: RectI, bar_bg: u32, bar_fg: u32, bar_accent: u32) {
    let m = ctx.tok.metrics;
    let focused = ctx.register(z.id, UiRole::StageZone, z.label, zr, true, Some(z.highlighted));
    let hovered = ctx.is_hovered(z.id);
    let pill_bg = if z.highlighted {
        Some(mix(bar_bg, bar_accent, 0.28))
    } else if hovered {
        Some(mix(bar_bg, bar_fg, 0.16))
    } else {
        Some(mix(bar_bg, bar_fg, 0.08))
    };
    let pill_border = (z.highlighted || hovered).then_some((bar_accent, if z.highlighted { 1.4 * m.scale } else { 1.0 * m.scale }));
    ctx.cv.round_box(zr, m.px(5) as f32, pill_bg, pill_border);
    let (gr, tr) = zr.inset(m.px(5), 0).split_left(m.px(16), m.px(3));
    ctx.cv.glyph(z.glyph, gr, m.font_caption, bar_accent);
    ctx.cv.text(z.label, tr, m.font_caption, 600, bar_fg, TextAlign::Left, false);
    if focused {
        ctx.cv.focus_ring(zr, m.px(5) as f32, ctx.tok.focus_ring, m.focus_ring_w);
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
        m.px(330).min(inner.w() * 64 / 100)
    } else {
        m.px(210).min(inner.w() * 52 / 100)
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
    let clr_r = row.take_right(m.px(52));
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

/// Helper to lay out a compact grid row without boilerplate.
pub fn row_cells(r: RectI, cols: usize, gap: i32) -> Vec<RectI> {
    grid_cells(r, cols, r.h(), gap, 0, cols)
}
