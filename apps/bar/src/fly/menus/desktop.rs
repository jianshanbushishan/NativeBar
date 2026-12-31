//! Match Explorer's desktop menu without changing the style of other flyouts.
use super::{BarMenuItem, *};
use nativebar_common::style::{ALL, OwnStyle, PALS, Pal};

thread_local! { pub(super) static LOOK: Cell<Option<Look>> = const { Cell::new(None) }; }

#[derive(Clone, Copy)]
pub(in crate::fly) struct Look {
    style: Style,
    colors: Pal,
    highlight_ink: u32,
    glyphs: [&'static str; BarMenuItem::ALL.len()],
}

pub(in crate::fly) fn current(k: Kind) -> Option<Look> {
    if k == Kind::Menu { LOOK.get() } else { None }
}

fn glyph(item: BarMenuItem) -> &'static str {
    use BarMenuItem::*;
    match item {
        ShowDesktop => "\u{E7F4}",
        TaskMgr => "\u{E9D9}",
        Lock => "\u{E72E}",
        BarSettings => "\u{E9E9}",
        WinSettings => "\u{E713}",
        Personalization => "\u{E771}",
        Hardware => "\u{E88E}",
        CloseBar => "\u{E711}",
    }
}

impl Look {
    pub(super) fn load(ids: &[BarMenuItem]) -> Self {
        let file = crate::appdata_file(r"NativeBar\folder-style.txt");
        // An elevated bar reads this user preference only as a short style name.
        use std::io::Read;
        let mut saved = String::new();
        if let Ok(f) = std::fs::File::open(file) { let _ = f.take(64).read_to_string(&mut saved); }
        let own = if std::env::var_os("NATIVEBAR_STYLE").is_some() { OwnStyle::Bar } else { OwnStyle::parse(&saved) };
        let bar = *pal();
        let (style, colors) = match own {
            OwnStyle::Bar => (style(), bar),
            _ => {
                let selected = match own {
                    OwnStyle::Fixed(s) => s,
                    _ if nativebar_common::autodark::windows_apps_use_light() => Style::Win11Light,
                    _ => Style::Win11Dark,
                };
                let i = ALL.iter().position(|&s| s == selected).unwrap_or(0);
                (selected, PALS[i])
            }
        };
        Self::new(style, colors, bar.accent, ids)
    }

    fn new(style: Style, mut colors: Pal, bar_accent: u32, ids: &[BarMenuItem]) -> Self {
        let (accent, highlight_ink) = menu_highlight(bar_accent, colors.bg);
        colors.accent = accent;
        let mut glyphs = [""; BarMenuItem::ALL.len()];
        for (slot, id) in glyphs.iter_mut().zip(ids) { *slot = glyph(*id); }
        Self { style, colors, highlight_ink, glyphs }
    }

    pub(in crate::fly) fn diameter(self, dip: i32) -> i32 {
        if self.style.square() { 0 } else { sc(dip) }
    }

    pub(in crate::fly) unsafe fn paint(self, canvas: &mut crate::surface::Surface, cr: RECT) {
        let dc = canvas.dc;
        let p = self.colors;
        let face = if self.style == style() || nativebar_common::style::custom_ui_font().is_some() { ui_face() }
            else { nativebar_common::style::sans_face() };
        let label = canvas.font(face, sc(14), 400);
        let symbol = canvas.font(nativebar_common::style::icon_face(), sc(15), 400);
        SetBkMode(dc, TRANSPARENT as i32);
        fill(dc, cr, p.bg, 0);
        nativebar_common::dwrite::begin_text_frame(dc, cr.right, cr.bottom);
        let rows = rects(Kind::Menu);
        MITEMS.with_borrow(|items| {
            for (row, act) in rows {
                let Act::Menu(index) = act else { continue };
                let i = index as usize;
                let item = &items[i];
                if item.sep {
                    let y = row.top - sc(5);
                    fill(dc, RECT { top: y, bottom: y + 1, ..row }, p.line, 0);
                }
                let (ink, secondary, check) = if OVER.get() == Some(act) {
                    fill(dc, row, p.accent, self.diameter(8));
                    (self.highlight_ink, self.highlight_ink, self.highlight_ink)
                } else {
                    (if item.danger { BAD } else { p.text }, p.dim, p.accent)
                };
                SelectObject(dc, symbol);
                let icon = RECT { left: sc(14), right: sc(40), ..row };
                text(dc, self.glyphs.get(i).copied().unwrap_or(""), icon, secondary, DT_CENTER);
                let mut bounds = RECT { left: sc(40), right: cr.right - sc(40), ..row };
                if item.on {
                    text(dc, "\u{E73E}", RECT { left: bounds.right, right: cr.right - sc(14), ..row }, check, DT_CENTER);
                }
                SelectObject(dc, label);
                if !item.hint.is_empty() {
                    let width = nativebar_common::dwrite::measure_text(dc, &item.hint, 0, DT_SINGLELINE | DT_NOPREFIX).0;
                    let start = (bounds.right - width).max(bounds.left + sc(64));
                    text(dc, &item.hint, RECT { left: start, ..bounds }, secondary, DT_RIGHT);
                    bounds.right = start - sc(12);
                }
                text(dc, &item.label, bounds, ink, DT_LEFT);
            }
        });
        nativebar_common::dwrite::finish_text_frame();
    }
}

#[test]
fn menu_uses_the_bar_accent_even_with_an_independent_background() {
    use nativebar_common::style::COLOR_PRESETS;
    let presets = COLOR_PRESETS.map(|pr| (pr.style(), Pal { bg: pr.top, accent: pr.accent, ..PALS[0] }));
    for (style, p) in ALL.into_iter().zip(PALS).chain(presets) {
        for accent in COLOR_PRESETS.map(|pr| pr.accent).into_iter().chain([p.accent, p.bg]) {
            let look = Look::new(style, p, accent, &BarMenuItem::ALL);
            assert_eq!(look.colors.bg, p.bg);
            if nativebar_ui::contrast_ratio(accent, p.bg) >= 4.5 {
                assert_eq!(look.colors.accent, accent);
            }
            assert!(nativebar_ui::contrast_ratio(look.colors.accent, p.bg) >= 4.5);
            assert!(nativebar_ui::contrast_ratio(look.highlight_ink, look.colors.accent) >= 4.5);
        }
    }
}

#[test]
fn desktop_look_is_scoped_to_the_bar_menu() {
    let ids = [BarMenuItem::WinSettings, BarMenuItem::TaskMgr];
    let look = Look::load(&ids);
    assert_eq!(&look.glyphs[..2], &ids.map(glyph));
    LOOK.set(Some(look));
    assert!(current(Kind::Menu).is_some());
    assert!(current(Kind::Start).is_none());
    LOOK.set(None);
    assert!(current(Kind::Menu).is_none());
}
