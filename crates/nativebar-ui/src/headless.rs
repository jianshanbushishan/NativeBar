//! Headless offscreen 32-bpp DIB renderer, pure-Rust PNG encoder, and automated WCAG / layout
//! non-overlap auditor (inspired by `anomalyco/rune`'s headless visual verification, built on zero-bloat
//! Win32 GDI + software Direct2D).

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;

use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, HGDIOBJ, SelectObject,
};

use crate::canvas::D2dCanvas;
use crate::focus::FocusTree;
use crate::layout::RectI;
use crate::tokens::{Tokens, contrast_ratio};
use crate::widgets::UiCtx;

pub struct OffscreenFrame {
    pub width: i32,
    pub height: i32,
    /// Top-down BGRA pixel buffer (`width * height * 4` bytes).
    pub bgra: Vec<u8>,
    pub focus: FocusTree,
}

impl OffscreenFrame {
    /// Encodes the rendered frame as a standard 8-bit RGBA PNG byte stream (pure Rust, zero crates).
    pub fn to_png(&self) -> Vec<u8> {
        encode_bgra_png(self.width as u32, self.height as u32, &self.bgra)
    }

    pub fn non_bg_pixel_count(&self, bg_colorref: u32) -> usize {
        let r0 = (bg_colorref & 0xFF) as u8;
        let g0 = ((bg_colorref >> 8) & 0xFF) as u8;
        let b0 = ((bg_colorref >> 16) & 0xFF) as u8;
        self.bgra
            .chunks_exact(4)
            .filter(|px| (px[0], px[1], px[2]) != (b0, g0, r0))
            .count()
    }
}

#[derive(Debug, Default)]
pub struct SceneAudit {
    pub node_count: usize,
    pub non_bg_pixels: usize,
    pub violations: Vec<String>,
}

impl SceneAudit {
    pub fn is_ok(&self) -> bool {
        self.violations.is_empty()
    }
}

/// Renders `draw` into an offscreen 32-bpp DIB section without creating an OS window.
pub fn render_offscreen(
    tok: &Tokens,
    width: i32,
    height: i32,
    hover_id: Option<u32>,
    focus_init: Option<u32>,
    draw: impl FnOnce(&mut UiCtx<'_>),
) -> OffscreenFrame {
    let w = width.max(16);
    let h = height.max(16);
    let mut focus = FocusTree::new();
    if let Some(fid) = focus_init {
        focus.set_focus(Some(fid), true);
    }
    focus.begin_frame();

    let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        assert!(!dc.is_null(), "CreateCompatibleDC failed");

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut c_void = null_mut();
        let dib = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        assert!(!dib.is_null() && !bits.is_null(), "CreateDIBSection failed");

        let old = SelectObject(dc, dib as HGDIOBJ);
        let bounds = RectI::from_xywh(0, 0, w, h);
        let mut cv = D2dCanvas::new(dc, bounds);
        cv.fill_rect(bounds, tok.bg_window);

        {
            let mut ctx = UiCtx {
                cv: &mut cv,
                tok,
                focus: &mut focus,
                hover_id,
                pressed_id: None,
            };
            draw(&mut ctx);
        }

        GdiFlush();
        std::ptr::copy_nonoverlapping(bits as *const u8, bgra.as_mut_ptr(), bgra.len());

        SelectObject(dc, old);
        DeleteObject(dib as HGDIOBJ);
        DeleteDC(dc);
    }

    OffscreenFrame { width: w, height: h, bgra, focus }
}

/// Renders and audits a scene for non-blank Direct2D output, WCAG 2.2 AA/AAA contrast, minimum
/// interactive hit targets, in-bounds clipping, and zero sibling interactive overlap.
pub fn audit_scene(
    tok: &Tokens,
    width: i32,
    height: i32,
    draw: impl FnOnce(&mut UiCtx<'_>),
) -> (OffscreenFrame, SceneAudit) {
    let frame = render_offscreen(tok, width, height, None, None, draw);
    let mut violations = Vec::new();

    let non_bg = frame.non_bg_pixel_count(tok.bg_window);
    if non_bg < 100 {
        violations.push(format!("rendered scene looks blank (only {non_bg} non-background pixels)"));
    }

    let c_pri = contrast_ratio(tok.ink_primary, tok.bg_card);
    if c_pri < 7.0 {
        violations.push(format!("primary text contrast {c_pri:.2} < 7.0 (WCAG AAA)"));
    }
    let c_sec = contrast_ratio(tok.ink_secondary, tok.bg_card);
    if c_sec < 4.5 {
        violations.push(format!("secondary text contrast {c_sec:.2} < 4.5 (WCAG AA)"));
    }
    let c_acc = contrast_ratio(tok.on_accent, tok.accent);
    if c_acc < 4.5 {
        violations.push(format!("on_accent contrast {c_acc:.2} < 4.5 (WCAG AA)"));
    }

    let bounds = RectI::from_xywh(0, 0, frame.width, frame.height);
    let nodes = frame.focus.nodes();
    for n in nodes {
        if n.rect.w() < 16 || n.rect.h() < 16 {
            violations.push(format!("node #{} ({:?} '{}') hit box too small: {}x{}", n.id, n.role, n.label, n.rect.w(), n.rect.h()));
        }
        if n.rect.left < bounds.left || n.rect.top < bounds.top || n.rect.right > bounds.right || n.rect.bottom > bounds.bottom {
            violations.push(format!("node #{} ('{}') escapes viewport: {:?}", n.id, n.label, n.rect));
        }
    }
    for i in 0..nodes.len() {
        for j in (i + 1)..nodes.len() {
            if nodes[i].rect.intersects(nodes[j].rect) {
                violations.push(format!(
                    "interactive hitbox overlap between #{} ('{}' {:?}) and #{} ('{}' {:?})",
                    nodes[i].id, nodes[i].label, nodes[i].rect,
                    nodes[j].id, nodes[j].label, nodes[j].rect
                ));
            }
        }
    }

    let audit = SceneAudit {
        node_count: nodes.len(),
        non_bg_pixels: non_bg,
        violations,
    };
    (frame, audit)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in bytes {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

fn adler32(bytes: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &x in bytes {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn encode_bgra_png(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    let row_bytes = (width as usize) * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for y in 0..(height as usize) {
        raw.push(0); // Filter type 0 (None)
        let row = &bgra[y * row_bytes..(y + 1) * row_bytes];
        for px in row.chunks_exact(4) {
            raw.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }

    // Zlib stream wrapping uncompressed DEFLATE blocks (RFC 1950 / 1951).
    let mut z = Vec::with_capacity(raw.len() + 64);
    z.extend_from_slice(&[0x78, 0x01]);
    let chunks: Vec<&[u8]> = if raw.is_empty() { vec![&[][..]] } else { raw.chunks(65_535).collect() };
    for (i, blk) in chunks.iter().enumerate() {
        let last = u8::from(i + 1 == chunks.len());
        let len = blk.len() as u16;
        z.push(last);
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(blk);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(z.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &z);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

#[cfg(test)]
mod tests {
    use super::*;
    use nativebar_common::style::ALL;
    use crate::layout::FlexCol;
    use crate::widgets::{
        ButtonKind, StageZoneSpec, draw_button, draw_card_shell, draw_day_night_pair_row,
        draw_hotkey_recorder_row_ex, draw_live_bar_stage, draw_search_input, draw_segmented_row,
        draw_sidebar_tab_badge, draw_slider_row, draw_switch_row, draw_tray_row,
    };

    #[test]
    fn headless_studio_kit_passes_wcag_and_non_overlap_across_all_styles() {
        for st in ALL {
            for hc in [false, true] {
                let tok = Tokens::for_style(st, hc, 1.0, 100);
                let (frame, audit) = audit_scene(&tok, 920, 620, |ctx| {
                    let m = ctx.tok.metrics;
                    let root = ctx.cv.bounds().inset(m.pad_outer, m.pad_outer);
                    let (side_r, main_r) = root.split_left(m.px(190), m.px(16));

                    let mut nav = FlexCol::new(side_r, m.px(6));
                    draw_search_input(ctx, 1, Some(2), nav.next(m.px(34)), "auto", "Search...", false);
                    draw_sidebar_tab_badge(ctx, 10, nav.next(m.px(38)), '\u{E790}', "Appearance", true, None);
                    draw_sidebar_tab_badge(ctx, 11, nav.next(m.px(38)), '\u{E737}', "Layout & Dock", false, Some(("6", ctx.tok.ink_secondary)));

                    let mut col = FlexCol::new(main_r, m.px(10));
                    let zones = [
                        StageZoneSpec { id: 20, label: "Start", glyph: '\u{E71D}', weight: 2, highlighted: false },
                        StageZoneSpec { id: 21, label: "Apps", glyph: '\u{E737}', weight: 5, highlighted: true },
                        StageZoneSpec { id: 22, label: "Clock", glyph: '\u{E823}', weight: 2, highlighted: false },
                    ];
                    draw_live_bar_stage(
                        ctx,
                        col.next(m.px(74)),
                        "Interactive Live Bar Stage",
                        &zones,
                        false,
                        ctx.tok.bg_card,
                        ctx.tok.ink_primary,
                        ctx.tok.accent,
                    );

                    let card_r = col.next(m.px(380));
                    draw_card_shell(ctx, card_r, true);
                    let mut rows = FlexCol::new(card_r.inset(m.px(10), m.px(10)), m.px(8));
                    draw_segmented_row(
                        ctx,
                        100,
                        rows.next(m.px(44)),
                        "AutoDark Mode",
                        "Switch Day & Night palettes automatically",
                        &["Fixed", "Windows", "Schedule"],
                        2,
                    );
                    draw_day_night_pair_row(
                        ctx,
                        110,
                        111,
                        rows.next(m.px(68)),
                        "Day Theme",
                        "Win11 Light",
                        0x00F3_F3F3,
                        0x00C0_6700,
                        "Night Theme",
                        "Win11 Dark",
                        0x0020_2020,
                        0x00FF_CD60,
                        "LIVE",
                        true,
                    );
                    draw_switch_row(ctx, 120, rows.next(m.px(44)), "Sync Windows Apps & Shell", "Updates AppsUseLightTheme", true, 1.0);
                    draw_slider_row(ctx, 130, 131, 132, rows.next(m.px(44)), "Bar Opacity", "Translucent acrylic blur", "85%", 0.85);
                    draw_tray_row(ctx, 140, rows.next(m.px(44)), "Windows Security", "SecurityHealthSystray.exe", None, 1, ["Bar", "Drawer", "Hide"], true);
                    draw_hotkey_recorder_row_ex(ctx, 150, 151, 152, 153, rows.next(m.px(44)), "Toggle AutoDark", "Win + Shift + D", false, None, ["Reset", "Take", "Swap"], true);

                    let btn_row = col.next(m.px(34));
                    draw_button(ctx, 160, RectI::from_xywh(btn_row.left, btn_row.top, m.px(140), m.px(34)), "Export .nbprofile", ButtonKind::Primary, true);
                });

                assert!(audit.is_ok(), "style={st:?} hc={hc} violations: {:?}", audit.violations);
                assert!(audit.node_count >= 16);
                let png = frame.to_png();
                assert!(png.starts_with(b"\x89PNG\r\n\x1a\n") && png.len() > 1000);
            }
        }
    }
}
