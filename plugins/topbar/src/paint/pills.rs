//! Horizontal calendar indicators. Reuse the same drawing code and last presented
//! cell bounds for timer damage, without building a new window layout each second.
use super::*;

type Span = (i32, i32);

#[derive(Clone, Copy, Default)]
struct Slots {
    todo: Span,
    pomo: Span,
    frame: u64,
}

thread_local! { static SLOTS: Cell<Slots> = Cell::new(Slots::default()); }

pub(super) unsafe fn draw_full(dc: HDC, l: &Layout, cr: RECT, alpha: u8, hot: i32, bold: HFONT) {
    SLOTS.set(Slots { todo: l.todo, pomo: l.pomo, frame: super::strip::frame_key(cr, alpha) });
    draw(dc, l.todo, l.pomo, cr.bottom, hot, bold);
}

pub(crate) unsafe fn invalidate(hwnd: HWND, id: i32) {
    let slots = SLOTS.get();
    let (left, right) = if id == POMO { slots.pomo } else { slots.todo };
    if right > left { InvalidateRect(hwnd, &RECT { left, right, top: 0, bottom: bar_h() }, 0); }
    else { InvalidateRect(hwnd, null(), 0); }
}

fn matches_cell(cr: RECT, d: RECT, (left, right): Span) -> bool {
    left >= 0 && right > left && right <= cr.right && d.top == 0 && d.bottom == cr.bottom
        && d.left == left && d.right == right && right - left < cr.right
}

pub(super) unsafe fn repaint(hwnd: HWND, wdc: HDC, dc: HDC, bits: *mut u32, cr: RECT, d: RECT, alpha: u8) -> bool {
    let slots = SLOTS.get();
    let (todo, pomo) = if matches_cell(cr, d, slots.pomo) { ((0, 0), slots.pomo) }
        else if matches_cell(cr, d, slots.todo) { (slots.todo, (0, 0)) }
        else { return false; };
    if slots.frame != super::strip::frame_key(cr, alpha) || BUTTON_DRAG.with_borrow(Option::is_some) { return false; }
    if BitBlt(dc, d.left, 0, d.right - d.left, d.bottom, super::surface::bg_layer(wdc, cr), d.left, 0, SRCCOPY) == 0 { return false; }
    super::surface::paint_damage(hwnd, wdc, dc, bits, cr, d, alpha, || {
        let _pm = winrust_common::dwrite::premultiplied_scope(alpha < 255);
        let font = bar_fonts()[3];
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        draw(dc, todo, pomo, cr.bottom, HOT.get(), font);
        SelectObject(dc, old);
        true
    })
}

unsafe fn draw(dc: HDC, todo: Span, pomo: Span, height: i32, hot: i32, f_bold: HFONT) {
    let top = bar_btn_inset();
    let bot = height - top;
    let mid = height / 2;
    // compact To-Do progress mini-pill (visible when enabled in Studio)
    if todo.1 > todo.0 {
        let now = display_now();
        let (done, total) = todo::progress_on((now.wYear as i32, now.wMonth as i32, now.wDay as i32));
        let accent = pal().accent;
        let tr = RECT { left: todo.0, top: top + sc(4), right: todo.1, bottom: bot - sc(4) };
        let tint = mix(pal().bg, accent, if hot == TODO_PILL { 0.24 } else { 0.12 });
        let edge = mix(tint, accent, 0.45);
        fill(dc, tr, edge, sc(8));
        fill(dc, RECT { left: tr.left + 1, top: tr.top + 1, right: tr.right - 1, bottom: tr.bottom - 1 }, tint, sc(7));
        SelectObject(dc, f_bold);
        text(dc, &format!("✓ {done}/{total}"), tr, pal().text, DT_CENTER);
    }

    // live Pomodoro mini-pill (visible when running, paused mid-session, or pinned)
    if pomo.1 > pomo.0 {
        let snap = pomodoro::snapshot();
        let accent = if snap.mode == pomodoro::PomoMode::Break { GOOD } else { rgb(255, 107, 87) };
        let pr = RECT { left: pomo.0, top: top + sc(4), right: pomo.1, bottom: bot - sc(4) };
        let tint = mix(pal().bg, accent, if hot == POMO { 0.28 } else { 0.16 });
        let edge = mix(tint, accent, 0.55);
        fill(dc, pr, edge, sc(8));
        fill(dc, RECT { left: pr.left + 1, top: pr.top + 1, right: pr.right - 1, bottom: pr.bottom - 1 }, tint, sc(7));
        let dot_d = sc(6);
        let dx = pr.left + sc(9);
        fill(dc, RECT { left: dx, top: mid - dot_d / 2, right: dx + dot_d, bottom: mid + dot_d / 2 }, accent, dot_d);
        SelectObject(dc, f_bold);
        text(dc, &snap.mmss(), RECT { left: dx + dot_d + sc(4), top: pr.top, right: pr.right - sc(6), bottom: pr.bottom }, accent, DT_CENTER);
    }
}

#[cfg(test)]
#[test]
fn only_reuse_exact_pill_bounds() {
    let cr = RECT { left: 0, top: 0, right: 1200, bottom: 48 };
    let d = RECT { left: 900, right: 968, ..cr };
    let slot = (900, 968);
    assert!(matches_cell(cr, d, slot));
    assert!(!matches_cell(cr, cr, slot));
    assert!(!matches_cell(cr, RECT { left: 800, ..d }, slot));
    assert!(!matches_cell(cr, RECT { bottom: 40, ..d }, slot));
    assert!(!matches_cell(cr, d, (0, 0)));
}

/// Paint a real memory DIB without creating a window. Compare the full pass and a
/// timer repaint after corrupting the entire cell, including the cached background.
#[cfg(test)]
#[test]
fn opaque_pill_damage_matches_full_pixels() {
    unsafe {
        let cr = RECT { left: 0, top: 0, right: 2304, bottom: 48 };
        let d = RECT { left: 2204, right: 2272, ..cr };
        let src = Cell::new(FrameBuf::EMPTY);
        let dst = Cell::new(FrameBuf::EMPTY);
        let (dc, bits) = frame_buffer(&src, null_mut(), cr.right, cr.bottom, true);
        let (wdc, out) = frame_buffer(&dst, null_mut(), cr.right, cr.bottom, true);
        assert!(!bits.is_null() && !out.is_null());
        let n = (cr.right * cr.bottom) as usize;
        let mut l = layout(cr.right);
        l.todo = (0, 0);
        l.pomo = (d.left, d.right);
        let b = Btn { wins: Vec::new(), pin: None, title: String::new(), mon: 0 };
        assert!(!icon_service::button(&b, 24).handle().is_null());
        let bold = bar_fonts()[3];
        let full = || {
            let background = super::surface::bg_layer(wdc, cr);
            assert_ne!(BitBlt(dc, 0, 0, cr.right, cr.bottom, background, 0, 0, SRCCOPY), 0);
            SetBkMode(dc, TRANSPARENT as i32);
            winrust_common::dwrite::begin_text_frame(dc, cr.right, cr.bottom);
            for i in 1..=50 {
                let left = (i as i32 - 1) * 44;
                let r = RECT { left, right: left + 42, top: 4, bottom: 44 };
                super::bar::button(dc, i, &b, r, false, NONE, false);
            }
            draw_full(dc, &l, cr, 255, NONE, bold);
            winrust_common::dwrite::finish_text_frame();
            assert_ne!(BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY), 0);
            GdiFlush();
        };
        let partial = || {
            assert!(repaint(null_mut(), wdc, dc, bits, cr, d, 255));
            GdiFlush();
        };
        full();
        let pixels = || std::slice::from_raw_parts(out, n);
        let expected = pixels().to_vec();
        for ptr in [bits, out] {
            for row in std::slice::from_raw_parts_mut(ptr, n).chunks_exact_mut(cr.right as usize) {
                row[d.left as usize..d.right as usize].fill(0x1234_5678);
            }
        }
        partial();
        let mismatch = pixels().iter().zip(expected).position(|(&p, e)| p != e);
        assert_eq!(mismatch, None);
        if std::env::var_os("WINRUST_BENCH_DIB").is_some() {
            let mut timings = [Vec::new(), Vec::new()];
            for round in 0..110 {
                for i in [round % 2, 1 - round % 2] {
                    let start = std::time::Instant::now();
                    if i == 0 { full(); } else { partial(); }
                    if round >= 10 { timings[i].push(start.elapsed().as_nanos()); }
                }
            }
            for (name, mut samples) in ["full", "pill"].into_iter().zip(timings) {
                samples.sort_unstable();
                println!("DIB {name} median_ns={} p95_ns={}", samples[49], samples[94]);
            }
        }
        src.get().release();
        dst.get().release();
    }
}
