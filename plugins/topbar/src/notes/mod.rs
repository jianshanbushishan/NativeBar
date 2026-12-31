//! Resident taskbar Sticky Notes & floating desktop sticky notes subsystem.
//! Replaces the old Start Menu Scratchpad card with a dual-mode Sticky Notes
//! experience whose 12 paper colors stay 1:1 with `winrust_common::style::COLOR_PRESETS`.

use winrust_common::{profile::bar_options::Opt, style::{self, COLOR_PRESETS, ColorPreset, mix, rgb}};

use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::{DT_WORDBREAK, DT_NOPREFIX}};

mod desktop;
mod store;

pub(crate) use desktop::{
    close_all as close_all_desktop, flush_deferred_sync,
    init as init_desktop, refresh_opacity, retheme as retheme_desktop, sync as sync_desktop,
};
pub(crate) use store::{
    can_edit, create, delete, desktop_visible, failed, flush_ready, get, undo_remaining, init_preview, list,
    pinned_count, preload, retry, set_color, set_pinned, status,
    toggle_check_item, toggle_checklist, toggle_desktop_visible, undo_delete, update_text,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotesPos {
    Left,
    TrayRight,
    ClockLeft,
    Hidden,
}

impl NotesPos {
    pub(crate) fn from_opt(v: u32) -> Self {
        match v {
            0 => Self::Left,
            1 => Self::TrayRight,
            2 => Self::ClockLeft,
            _ => Self::Hidden,
        }
    }
}

pub(crate) fn bar_pos() -> NotesPos {
    NotesPos::from_opt(crate::opt(Opt::NotesPos))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StickyNote {
    pub(crate) id: u64,
    pub(crate) title: String,
    pub(crate) content: String,
    /// Index into `winrust_common::style::COLOR_PRESETS` (0..12).
    pub(crate) color: u8,
    pub(crate) pinned: bool,
    pub(crate) always_on_top: bool,
    pub(crate) folded: bool,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) updated_at: String,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NotePalette {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) dark: bool,
    pub(crate) bg_top: u32,
    pub(crate) bg_bot: u32,
    pub(crate) head_bg: u32,
    pub(crate) accent: u32,
    pub(crate) on_accent: u32,
    pub(crate) ink: u32,
    pub(crate) sec: u32,
    pub(crate) border: u32,
}

pub(crate) fn preset(color: u8) -> &'static ColorPreset {
    &COLOR_PRESETS[(color as usize) % COLOR_PRESETS.len()]
}

pub(crate) fn default_color_index() -> u8 {
    if let Some(idx) = style::match_preset(style::style(), style::custom_colors()) {
        return idx as u8;
    }
    if style::style().light() { 6 } else { 11 } // amber (light) / graphite (dark)
}

pub(crate) fn note_palette(color: u8) -> NotePalette {
    let p = preset(color);
    let head_bg = if p.dark { p.light } else { mix(p.top, p.light, 0.72) };
    let border = if p.dark { mix(p.top, rgb(255, 255, 255), 0.14) } else { p.rail };
    let on_accent = if p.dark { p.paper } else { rgb(255, 255, 255) };
    NotePalette {
        dark: p.dark,
        bg_top: p.top,
        bg_bot: p.bottom,
        head_bg,
        accent: p.accent,
        on_accent,
        ink: p.ink,
        sec: p.sec,
        border,
    }
}

pub(crate) fn length_error() -> &'static str {
    t!("Лимит", "Too long", zh: "内容过长", tw: "內容過長")
}

pub(crate) enum Paste {
    Text(String),
    TooLong,
}

/// Each scalar, including a normalized CRLF, occupies at most two UTF-16
/// units. One extra unit distinguishes a full note from a longer clipboard.
fn bounded_paste(read: impl FnOnce(usize) -> Option<String>) -> Option<Paste> {
    let raw = read(2 * store::MAX_CONTENT_CHARS + 1)?;
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    Some(if text.chars().nth(store::MAX_CONTENT_CHARS).is_some() {
        Paste::TooLong
    } else {
        Paste::Text(text)
    })
}

pub(crate) fn read_paste(hw: windows_sys::Win32::Foundation::HWND) -> Option<Paste> {
    bounded_paste(|limit| unsafe { crate::shared::get_clip_text_capped(hw, limit) })
}

/// Physical pixels throughout. The same text, font and width drive the wheel limit,
/// end caret and IME window. The editors store scroll offsets in logical units.
pub(crate) struct PlainMetrics {
    pub(crate) height: i32,
    pub(crate) x: i32,
    pub(crate) y: i32,
    line_h: i32,
}

pub(crate) const BODY_FLAGS: u32 = DT_WORDBREAK | DT_NOPREFIX;

impl PlainMetrics {
    pub(crate) fn measure(text: &str, width: i32, font_px: i32) -> Self {
        let width = width.max(1);
        let layout = winrust_common::dwrite::canvas_layout(
            text, style::ui_face(), font_px, 400, BODY_FLAGS, width, 1_000_000,
        );
        if let Some(layout) = layout {
            let mut m = Default::default();
            let mut hit = Default::default();
            let (mut x, mut y) = (0.0, 0.0);
            let end = text.encode_utf16().count() as u32;
            if unsafe { layout.GetMetrics(&mut m) }.is_ok()
                && unsafe { layout.HitTestTextPosition(end, false, &mut x, &mut y, &mut hit) }.is_ok()
            {
                let line_h = (hit.height.ceil() as i32).max(font_px);
                let y = y.floor() as i32;
                return Self {
                    height: (m.height.ceil() as i32).max(y + line_h),
                    x: (x.round() as i32).clamp(0, width - 1), y, line_h,
                };
            }
        }
        // Match the renderer's DrawTextW fallback on systems without DirectWrite.
        let line_h = font_px * 3 / 2;
        let mut rect = RECT { right: width, ..Default::default() };
        unsafe {
            use windows_sys::Win32::Graphics::Gdi::*;
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if !dc.is_null() {
                let font = CreateFontW(-font_px, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, crate::wide(style::ui_face()).as_ptr());
                let old = SelectObject(dc, font);
                DrawTextW(dc, crate::wide(text).as_ptr(), -1, &mut rect, BODY_FLAGS | DT_CALCRECT);
                SelectObject(dc, old);
                DeleteObject(font);
                DeleteDC(dc);
            }
        }
        let height = rect.bottom.max(line_h);
        Self { height, x: 0, y: height - line_h, line_h }
    }

    pub(crate) fn max_scroll(&self, view_px: i32, scale: f32) -> i32 {
        ((self.height - view_px).max(0) as f32 / scale.max(0.5)).ceil() as i32
    }

    pub(crate) fn caret(&self, pad: RECT, clip: RECT, thickness: i32) -> Option<RECT> {
        let left = (pad.left + self.x).min(pad.right - thickness);
        let top = (pad.top + self.y).max(clip.top);
        let bottom = (pad.top + self.y + self.line_h).min(clip.bottom);
        (bottom > top).then_some(RECT { left, top, right: left + thickness, bottom })
    }
}

/// Returns `true` when every non-empty line uses checklist syntax (`- [ ] ` or `- [x] `).
pub(crate) fn is_checklist(content: &str) -> bool {
    let mut saw = false;
    for line in content.lines() {
        if line.trim().is_empty() { continue; }
        saw = true;
        if parse_check_line(line).is_none() {
            return false;
        }
    }
    saw
}

fn parse_check_line(line: &str) -> Option<(bool, &str)> {
    let s = line.trim_start();
    let rest = s.strip_prefix("- [")?;
    let (checked, after) = if let Some(r) = rest.strip_prefix(" ]") {
        (false, r)
    } else {
        let r = rest.strip_prefix("x]").or_else(|| rest.strip_prefix("X]"))?;
        (true, r)
    };
    Some((checked, after.strip_prefix(' ').unwrap_or(after)))
}

pub(crate) fn parse_checklist(content: &str) -> Vec<(bool, String)> {
    if content.is_empty() {
        return vec![(false, String::new())];
    }
    content.split('\n').map(|line| {
        if let Some((done, txt)) = parse_check_line(line) {
            (done, txt.to_string())
        } else {
            (false, line.to_string())
        }
    }).collect()
}

pub(crate) fn serialize_checklist(items: &[(bool, String)]) -> String {
    items.iter()
        .map(|(done, txt)| format!("- [{}] {txt}", if *done { 'x' } else { ' ' }))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn toggle_checklist_mode(content: &str) -> String {
    if is_checklist(content) {
        parse_checklist(content).into_iter().map(|(_, t)| t).collect::<Vec<_>>().join("\n")
    } else if content.is_empty() {
        "- [ ] ".into()
    } else {
        let items: Vec<(bool, String)> = content.split('\n')
            .map(|l| match parse_check_line(l) {
                Some((d, t)) => (d, t.to_string()),
                None => (false, l.to_string()),
            })
            .collect();
        serialize_checklist(&items)
    }
}

pub(crate) fn note_summary(note: &StickyNote) -> (String, Option<(usize, usize)>) {
    if is_checklist(&note.content) {
        let items = parse_checklist(&note.content);
        let total = items.len();
        let done = items.iter().filter(|(d, _)| *d).count();
        let preview = items.iter()
            .find(|(d, t)| !*d && !t.trim().is_empty())
            .or_else(|| items.iter().find(|(_, t)| !t.trim().is_empty()))
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        return (preview, Some((done, total)));
    }
    let preview = note.content.lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .to_string();
    (preview, None)
}

pub(crate) fn full_copy_text(note: &StickyNote) -> String {
    if note.title.trim().is_empty() {
        note.content.clone()
    } else if note.content.is_empty() {
        note.title.clone()
    } else {
        format!("{}\n{}", note.title, note.content)
    }
}

pub(crate) fn format_updated_now() -> String {
    let t = unsafe { crate::display_now() };
    format!("{:02}-{:02} {:02}:{:02}", t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// Called on the UI thread when async initial load finishes.
pub(crate) unsafe fn on_loaded() {
    sync_desktop();
    crate::fly::notes_changed();
}

#[cfg(test)]
pub(crate) fn sample_note(content: &str) -> StickyNote {
    StickyNote {
        id: 999, title: "Title".into(), content: content.into(), color: 0,
        pinned: true, always_on_top: false, folded: false,
        x: 100, y: 100, w: 264, h: 204, updated_at: "12-30 23:55".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_reads_whole_surrogate_pairs_and_crlf_or_rejects_all() {
        let paste = |text: &str| bounded_paste(|cap| {
            Some(String::from_utf16_lossy(&text.encode_utf16().take(cap).collect::<Vec<_>>()))
        }).unwrap();
        for text in ["a".repeat(3000), "字".repeat(4000), "📝".repeat(4000), "📝\r\n".repeat(2000)] {
            let Paste::Text(got) = paste(&text) else { panic!("valid paste rejected") };
            assert_eq!(got, text.replace("\r\n", "\n"));
        }
        for text in ["a".repeat(5000), "📝".repeat(4001), "\r\n".repeat(4001)] {
            assert!(matches!(paste(&text), Paste::TooLong));
        }
        assert!(bounded_paste(|_| None).is_none());
    }

    #[test]
    fn checklist_helpers_round_trip_and_toggle() {
        let plain = "买牛奶\n写周报";
        assert!(!is_checklist(plain));
        let cl = toggle_checklist_mode(plain);
        assert!(is_checklist(&cl));
        assert_eq!(cl, "- [ ] 买牛奶\n- [ ] 写周报");
        let mut items = parse_checklist(&cl);
        items[0].0 = true;
        let saved = serialize_checklist(&items);
        assert_eq!(saved, "- [x] 买牛奶\n- [ ] 写周报");
        let note = StickyNote {
            id: 1, title: "清单".into(), content: saved.clone(), color: 0,
            pinned: false, always_on_top: false, folded: false,
            x: 0, y: 0, w: 264, h: 204, updated_at: "12-30 23:00".into(),
        };
        assert_eq!(note_summary(&note), ("写周报".into(), Some((1, 2))));
        assert_eq!(toggle_checklist_mode(&saved), plain);
    }

    #[test]
    fn plain_metrics_track_wrapping_and_trailing_newlines() {
        let wrapped = PlainMetrics::measure("one two three four five six seven", 62, 13);
        let next = PlainMetrics::measure("one two three four five six seven\n", 62, 13);
        assert!(wrapped.y > 0 && wrapped.x > 0);
        assert!(next.y > wrapped.y && next.height > wrapped.height);
        assert_eq!(next.x, 0);
    }

    #[test]
    fn notes_pos_maps_all_four_studio_options() {
        assert_eq!(NotesPos::from_opt(0), NotesPos::Left);
        assert_eq!(NotesPos::from_opt(1), NotesPos::TrayRight);
        assert_eq!(NotesPos::from_opt(2), NotesPos::ClockLeft);
        assert_eq!(NotesPos::from_opt(3), NotesPos::Hidden);
        assert_eq!(NotesPos::from_opt(99), NotesPos::Hidden);
    }

    #[test]
    fn note_palette_matches_all_twelve_topbar_presets() {
        assert_eq!(COLOR_PRESETS.len(), 12);
        for (i, p) in COLOR_PRESETS.iter().enumerate() {
            let np = note_palette(i as u8);
            assert_eq!(np.accent, p.accent);
            assert_eq!(np.ink, p.ink);
            assert_eq!(np.dark, p.dark);
        }
    }
}
