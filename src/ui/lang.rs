//! Popup language selector anchored under the Hub header's language button.
use super::*;
use winrust_ui::RectI;

const LANG_LIST: &str = "WinRustLangList";
const LANG_ITEM_H: f32 = 28.0;
const LANG_ANIM_MS: f32 = 160.0;
const ANIM_TIMER: usize = 1;
pub(crate) const WM_LANG_DONE: u32 = WM_APP + 9;
pub(crate) const LANGS: [i18n::Lang; 15] = [
    i18n::Lang::En, i18n::Lang::Ru, i18n::Lang::Ja, i18n::Lang::Pt, i18n::Lang::Zh,
    i18n::Lang::Cs, i18n::Lang::Es, i18n::Lang::De, i18n::Lang::Fr, i18n::Lang::Tr,
    i18n::Lang::ZhTw, i18n::Lang::Ko, i18n::Lang::Uk, i18n::Lang::Ar, i18n::Lang::Pl,
];

thread_local! {
    static LANG_OPEN: Cell<Option<HWND>> = const { Cell::new(None) };
    static LANG_PARENT: Cell<Option<HWND>> = const { Cell::new(None) };
    static LANG_HOVER: Cell<usize> = const { Cell::new(usize::MAX) };
    static LANG_ANIM: Cell<Option<(std::time::Instant, i32, i32)>> = const { Cell::new(None) };
    static LANG_SCALE: Cell<f32> = const { Cell::new(1.0) };
}

fn lang_item_at(y: i32, s: f32) -> Option<usize> {
    let pad = (4.0 * s) as i32;
    let h = (LANG_ITEM_H * s) as i32;
    let i = (y - pad) / h.max(1);
    (y >= pad && (i as usize) < LANGS.len()).then_some(i as usize)
}

unsafe fn paint_lang_list(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    let s = LANG_SCALE.get();
    let tok = winrust_ui::Tokens::active(s, 100);
    let panel = tok.bg_card;
    let bg = CreateSolidBrush(panel);
    FillRect(dc, &rc, bg);
    DeleteObject(bg);
    let border = CreateSolidBrush(tok.border_strong);
    let bw = (s as i32).max(1);
    FillRect(dc, &RECT { right: rc.right, bottom: bw, ..rc }, border);
    FillRect(dc, &RECT { left: rc.left, top: rc.bottom - bw, right: rc.right, bottom: rc.bottom }, border);
    FillRect(dc, &RECT { left: rc.left, top: rc.top, right: bw, bottom: rc.bottom }, border);
    FillRect(dc, &RECT { left: rc.right - bw, top: rc.top, right: rc.right, bottom: rc.bottom }, border);
    DeleteObject(border);

    let pad = (4.0 * s) as i32;
    let ih = (LANG_ITEM_H * s) as i32;
    let hover = LANG_HOVER.get();
    let font = CreateFontW(-(13.0 * s) as i32, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::sans_face()).as_ptr());
    let icon = CreateFontW(-(12.0 * s) as i32, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::icon_face()).as_ptr());
    SetBkMode(dc, TRANSPARENT as i32);
    for (i, l) in LANGS.iter().enumerate() {
        let r = RECT { left: (4.0 * s) as i32, top: pad + ih * i as i32, right: rc.right - (4.0 * s) as i32, bottom: pad + ih * (i as i32 + 1) };
        if i == hover {
            let b = CreateSolidBrush(tok.bg_card_hover);
            FillRect(dc, &r, b);
            DeleteObject(b);
        }
        let cur = *l == i18n::lang();
        let f = SelectObject(dc, font);
        SetTextColor(dc, if cur { tok.accent } else { tok.ink_primary });
        let mut tr = RECT { left: r.left + (8.0 * s) as i32, ..r };
        DrawTextW(dc, wide(l.name()).as_ptr(), -1, &mut tr, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        if cur {
            let fi = SelectObject(dc, icon);
            let mut cr = RECT { right: r.right - (8.0 * s) as i32, ..r };
            DrawTextW(dc, wide("\u{E73E}").as_ptr(), -1, &mut cr, DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
            SelectObject(dc, fi);
        }
        SelectObject(dc, f);
    }
    DeleteObject(icon);
    DeleteObject(font);
    EndPaint(h, &ps);
}

unsafe extern "system" fn lang_list_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_lang_list(h);
            0
        }
        WM_MOUSEMOVE => {
            let y = (lp >> 16) as i16 as i32;
            let i = lang_item_at(y, LANG_SCALE.get()).unwrap_or(usize::MAX);
            if i != LANG_HOVER.get() {
                LANG_HOVER.set(i);
                InvalidateRect(h, null(), 0);
            }
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut t);
            0
        }
        WM_MOUSELEAVE => {
            LANG_HOVER.set(usize::MAX);
            InvalidateRect(h, null(), 0);
            0
        }
        WM_LBUTTONUP => {
            let y = (lp >> 16) as i16 as i32;
            if let Some(i) = lang_item_at(y, LANG_SCALE.get()) {
                // lang.txt can be part of a pending trial promotion. Check
                // again here in case another Setup opened since the popup.
                let written = crate::install::begin_operation().is_ok_and(|_guard| i18n::set_lang(LANGS[i]));
                if let Some(parent) = LANG_PARENT.get() {
                    PostMessageW(parent, WM_LANG_DONE, written as usize, 0);
                }
            }
            DestroyWindow(h);
            0
        }
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => {
            DestroyWindow(h);
            0
        }
        WM_KILLFOCUS => {
            DestroyWindow(h);
            0
        }
        WM_TIMER if wp == ANIM_TIMER => {
            if let Some((t0, x, y)) = LANG_ANIM.get() {
                let t = (t0.elapsed().as_secs_f32() * 1000.0 / LANG_ANIM_MS).min(1.0);
                let e = 1.0 - (1.0 - t).powi(3);
                SetLayeredWindowAttributes(h, 0, (255.0 * e) as u8, LWA_ALPHA);
                SetWindowPos(h, null_mut(), x, y - (6.0 * LANG_SCALE.get() * (1.0 - e)) as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                if t >= 1.0 {
                    KillTimer(h, ANIM_TIMER);
                    LANG_ANIM.set(None);
                }
            } else {
                KillTimer(h, ANIM_TIMER);
            }
            0
        }
        WM_DESTROY => {
            KillTimer(h, ANIM_TIMER);
            LANG_OPEN.set(None);
            LANG_ANIM.set(None);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

pub(crate) unsafe fn open_lang_list(hwnd: HWND, anchor: RectI, scale: f32) {
    if LANG_OPEN.get().is_some() {
        return;
    }
    LANG_SCALE.set(scale);
    let hi = GetModuleHandleW(null());
    let cls = wide(LANG_LIST);
    let wc = WNDCLASSW { lpfnWndProc: Some(lang_list_proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: cls.as_ptr(), ..zeroed() };
    RegisterClassW(&wc);
    let w = anchor.w().max((136.0 * scale) as i32);
    let h = ((LANG_ITEM_H * LANGS.len() as f32 + 8.0) * scale) as i32;
    let mut pt = POINT { x: anchor.right - w, y: anchor.bottom + (4.0 * scale) as i32 };
    ClientToScreen(hwnd, &mut pt);
    let list = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, cls.as_ptr(), null(), WS_POPUP, pt.x, pt.y, w, h, null_mut(), null_mut(), hi, null());
    if list.is_null() {
        return;
    }
    LANG_HOVER.set(usize::MAX);
    LANG_PARENT.set(Some(hwnd));
    LANG_OPEN.set(Some(list));
    SetLayeredWindowAttributes(list, 0, 0, LWA_ALPHA);
    LANG_ANIM.set(Some((std::time::Instant::now(), pt.x, pt.y)));
    SetTimer(list, ANIM_TIMER, 16, None);
    ShowWindow(list, SW_SHOW);
    SetForegroundWindow(list);
}
