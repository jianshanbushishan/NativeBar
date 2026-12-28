//! Unified WinRust Design System components built on `D2dCanvas`, `Tokens`, and `FocusTree`.
//!
//! Every interactive widget automatically clips its hit-box to the active scroll viewport, enforces
//! minimum accessible touch/click dimensions, draws High-Contrast-aware focus rings in keyboard mode,
//! and replaces legacy external text-editor popups with inline visual controls.

use winrust_common::style::mix;

use crate::canvas::{D2dCanvas, TextAlign};
use crate::focus::{FocusTree, UiRole};
use crate::layout::{FlexRow, RectI, ScrollViewport, grid_cells};
use crate::tokens::Tokens;

pub use crate::compact::{
    draw_chip_button, draw_edge_picker, draw_hotkey_recorder_row_ex, draw_preset_card_ex,
    draw_sidebar_tab_badge, draw_studio_live_stage, draw_subtab_bar, draw_switch_tile, row_cells,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Subtle,
    Danger,
    ConfirmArmed,
}

#[derive(Clone, Copy, Debug)]
pub struct StageZoneSpec<'a> {
    pub id: u32,
    pub label: &'a str,
    pub glyph: char,
    pub weight: i32,
    pub highlighted: bool,
}

/// Per-frame immediate UI rendering & interaction registration context.
pub struct UiCtx<'a> {
    pub cv: &'a mut D2dCanvas,
    pub tok: &'a Tokens,
    pub focus: &'a mut FocusTree,
    pub hover_id: Option<u32>,
    pub pressed_id: Option<u32>,
}

impl<'a> UiCtx<'a> {
    pub fn register(
        &mut self,
        id: u32,
        role: UiRole,
        label: impl Into<String>,
        rect: RectI,
        enabled: bool,
        checked: Option<bool>,
    ) -> bool {
        let vis = rect.intersect(self.cv.clip());
        if vis.is_empty() {
            return false;
        }
        // Skip scroll-edge slivers clipped below minimum clickable size while keeping genuinely undersized widgets auditable.
        if rect.w() >= 16 && rect.h() >= 16 && (vis.w() < 16 || vis.h() < 16) {
            return false;
        }
        self.focus.register(id, role, label, vis, enabled, checked)
    }

    pub fn is_hovered(&self, id: u32) -> bool {
        self.hover_id == Some(id)
    }

    pub fn is_pressed(&self, id: u32) -> bool {
        self.pressed_id == Some(id)
    }
}

pub fn draw_sidebar_tab(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    glyph: char,
    label: &str,
    active: bool,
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
    let border = if active {
        Some((mix(ctx.tok.border_subtle, ctx.tok.accent, 0.45), 1.0))
    } else {
        None
    };
    if fill.is_some() || border.is_some() {
        ctx.cv.round_box(r, m.radius_ctrl, fill, border);
    }
    if active {
        let pill_h = (r.h() / 2).max(m.px(14));
        let pill_top = r.top + (r.h() - pill_h) / 2;
        let pill = RectI::new(r.left + m.px(3), pill_top, r.left + m.px(6), pill_top + pill_h);
        ctx.cv.round_box(pill, m.radius_pill, Some(ctx.tok.accent), None);
    }
    let icon_w = m.px(34);
    let (icon_r, text_r) = r.inset(m.px(8), 0).split_left(icon_w, m.px(4));
    let fg = if active { ctx.tok.ink_primary } else { ctx.tok.ink_secondary };
    ctx.cv.glyph(glyph, icon_r, m.font_section, if active { ctx.tok.accent } else { fg });
    ctx.cv.text(label, text_r, m.font_body, if active { 600 } else { 450 }, fg, TextAlign::Left, false);

    if focused {
        ctx.cv.focus_ring(r, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

pub fn draw_search_input(
    ctx: &mut UiCtx<'_>,
    id: u32,
    clear_id: Option<u32>,
    r: RectI,
    query: &str,
    placeholder: &str,
    active: bool,
) {
    let m = ctx.tok.metrics;
    let has_clear = !query.is_empty() && clear_id.is_some();
    let btn_s = m.px(22);
    let input_hit = if has_clear {
        RectI::new(r.left, r.top, (r.right - m.px(10) - btn_s - m.px(4)).max(r.left), r.bottom)
    } else {
        r
    };
    let focused = ctx.register(id, UiRole::SearchInput, placeholder, input_hit, true, Some(active));
    let border_col = if active || focused {
        ctx.tok.accent
    } else if ctx.is_hovered(id) {
        ctx.tok.border_strong
    } else {
        ctx.tok.border_subtle
    };
    let bw = if active || focused { 1.6 * m.scale } else { 1.0 * m.scale };
    ctx.cv.round_box(r, m.radius_ctrl, Some(ctx.tok.bg_input), Some((border_col, bw)));

    let mut row = FlexRow::new(r.inset(m.px(10), 0), m.px(6));
    let icon_r = row.take_left(m.px(20));
    ctx.cv.glyph('\u{E721}', icon_r, m.font_body, if active { ctx.tok.accent } else { ctx.tok.ink_secondary });

    if let Some(cid) = clear_id.filter(|_| !query.is_empty()) {
        let raw_clear = row.take_right(btn_s);
        let clear_r = RectI::from_xywh(raw_clear.left, r.top + (r.h() - btn_s) / 2, btn_s, btn_s);
        let cf = ctx.register(cid, UiRole::Button, "Clear search", clear_r, true, None);
        if ctx.is_hovered(cid) {
            ctx.cv.round_box(clear_r, m.radius_pill, Some(ctx.tok.bg_card_hover), None);
        }
        ctx.cv.glyph('\u{E711}', clear_r, m.font_caption, ctx.tok.ink_secondary);
        if cf {
            ctx.cv.focus_ring(clear_r, m.radius_pill, ctx.tok.focus_ring, m.focus_ring_w);
        }
    }

    let text_r = row.remaining();
    if query.is_empty() {
        ctx.cv.text(placeholder, text_r, m.font_body, 400, ctx.tok.ink_secondary, TextAlign::Left, false);
    } else {
        let display = if active { format!("{query}|") } else { query.to_string() };
        ctx.cv.text(&display, text_r, m.font_body, 500, ctx.tok.ink_primary, TextAlign::Left, false);
    }
}

/// Interactive Live Bar Stage: renders a scaled taskbar preview whose 5 semantic zones act as
/// direct navigation & visual feedback anchors.
pub fn draw_live_bar_stage(
    ctx: &mut UiCtx<'_>,
    r: RectI,
    caption: &str,
    zones: &[StageZoneSpec<'_>],
    floating: bool,
    bar_bg: u32,
    bar_fg: u32,
    bar_accent: u32,
) {
    let m = ctx.tok.metrics;
    ctx.cv.round_box(r, m.radius_card, Some(ctx.tok.bg_stage), Some((ctx.tok.border_subtle, 1.0)));

    let inner = r.inset(m.px(12), m.px(8));
    let (cap_r, stage_r) = inner.split_top(m.px(18), m.px(6));
    ctx.cv.text(caption, cap_r, m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);

    let bar_margin_x = if floating { m.px(22) } else { m.px(2) };
    let bar_h = stage_r.h().clamp(m.px(30), m.px(42));
    let bar_top = stage_r.bottom - bar_h;
    let bar_r = RectI::new(stage_r.left + bar_margin_x, bar_top, stage_r.right - bar_margin_x, stage_r.bottom);
    let bar_rad = if floating { m.radius_card } else { m.px(6) as f32 };
    ctx.cv.round_box(bar_r, bar_rad, Some(bar_bg), Some((mix(bar_bg, bar_fg, 0.20), 1.0)));

    if zones.is_empty() {
        return;
    }
    let gap = m.px(6);
    let slots = bar_r.inset(m.px(8), m.px(4));
    let total_weight: i32 = zones.iter().map(|z| z.weight.max(1)).sum();
    let avail_w = (slots.w() - gap * (zones.len() as i32 - 1)).max(zones.len() as i32);

    let mut cur_x = slots.left;
    for (idx, z) in zones.iter().enumerate() {
        let w = if idx + 1 == zones.len() {
            (slots.right - cur_x).max(0)
        } else {
            (avail_w * z.weight.max(1)) / total_weight
        };
        let zr = RectI::new(cur_x, slots.top, cur_x + w, slots.bottom);
        cur_x += w + gap;

        let focused = ctx.register(z.id, UiRole::StageZone, z.label, zr, true, Some(z.highlighted));
        let hovered = ctx.is_hovered(z.id);
        let pill_bg = if z.highlighted {
            Some(mix(bar_bg, bar_accent, 0.28))
        } else if hovered {
            Some(mix(bar_bg, bar_fg, 0.14))
        } else {
            Some(mix(bar_bg, bar_fg, 0.06))
        };
        let pill_border = if z.highlighted || hovered {
            Some((bar_accent, if z.highlighted { 1.5 * m.scale } else { 1.0 * m.scale }))
        } else {
            None
        };
        ctx.cv.round_box(zr, m.px(6) as f32, pill_bg, pill_border);

        let (gr, tr) = zr.inset(m.px(6), 0).split_left(m.px(18), m.px(4));
        ctx.cv.glyph(z.glyph, gr, m.font_caption, bar_accent);
        ctx.cv.text(z.label, tr, m.font_caption, 600, bar_fg, TextAlign::Left, false);

        if focused {
            ctx.cv.focus_ring(zr, m.px(6) as f32, ctx.tok.focus_ring, m.focus_ring_w);
        }
    }
}

pub fn draw_section_header(
    ctx: &mut UiCtx<'_>,
    r: RectI,
    glyph: char,
    title: &str,
    badge: Option<(&str, u32)>,
) {
    let m = ctx.tok.metrics;
    let mut row = FlexRow::new(r, m.px(8));
    let icon_r = row.take_left(m.px(22));
    ctx.cv.glyph(glyph, icon_r, m.font_section, ctx.tok.accent);

    if let Some((btxt, bcol)) = badge {
        let (tw, _) = ctx.cv.measure(btxt, m.font_caption, 600, 0, false);
        let bw = tw + m.px(16);
        let bh = m.px(22).min(r.h());
        let raw_b = row.take_right(bw);
        let br = RectI::from_xywh(raw_b.left, r.top + (r.h() - bh) / 2, bw, bh);
        let bg = mix(ctx.tok.bg_card, bcol, if ctx.tok.is_light { 0.16 } else { 0.24 });
        let fg = crate::tokens::ensure_contrast(bcol, bg, 4.6);
        ctx.cv.round_box(br, m.radius_pill, Some(bg), Some((mix(bg, bcol, 0.45), 1.0)));
        ctx.cv.text(btxt, br, m.font_caption, 600, fg, TextAlign::Center, false);
    }

    ctx.cv.text(title, row.remaining(), m.font_section, 650, ctx.tok.ink_primary, TextAlign::Left, false);
}

pub fn draw_card_shell(ctx: &mut UiCtx<'_>, r: RectI, highlighted: bool) {
    let m = ctx.tok.metrics;
    let border = if highlighted {
        (ctx.tok.accent, 1.6 * m.scale)
    } else {
        (ctx.tok.border_subtle, 1.0 * m.scale)
    };
    ctx.cv.round_box(r, m.radius_card, Some(ctx.tok.bg_card), Some(border));
}

fn draw_row_labels(ctx: &mut UiCtx<'_>, area: RectI, title: &str, subtitle: &str) {
    let m = ctx.tok.metrics;
    if subtitle.is_empty() {
        ctx.cv.text(title, area, m.font_body, 550, ctx.tok.ink_primary, TextAlign::Left, false);
    } else {
        let mid = area.top + (area.h() * 54) / 100;
        let top_r = RectI::new(area.left, area.top + m.px(3), area.right, mid);
        let sub_r = RectI::new(area.left, mid, area.right, area.bottom - m.px(3));
        ctx.cv.text(title, top_r, m.font_body, 550, ctx.tok.ink_primary, TextAlign::Left, false);
        ctx.cv.text(subtitle, sub_r, m.font_caption, 400, ctx.tok.ink_secondary, TextAlign::Left, false);
    }
}

pub fn draw_switch_row(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    title: &str,
    subtitle: &str,
    on: bool,
    thumb_t: f32,
) {
    let focused = ctx.register(id, UiRole::Switch, title, r, true, Some(on));
    let m = ctx.tok.metrics;
    if ctx.is_hovered(id) {
        ctx.cv.round_box(r, m.radius_ctrl, Some(ctx.tok.bg_card_hover), None);
    }
    let inner = r.inset(m.px(12), m.px(4));
    let sw_w = m.px(42);
    let sw_h = m.px(22);
    let (label_r, right_r) = inner.split_right(sw_w, m.px(12));
    draw_row_labels(ctx, label_r, title, subtitle);

    let pill_r = RectI::from_xywh(right_r.left, r.top + (r.h() - sw_h) / 2, sw_w, sw_h);
    let t = thumb_t.clamp(0.0, 1.0);
    let track_bg = mix(ctx.tok.bg_input, ctx.tok.accent, t);
    let track_border = if on { ctx.tok.accent } else { ctx.tok.border_strong };
    ctx.cv.round_box(pill_r, m.radius_pill, Some(track_bg), Some((track_border, 1.0 * m.scale)));

    let pad = 3.0 * m.scale;
    let rad = (sw_h as f32 * 0.5 - pad).max(4.0);
    let cx_off = pill_r.left as f32 + pad + rad;
    let cx_on = pill_r.right as f32 - pad - rad;
    let cx = cx_off + (cx_on - cx_off) * t;
    let cy = pill_r.top as f32 + sw_h as f32 * 0.5;
    let thumb_col = if t > 0.5 { ctx.tok.on_accent } else { ctx.tok.ink_secondary };
    ctx.cv.circle(cx, cy, rad, Some(thumb_col), None);

    if focused {
        ctx.cv.focus_ring(r, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

pub fn draw_segmented_row(
    ctx: &mut UiCtx<'_>,
    base_id: u32,
    r: RectI,
    title: &str,
    subtitle: &str,
    options: &[&str],
    selected: usize,
) {
    let m = ctx.tok.metrics;
    let inner = r.inset(m.px(12), m.px(4));
    let seg_total_w = (inner.w() * 52 / 100).clamp(m.px(150), m.px(340));
    let (label_r, right_r) = inner.split_right(seg_total_w, m.px(12));
    draw_row_labels(ctx, label_r, title, subtitle);

    if options.is_empty() {
        return;
    }
    let ch = m.ctrl_h.min(r.h() - m.px(6));
    let group_r = RectI::from_xywh(right_r.left, r.top + (r.h() - ch) / 2, right_r.w(), ch);
    ctx.cv.round_box(group_r, m.radius_ctrl, Some(ctx.tok.bg_input), Some((ctx.tok.border_subtle, 1.0)));

    let pad_group = group_r.inset(m.px(2), m.px(2));
    let cells = grid_cells(pad_group, options.len(), pad_group.h(), m.px(2), 0, options.len());
    for (idx, (&opt, &cell)) in options.iter().zip(cells.iter()).enumerate() {
        let id = base_id + idx as u32;
        let is_sel = idx == selected;
        let label = format!("{title}: {opt}");
        let focused = ctx.register(id, UiRole::Segment, label, cell, true, Some(is_sel));
        if is_sel {
            ctx.cv.round_box(cell, m.radius_ctrl - 1.0, Some(ctx.tok.accent), None);
        } else if ctx.is_hovered(id) {
            ctx.cv.round_box(cell, m.radius_ctrl - 1.0, Some(ctx.tok.bg_card_hover), None);
        }
        let fg = if is_sel { ctx.tok.on_accent } else { ctx.tok.ink_secondary };
        ctx.cv.text(opt, cell.inset(m.px(4), 0), m.font_caption, if is_sel { 650 } else { 500 }, fg, TextAlign::Center, false);
        if focused {
            ctx.cv.focus_ring(cell, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
        }
    }
}

pub fn draw_slider_row(
    ctx: &mut UiCtx<'_>,
    dec_id: u32,
    track_id: u32,
    inc_id: u32,
    r: RectI,
    title: &str,
    subtitle: &str,
    value_text: &str,
    norm: f32,
) -> RectI {
    let m = ctx.tok.metrics;
    let inner = r.inset(m.px(12), m.px(4));
    let ctrl_w = (inner.w() * 48 / 100).clamp(m.px(170), m.px(290));
    let (label_r, right_r) = inner.split_right(ctrl_w, m.px(12));
    draw_row_labels(ctx, label_r, title, subtitle);

    let mut row = FlexRow::new(right_r, m.px(6));
    let val_r = row.take_right(m.px(46));
    ctx.cv.text(value_text, val_r, m.font_caption, 650, ctx.tok.ink_primary, TextAlign::Right, false);

    let step_s = m.px(24);
    let raw_inc = row.take_right(step_s);
    let raw_dec = row.take_left(step_s);
    let track_r = row.remaining();

    let btn_y = r.top + (r.h() - step_s) / 2;
    let dec_r = RectI::from_xywh(raw_dec.left, btn_y, step_s, step_s);
    let inc_r = RectI::from_xywh(raw_inc.left, btn_y, step_s, step_s);

    draw_button(ctx, dec_id, dec_r, "-", ButtonKind::Secondary, true);
    draw_button(ctx, inc_id, inc_r, "+", ButtonKind::Secondary, true);

    let hit_track = RectI::from_xywh(track_r.left, btn_y, track_r.w(), step_s);
    let focused = ctx.register(track_id, UiRole::Slider, title, hit_track, true, None);

    let bar_h = m.px(6);
    let bar_y = r.top + (r.h() - bar_h) / 2;
    let bar_r = RectI::from_xywh(track_r.left, bar_y, track_r.w(), bar_h);
    ctx.cv.round_box(bar_r, m.radius_pill, Some(ctx.tok.bg_input), Some((ctx.tok.border_subtle, 1.0)));

    let t = norm.clamp(0.0, 1.0);
    let fill_w = ((bar_r.w() as f32) * t).round() as i32;
    if fill_w > 0 {
        let fill_r = RectI::from_xywh(bar_r.left, bar_r.top, fill_w, bar_h);
        ctx.cv.round_box(fill_r, m.radius_pill, Some(ctx.tok.accent), None);
    }
    let knob_x = bar_r.left as f32 + (bar_r.w() as f32) * t;
    let knob_y = bar_y as f32 + bar_h as f32 * 0.5;
    ctx.cv.circle(knob_x, knob_y, 7.0 * m.scale, Some(ctx.tok.accent), Some((ctx.tok.bg_card, 2.0 * m.scale)));

    if focused {
        ctx.cv.focus_ring(hit_track, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
    }
    hit_track
}

pub fn draw_button(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
) {
    let focused = ctx.register(id, UiRole::Button, label, r, enabled, None);
    let m = ctx.tok.metrics;
    let hovered = enabled && ctx.is_hovered(id);
    let pressed = enabled && ctx.is_pressed(id);

    let (mut bg, mut fg, border) = match kind {
        ButtonKind::Primary => (ctx.tok.accent, ctx.tok.on_accent, None),
        ButtonKind::Secondary => (ctx.tok.bg_input, ctx.tok.ink_primary, Some((ctx.tok.border_strong, 1.0))),
        ButtonKind::Subtle => (ctx.tok.bg_card, ctx.tok.ink_secondary, Some((ctx.tok.border_subtle, 1.0))),
        ButtonKind::Danger => (
            mix(ctx.tok.bg_card, ctx.tok.bad, 0.16),
            crate::tokens::ensure_contrast(ctx.tok.bad, ctx.tok.bg_card, 4.6),
            Some((ctx.tok.bad, 1.0)),
        ),
        ButtonKind::ConfirmArmed => (ctx.tok.bad, crate::tokens::ensure_contrast(0x00FF_FFFF, ctx.tok.bad, 4.6), None),
    };
    if !enabled {
        bg = mix(bg, ctx.tok.bg_card, 0.55);
        fg = ctx.tok.ink_secondary;
    } else if pressed {
        bg = mix(bg, 0x0000_0000, 0.18);
    } else if hovered {
        bg = mix(bg, 0x00FF_FFFF, if ctx.tok.is_light { 0.08 } else { 0.12 });
    }

    ctx.cv.round_box(r, m.radius_ctrl, Some(bg), border);
    ctx.cv.text(label, r.inset(m.px(8), 0), m.font_caption, 600, fg, TextAlign::Center, false);

    if focused {
        ctx.cv.focus_ring(r, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

pub fn draw_preset_card(
    ctx: &mut UiCtx<'_>,
    id: u32,
    r: RectI,
    title: &str,
    subtitle: &str,
    preview_bg: u32,
    preview_accent: u32,
    floating_preview: bool,
    active: bool,
) {
    let focused = ctx.register(id, UiRole::CardOption, title, r, true, Some(active));
    let m = ctx.tok.metrics;
    let fill = if active {
        ctx.tok.bg_card_active
    } else if ctx.is_hovered(id) {
        ctx.tok.bg_card_hover
    } else {
        ctx.tok.bg_card
    };
    let border = if active {
        (ctx.tok.accent, 1.8 * m.scale)
    } else if ctx.is_hovered(id) {
        (ctx.tok.border_strong, 1.0 * m.scale)
    } else {
        (ctx.tok.border_subtle, 1.0 * m.scale)
    };
    ctx.cv.round_box(r, m.radius_card, Some(fill), Some(border));

    let inner = r.inset(m.px(10), m.px(8));
    let (mini_r, text_r) = inner.split_top(m.px(26), m.px(6));
    ctx.cv.round_box(mini_r, m.px(6) as f32, Some(ctx.tok.bg_stage), None);
    let pad_x = if floating_preview { m.px(14) } else { m.px(3) };
    let bar_r = RectI::new(mini_r.left + pad_x, mini_r.bottom - m.px(11), mini_r.right - pad_x, mini_r.bottom - m.px(2));
    ctx.cv.round_box(bar_r, m.px(4) as f32, Some(preview_bg), None);
    let dot_r = RectI::from_xywh(bar_r.left + m.px(5), bar_r.top + m.px(2), m.px(12), bar_r.h() - m.px(4));
    ctx.cv.round_box(dot_r, m.radius_pill, Some(preview_accent), None);

    let (t_r, s_r) = text_r.split_top(m.px(18), m.px(2));
    ctx.cv.text(title, t_r, m.font_body, 650, ctx.tok.ink_primary, TextAlign::Left, false);
    ctx.cv.text(subtitle, s_r, m.font_caption, 400, ctx.tok.ink_secondary, TextAlign::Left, false);

    if focused {
        ctx.cv.focus_ring(r, m.radius_card, ctx.tok.focus_ring, m.focus_ring_w);
    }
}

/// Visual Day & Night Theme Pair Picker for 3-Mode AutoDark.
pub fn draw_day_night_pair_row(
    ctx: &mut UiCtx<'_>,
    day_id: u32,
    night_id: u32,
    r: RectI,
    day_header: &str,
    day_theme: &str,
    day_bg: u32,
    day_accent: u32,
    night_header: &str,
    night_theme: &str,
    night_bg: u32,
    night_accent: u32,
    live_badge: &str,
    active_is_night: bool,
) {
    let m = ctx.tok.metrics;
    let slots = grid_cells(r, 2, r.h(), m.px(10), 0, 2);
    let specs = [
        (day_id, '\u{E706}', day_header, day_theme, day_bg, day_accent, !active_is_night),
        (night_id, '\u{E708}', night_header, night_theme, night_bg, night_accent, active_is_night),
    ];
    for (&slot_r, (id, glyph, hdr, name, sbg, sacc, is_live)) in slots.iter().zip(specs) {
        let focused = ctx.register(id, UiRole::CardOption, format!("{hdr}: {name}"), slot_r, true, Some(is_live));
        let fill = if ctx.is_hovered(id) { ctx.tok.bg_card_hover } else { ctx.tok.bg_input };
        let border = if is_live { (ctx.tok.accent, 1.5 * m.scale) } else { (ctx.tok.border_subtle, 1.0 * m.scale) };
        ctx.cv.round_box(slot_r, m.radius_ctrl, Some(fill), Some(border));

        let inner = slot_r.inset(m.px(10), m.px(8));
        let (top_r, bot_r) = inner.split_top(m.px(20), m.px(6));
        let mut hdr_row = FlexRow::new(top_r, m.px(4));
        let gr = hdr_row.take_left(m.px(18));
        ctx.cv.glyph(glyph, gr, m.font_body, ctx.tok.accent);
        if is_live {
            let (lw, _) = ctx.cv.measure(live_badge, m.font_caption, 650, 0, false);
            let lr = hdr_row.take_right(lw + m.px(12));
            ctx.cv.round_box(lr, m.radius_pill, Some(ctx.tok.accent_soft), None);
            ctx.cv.text(live_badge, lr, m.font_caption, 650, ctx.tok.ink_primary, TextAlign::Center, false);
        }
        ctx.cv.text(hdr, hdr_row.remaining(), m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);

        let (sw_r, nm_r) = bot_r.split_left(m.px(32), m.px(8));
        ctx.cv.round_box(sw_r, m.px(5) as f32, Some(sbg), Some((sacc, 1.4 * m.scale)));
        ctx.cv.text(name, nm_r, m.font_body, 650, ctx.tok.ink_primary, TextAlign::Left, false);

        if focused {
            ctx.cv.focus_ring(slot_r, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
        }
    }
}

/// Visual 3-State System Tray Icon Manager Row (`Bar` / `Overflow` / `Hidden`).
pub fn draw_tray_rule_row(
    ctx: &mut UiCtx<'_>,
    base_id: u32,
    r: RectI,
    app_title: &str,
    exe_name: &str,
    selected_slot: usize,
    slot_labels: [&str; 3],
) {
    draw_segmented_row(ctx, base_id, r, app_title, exe_name, &slot_labels, selected_slot.min(2));
}

/// Inline Visual Keyboard Shortcut Recorder Row (zero external editor popups).
pub fn draw_hotkey_recorder_row(
    ctx: &mut UiCtx<'_>,
    record_id: u32,
    clear_id: u32,
    r: RectI,
    action_title: &str,
    binding_label: &str,
    recording: bool,
    conflict: Option<&str>,
    clear_label: &str,
) {
    let m = ctx.tok.metrics;
    let inner = r.inset(m.px(12), m.px(4));
    let right_w = m.px(230).min(inner.w() * 56 / 100);
    let (label_r, right_r) = inner.split_right(right_w, m.px(10));
    let subtitle = conflict.unwrap_or("");
    if conflict.is_some() {
        let mid = label_r.top + (label_r.h() * 54) / 100;
        ctx.cv.text(action_title, RectI::new(label_r.left, label_r.top, label_r.right, mid), m.font_body, 550, ctx.tok.ink_primary, TextAlign::Left, false);
        ctx.cv.text(subtitle, RectI::new(label_r.left, mid, label_r.right, label_r.bottom), m.font_caption, 600, ctx.tok.warn, TextAlign::Left, false);
    } else {
        draw_row_labels(ctx, label_r, action_title, "");
    }

    let ch = m.ctrl_h.min(r.h() - m.px(6));
    let cy = r.top + (r.h() - ch) / 2;
    let mut row = FlexRow::new(RectI::from_xywh(right_r.left, cy, right_r.w(), ch), m.px(6));
    let clr_r = row.take_right(m.px(56));
    let rec_r = row.remaining();

    let focused = ctx.register(record_id, UiRole::HotkeyRecorder, action_title, rec_r, true, Some(recording));
    let rec_bg = if recording { ctx.tok.accent_soft } else { ctx.tok.bg_input };
    let rec_border = if recording {
        (ctx.tok.accent, 1.8 * m.scale)
    } else if conflict.is_some() {
        (ctx.tok.warn, 1.4 * m.scale)
    } else {
        (ctx.tok.border_strong, 1.0 * m.scale)
    };
    ctx.cv.round_box(rec_r, m.radius_ctrl, Some(rec_bg), Some(rec_border));
    ctx.cv.text(
        binding_label,
        rec_r.inset(m.px(8), 0),
        m.font_caption,
        650,
        if recording { ctx.tok.accent } else { ctx.tok.ink_primary },
        TextAlign::Center,
        false,
    );
    if focused {
        ctx.cv.focus_ring(rec_r, m.radius_ctrl, ctx.tok.focus_ring, m.focus_ring_w);
    }

    draw_button(ctx, clear_id, clr_r, clear_label, ButtonKind::Subtle, true);
}

pub fn draw_scrollbar(cv: &mut D2dCanvas, tok: &Tokens, track: RectI, sv: ScrollViewport) {
    if sv.content_h <= sv.view_h || track.is_empty() {
        return;
    }
    let m = tok.metrics;
    let ratio = sv.view_h as f32 / sv.content_h as f32;
    let thumb_h = ((track.h() as f32 * ratio).round() as i32).max(m.px(28)).min(track.h());
    let max_off = sv.max_offset().max(1);
    let travel = (track.h() - thumb_h).max(0);
    let thumb_y = track.top + ((sv.offset as i64 * travel as i64) / max_off as i64) as i32;
    let thumb_r = RectI::from_xywh(track.left, thumb_y, track.w(), thumb_h);
    cv.round_box(thumb_r, m.radius_pill, Some(tok.border_strong), None);
}
