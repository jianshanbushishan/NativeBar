//! 3-Tier Semantic Design Tokens (`Foundation -> Semantic -> Component Metrics`) with WCAG 2.2
//! contrast math and automatic High Contrast overrides across all NativeBar surfaces.

use nativebar_common::style::{self, ALL, PALS, Pal, Style, mix, rgb};

/// Spatial & typographic metrics scaled to the active monitor DPI and user font percentage (`85..=125`).
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub scale: f32,
    pub font_scale: f32,
    pub radius_window: f32,
    pub radius_card: f32,
    pub radius_ctrl: f32,
    pub radius_pill: f32,
    pub pad_outer: i32,
    pub pad_card: i32,
    pub gap_section: i32,
    pub gap_row: i32,
    pub row_min_h: i32,
    pub ctrl_h: i32,
    pub focus_ring_w: f32,
    pub font_title: i32,
    pub font_section: i32,
    pub font_body: i32,
    pub font_caption: i32,
}

impl Metrics {
    pub fn new(dpi_scale: f32, font_pct: u32, square_corners: bool, high_contrast: bool) -> Self {
        let s = dpi_scale.clamp(0.75, 4.0);
        let fs = (if font_pct == 0 { 100 } else { font_pct.clamp(85, 125) }) as f32 / 100.0;
        let px = |logical: i32| ((logical as f32) * s).round() as i32;
        let fpx = |logical: i32| ((logical as f32) * s * fs).round().max(10.0) as i32;
        let r = |logical: f32| if square_corners { 2.0 * s } else { logical * s };
        Self {
            scale: s,
            font_scale: fs,
            radius_window: r(14.0),
            radius_card: r(12.0),
            radius_ctrl: r(8.0),
            radius_pill: if square_corners { 4.0 * s } else { 999.0 },
            pad_outer: px(16),
            pad_card: px(14),
            gap_section: px(12),
            gap_row: px(8),
            row_min_h: px(42).max(fpx(36)),
            ctrl_h: px(32).max(fpx(28)),
            focus_ring_w: if high_contrast { 3.0 * s } else { 2.0 * s },
            font_title: fpx(18),
            font_section: fpx(14),
            font_body: fpx(13),
            font_caption: fpx(12),
        }
    }

    pub fn px(self, logical: i32) -> i32 {
        ((logical as f32) * self.scale).round() as i32
    }
}

/// Semantic COLORREF (`0x00BBGGRR`) tokens consumed by `D2dCanvas` and `widgets`.
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub style: Style,
    pub is_light: bool,
    pub high_contrast: bool,
    pub bg_window: u32,
    pub bg_sidebar: u32,
    pub bg_stage: u32,
    pub bg_card: u32,
    pub bg_card_hover: u32,
    pub bg_card_active: u32,
    pub bg_input: u32,
    pub border_subtle: u32,
    pub border_strong: u32,
    pub focus_ring: u32,
    pub ink_primary: u32,
    pub ink_secondary: u32,
    pub accent: u32,
    pub accent_soft: u32,
    pub on_accent: u32,
    pub good: u32,
    pub warn: u32,
    pub bad: u32,
    pub metrics: Metrics,
}

impl Tokens {
    pub fn active(dpi_scale: f32, font_pct: u32) -> Self {
        let st = style::style();
        let hc = style::high_contrast();
        let pal = *style::pal();
        Self::from_palette(st, pal, hc, st.square(), dpi_scale, font_pct)
    }

    pub fn for_style(st: Style, high_contrast: bool, dpi_scale: f32, font_pct: u32) -> Self {
        let idx = ALL.iter().position(|&x| x == st).unwrap_or(0);
        Self::from_palette(st, PALS[idx], high_contrast, st.square(), dpi_scale, font_pct)
    }

    pub fn from_palette(
        st: Style,
        p: Pal,
        high_contrast: bool,
        square: bool,
        dpi_scale: f32,
        font_pct: u32,
    ) -> Self {
        let metrics = Metrics::new(dpi_scale, font_pct, square, high_contrast);
        if high_contrast {
            let yellow = rgb(250, 204, 21);
            let cyan = rgb(56, 189, 248);
            return Self {
                style: st,
                is_light: false,
                high_contrast: true,
                bg_window: rgb(0, 0, 0),
                bg_sidebar: rgb(8, 8, 10),
                bg_stage: rgb(14, 14, 18),
                bg_card: rgb(12, 12, 14),
                bg_card_hover: rgb(28, 28, 34),
                bg_card_active: rgb(42, 42, 52),
                bg_input: rgb(0, 0, 0),
                border_subtle: yellow,
                border_strong: rgb(255, 255, 255),
                focus_ring: yellow,
                ink_primary: rgb(255, 255, 255),
                ink_secondary: rgb(226, 232, 240),
                accent: cyan,
                accent_soft: rgb(18, 54, 76),
                on_accent: rgb(0, 0, 0),
                good: rgb(74, 222, 128),
                warn: yellow,
                bad: rgb(255, 99, 99),
                metrics,
            };
        }

        let is_light = is_light_color(p.bg);
        let bg_window = p.bg;
        let bg_sidebar = if is_light { mix(p.bg, rgb(215, 222, 232), 0.35) } else { mix(p.bg, rgb(0, 0, 0), 0.22) };
        let bg_card = if is_light { rgb(255, 255, 255) } else { mix(p.bg, p.text, 0.06) };
        let bg_stage = if is_light { mix(bg_card, rgb(219, 234, 254), 0.35) } else { mix(p.bg, rgb(14, 22, 38), 0.55) };
        let bg_card_hover = if is_light { mix(bg_card, p.text, 0.05) } else { mix(bg_card, p.text, 0.06) };
        let bg_card_active = if is_light { mix(bg_card, p.accent, 0.14) } else { mix(bg_card, p.accent, 0.20) };
        let bg_input = if is_light { mix(p.bg, rgb(255, 255, 255), 0.6) } else { mix(p.bg, rgb(0, 0, 0), 0.35) };
        let border_subtle = if is_light { mix(bg_card, p.text, 0.13) } else { mix(bg_card, p.text, 0.12) };
        let border_strong = if is_light { mix(bg_card, p.text, 0.26) } else { mix(bg_card, p.text, 0.24) };

        let ink_primary = ensure_contrast(p.text, bg_card, 7.0);
        let ink_secondary = ensure_contrast(p.dim, bg_card, 4.6);
        let accent = p.accent;
        let on_accent = if contrast_ratio(rgb(12, 16, 24), accent) >= contrast_ratio(rgb(255, 255, 255), accent) {
            rgb(12, 16, 24)
        } else {
            rgb(255, 255, 255)
        };

        Self {
            style: st,
            is_light,
            high_contrast: false,
            bg_window,
            bg_sidebar,
            bg_stage,
            bg_card,
            bg_card_hover,
            bg_card_active,
            bg_input,
            border_subtle,
            border_strong,
            focus_ring: ensure_contrast(accent, bg_window, 3.2),
            ink_primary,
            ink_secondary,
            accent,
            accent_soft: mix(bg_card, accent, if is_light { 0.14 } else { 0.22 }),
            on_accent,
            good: if is_light { rgb(22, 163, 74) } else { style::GOOD },
            warn: if is_light { rgb(180, 83, 9) } else { style::WARN },
            bad: if is_light { rgb(220, 38, 38) } else { style::BAD },
            metrics,
        }
    }
}

pub fn is_light_color(c: u32) -> bool {
    relative_luminance(c) > 0.36
}

/// WCAG 2.2 relative luminance (`0.0..=1.0`) for a Win32 `COLORREF` (`0x00BBGGRR`).
pub fn relative_luminance(c: u32) -> f32 {
    let lin = |byte: u32| -> f32 {
        let s = (byte & 0xFF) as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c) + 0.7152 * lin(c >> 8) + 0.0722 * lin(c >> 16)
}

/// WCAG 2.2 contrast ratio (`1.0..=21.0`).
pub fn contrast_ratio(a: u32, b: u32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Nudges `fg` toward black or white until `contrast_ratio(fg, bg) >= min_ratio`.
pub fn ensure_contrast(fg: u32, bg: u32, min_ratio: f32) -> u32 {
    if contrast_ratio(fg, bg) >= min_ratio {
        return fg;
    }
    let target = if is_light_color(bg) { rgb(10, 12, 16) } else { rgb(250, 252, 255) };
    for step in 1..=10 {
        let candidate = mix(fg, target, step as f32 / 10.0);
        if contrast_ratio(candidate, bg) >= min_ratio {
            return candidate;
        }
    }
    target
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_style_and_high_contrast_meets_wcag_aa_and_aaa() {
        for st in ALL {
            for hc in [false, true] {
                let tok = Tokens::for_style(st, hc, 1.25, 100);
                let primary_cr = contrast_ratio(tok.ink_primary, tok.bg_card);
                let secondary_cr = contrast_ratio(tok.ink_secondary, tok.bg_card);
                let accent_cr = contrast_ratio(tok.on_accent, tok.accent);
                assert!(primary_cr >= 7.0, "{st:?} hc={hc} primary contrast {primary_cr}");
                assert!(secondary_cr >= 4.5, "{st:?} hc={hc} secondary contrast {secondary_cr}");
                assert!(accent_cr >= 4.5, "{st:?} hc={hc} on_accent contrast {accent_cr}");
            }
        }
    }

    #[test]
    fn every_mymusic_color_preset_meets_wcag_aa_and_aaa() {
        for preset in style::COLOR_PRESETS {
            let p = Pal {
                bg: preset.top,
                line: preset.rail,
                hover: preset.hover,
                active: preset.light,
                accent: preset.accent,
                text: preset.ink,
                dim: preset.sec,
            };
            let tok = Tokens::from_palette(preset.style(), p, false, false, 1.25, 100);
            assert_eq!(tok.is_light, !preset.dark, "polarity mismatch for {}", preset.id);
            let primary_cr = contrast_ratio(tok.ink_primary, tok.bg_card);
            let secondary_cr = contrast_ratio(tok.ink_secondary, tok.bg_card);
            let accent_cr = contrast_ratio(tok.on_accent, tok.accent);
            assert!(primary_cr >= 7.0, "{} primary contrast {primary_cr}", preset.id);
            assert!(secondary_cr >= 4.5, "{} secondary contrast {secondary_cr}", preset.id);
            assert!(accent_cr >= 4.5, "{} on_accent contrast {accent_cr}", preset.id);
        }
    }
}
