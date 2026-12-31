#![allow(unsafe_op_in_unsafe_fn)]

use super::*;

pub(in crate::fly::draw) unsafe fn paint_menu(dc: HDC, k: Kind, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_semi: HFONT, f_gs: HFONT) {
    let p = pal();
    let (accent, ink) = menu_highlight(p.accent, p.bg);
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    MHEAD.with_borrow(|hd| {
        let Some((ic, glyph, title, sub)) = hd else { return };
        let selected = hot(Act::MenuHead) && MHEAD_ACT.with_borrow(Option::is_some);
        if selected {
            fill(dc, menu_head_rect(w), accent, sc(8));
        }
        let tile = r(14, 12, 48, 46);
        fill(dc, tile, mix(p.bg, p.accent, 0.16), sc(10));
        if !ic.is_null() {
            DrawIconEx(dc, tile.left + sc(5), tile.top + sc(5), *ic, sc(24), sc(24), 0, null_mut(), DI_NORMAL);
        } else {
            SelectObject(dc, f_glyph);
            text(dc, glyph, tile, p.accent, DT_CENTER);
        }
        SelectObject(dc, f_title);
        text(dc, title, r(60, 10, w - 14, 32), if selected { ink } else { p.text }, DT_LEFT);
        SelectObject(dc, f_small);
        text(dc, sub, r(60, 30, w - 14, 48), if selected { ink } else { p.dim }, DT_LEFT);
        fill(dc, r(12, mhead_h() + 4, w - 12, mhead_h() + 5), p.line, 0);
    });
    let rs = rects(k);
    menu_heads(dc, f_small, p.line);
    MITEMS.with_borrow(|items| {
        for (rc, a) in &rs {
            let Act::Menu(i) = *a else { continue };
            let it = &items[i as usize];
            if it.sep {
                fill(dc, RECT { left: rc.left + sc(6), top: rc.top - sc(5), right: rc.right - sc(6), bottom: rc.top - sc(5) + 1 }, p.line, 0);
            }
            // The close button is a separate hit target within the highlighted window row.
            let closing = hot(Act::MenuClose(i));
            let selected = hot(*a) || closing;
            if !it.sub.is_empty() {
                let row = RECT { top: rc.top + sc(1), bottom: rc.bottom - sc(1), ..*rc };
                let colors = if selected {
                    fill(dc, row, accent, sc(12));
                    (ink, ink)
                } else if it.on {
                    let (base, rim) = lit(card());
                    panel(dc, row, base, rim, sc(12));
                    (p.text, lit_dim(p.dim, p.text))
                } else {
                    (p.text, p.dim)
                };
                menu_two_lines(dc, row, it, colors, [f_semi, f_small]);
                continue;
            }
            if selected {
                fill(dc, *rc, accent, sc(8));
            }
            let mut lx = rc.left + sc(14);
            if !it.icon.is_null() {
                DrawIconEx(dc, lx, (rc.top + rc.bottom) / 2 - sc(8), it.icon, sc(16), sc(16), 0, null_mut(), DI_NORMAL);
                lx += sc(26);
            }
            let mut rx = rc.right - sc(14);
            if let Some(&(xr, _)) = rs.iter().find(|(_, b)| *b == Act::MenuClose(i)) {
                if selected {
                    if closing { fill(dc, xr, ink, sc(6)); }
                    SelectObject(dc, f_gs);
                    text(dc, "\u{E711}", xr, if closing { accent } else { ink }, DT_CENTER);
                }
                rx = xr.left - sc(6);
            }
            if it.on {
                let (cy, d) = ((rc.top + rc.bottom) / 2, sc(4));
                fill(dc, RECT { left: rx - 2 * d, top: cy - d, right: rx, bottom: cy + d }, if selected { ink } else { p.accent }, 2 * d);
                rx -= sc(18);
            }
            if !it.hint.is_empty() {
                SelectObject(dc, f_small);
                text(dc, &it.hint, RECT { left: lx, right: rx, ..*rc }, if selected { ink } else { mix(p.dim, p.bg, 0.25) }, DT_RIGHT);
                rx -= if it.hint.chars().count() <= 2 { sc(20) } else { sc(96) };
            }
            let col = if selected { ink } else if it.on { p.accent } else if it.danger { BAD } else { p.text };
            SelectObject(dc, f_txt);
            text(dc, &it.label, RECT { left: lx, right: rx, ..*rc }, col, DT_LEFT);
        }
    });
}

/// What a two-line row says: its icon, or its tag (in two lines when it has a second), in a column at the left; then the name
/// and `sub` under it. `ink` is for the names, `dim` for the lines under them.
pub(in crate::fly::draw) unsafe fn menu_two_lines(dc: HDC, rc: RECT, it: &MItem, (ink, dim): (u32, u32), [f_semi, f_small]: [HFONT; 2]) {
    let mid = (rc.top + rc.bottom) / 2;
    let upper = |left: i32, right: i32| RECT { left, right, top: mid - sc(18), bottom: mid };
    let lower = |left: i32, right: i32| RECT { left, right, top: mid - sc(1), bottom: mid + sc(17) };
    let (l, m) = (rc.left + sc(6), rc.left + sc(52));
    if !it.icon.is_null() {
        let px = sc(20);
        let (x, y) = ((l + m - px) / 2, mid - px / 2);
        DrawIconEx(dc, x, y, it.icon, px, px, 0, null_mut(), DI_NORMAL);
    }
    let tag = it.icon.is_null();
    SelectObject(dc, f_semi);
    text(dc, &it.label, upper(rc.left + sc(60), rc.right - sc(8)), ink, DT_LEFT);
    if tag {
        text(dc, &it.tag.0, if it.tag.1.is_empty() { RECT { left: l, right: m, ..rc } } else { upper(l, m) }, ink, DT_CENTER);
    }
    SelectObject(dc, f_small);
    text(dc, &it.sub, lower(rc.left + sc(60), rc.right - sc(8)), dim, DT_LEFT);
    if tag && !it.tag.1.is_empty() {
        text(dc, &it.tag.1, lower(l, m), dim, DT_CENTER);
    }
}

#[test]
fn app_menu_highlights_the_target_row_and_its_close_button() {
    unsafe {
        crate::main_tests::init_gdiplus();
        let scale = SCALE.replace(1.5);
        MHEAD.set(Some((null_mut(), "\u{E8A5}", "Editor".into(), "2 windows".into())));
        MHEAD_ACT.set(Some(Box::new(|| {})));
        MITEMS.set(vec![
            MItem::new("Document").closable(),
            MItem::new("Notes").closable(),
            MItem::head("Tasks").sep(),
            MItem::new("New window"),
            MItem::new("End process").danger().sep(),
            MItem::new("Close all windows").hint("Alt+F4"),
        ]);
        let (w, h) = size(Kind::Menu);
        let cr = r(0, 0, w, h);
        let mut canvas = crate::surface::Surface::default();
        assert!(canvas.resize(null_mut(), cr.right, cr.bottom, true));
        let (accent, ink) = menu_highlight(pal().accent, pal().bg);
        let rects = rects(Kind::Menu);
        let bounds = |act| rects.iter().find(|(_, a)| *a == act).unwrap().0;
        let sample = |dc, rc: RECT| GetPixel(dc, rc.left + sc(3), (rc.top + rc.bottom) / 2);
        for target in [Act::MenuHead, Act::Menu(0), Act::MenuClose(0), Act::Menu(3), Act::Menu(4), Act::Menu(5)] {
            OVER.set(Some(target));
            paint_panel(Kind::Menu, &mut canvas, cr);
            let row = if target == Act::MenuClose(0) { Act::Menu(0) } else { target };
            assert_eq!(sample(canvas.dc, bounds(row)), accent);
            assert_ne!(sample(canvas.dc, bounds(Act::Menu(1))), accent);
            if row == Act::Menu(0) {
                let button = sample(canvas.dc, bounds(Act::MenuClose(0)));
                assert_eq!(button, if target == row { accent } else { ink });
            }
        }
        OVER.set(None);
        MHEAD_ACT.set(None);
        MHEAD.set(None);
        MITEMS.set(Vec::new());
        SCALE.set(scale);
    }
}
