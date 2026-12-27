//! The window: the desktop, the footer and the confirmation dialog.
use super::*;

pub(crate) fn scale() -> f32 {
    unsafe {
        let dc = GetDC(null_mut());
        let mut s = GetDeviceCaps(dc, LOGPIXELSX as i32) as f32 / 96.0;
        ReleaseDC(null_mut(), dc);
        let mut wa: RECT = zeroed();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as *mut _, 0) != 0 {
            let frame = GetSystemMetrics(SM_CYCAPTION) + 2 * GetSystemMetrics(SM_CYFIXEDFRAME) + 8;
            s = s.min(((wa.bottom - wa.top - frame) as f32 / WIN_H).min((wa.right - wa.left - 8) as f32 / WIN_W).max(0.5));
        }
        s
    }
}

pub(crate) unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let (cw, ch) = (rc.right, rc.bottom);
    let mem = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, cw, ch);
    let ob = SelectObject(mem, bmp);
    let s = scale();
    let bgb = CreateSolidBrush(BG);
    FillRect(mem, &rc, bgb);
    DeleteObject(bgb);
    let mut g = null_mut::<GpGraphics>();
    GdipCreateFromHDC(mem, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let ui = Ui { dc: mem, g, s };
    let w = cw as f32 / s;
    let hover = HOVER.get();
    let hot = |id: usize| hover == Some(id);
    desk::paint(&ui, hover);

    let dialog = DIALOG.with_borrow(|d| d.as_ref().map(|d| (d.title.clone(), d.text.clone(), d.ok.clone(), d.danger)));
    if let Some((title, text, ok_label, danger)) = dialog {
        ui.shape([0.0, 0.0, w, WIN_H + 1.0], 0.0, argb(0, 160));
        let (d, cancel, okb) = dialog_boxes(w);
        ui.round(d, 4.0, PANEL, BORDER);
        ui.shape([d[0], d[1], d[2], d[1] + 3.0], 0.0, argb(if danger { BAD } else { ACCENT }, 255));
        let tl = if danger { d[0] + 54.0 } else { d[0] + 24.0 };
        if danger {
            ui.text_in("\u{E7BA}", [d[0] + 24.0, d[1] + 22.0, tl, d[1] + 50.0], 20.0, 400, rgb(255, 204, 0), DT_LEFT | DT_VCENTER | DT_SINGLELINE, winrust_common::style::icon_face());
        }
        ui.text(&title, [tl, d[1] + 22.0, d[2] - 24.0, d[1] + 50.0], 16.0, 600, TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        ui.text(&text, [d[0] + 24.0, d[1] + 60.0, d[2] - 24.0, cancel[1] - 14.0], 12.5, 400, DIM, DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
        button(&ui, cancel, t!("Отмена", "Cancel", ar: "إلغاء الأمر", ja: "キャンセル", pt: "Cancelar", zh: "取消", es: "Cancelar", de: "Abbrechen", fr: "Annuler", tr: "İptal", tw: "取消", uk: "Скасувати", pl: "Anuluj"), 1, hot(ID_CANCEL));
        button(&ui, okb, &ok_label, if danger { 2 } else { 0 }, hot(ID_OK));
    }

    GdipDeleteGraphics(g);
    BitBlt(hdc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
    SelectObject(mem, ob);
    DeleteObject(bmp);
    DeleteDC(mem);
    EndPaint(hwnd, &ps);
}

pub(crate) unsafe fn footer(ui: &Ui, s: &State, hover: Option<usize>) {
    let hot = |id: usize| hover == Some(id);
    let icons = winrust_common::style::icon_face();
    ui.shape([0.0, DESK_H, WIN_W, WIN_H + 1.0], 0.0, argb(HEAD, 255));
    let left = DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;

    ui.text(&format!("WinRust {}", update::current()), [PAD, UP_T, PAD + 130.0, UP_T + LINK_H], 12.0, 400, lerp(DIM, HEAD, 0.15), left);
    if s.page == 0 && !s.upd && rows().any(|i| INSTALLED[i].load(Relaxed)) {
        ui.text(t!("Удалить WinRust", "Remove WinRust", ar: "إزالة WinRust", ja: "WinRust を削除", pt: "Remover a WinRust", zh: "移除 WinRust", es: "Quitar WinRust", de: "WinRust entfernen", fr: "Désinstaller WinRust", tr: "WinRust'u kaldır", tw: "移除 WinRust", ko: "WinRust 제거", uk: "Видалити WinRust", pl: "Usuń WinRust"), rollback_box(), 13.0, 400, if hot(ID_ROLLBACK) { TEXT } else { rgb(255, 138, 128) }, left);
    }

    if s.page == 2 {
        let (a, b) = match s.steps.iter().position(|&(i, _)| i == s.job) {
            Some(q) if !REMOVING_ALL.get() => (0.0, (q as f32 + 0.5) / s.steps.len() as f32),
            _ => ((-0.3 + 1.3 * clock(1400)).max(0.0), (1.3 * clock(1400)).min(1.0)),
        };
        ui.shape([0.0, DESK_H, WIN_W, DESK_H + 5.0], 0.0, argb(rgb(52, 66, 82), 255));
        ui.shape([WIN_W * a, DESK_H, WIN_W * b, DESK_H + 5.0], 0.0, argb(ACCENT, 255));
        return;
    }
    let lb = lang_box();
    let open = LANG_OPEN.get().is_some();
    ui.round(lb, 4.0, if hot(ID_LANG) || open { rgb(38, 54, 72) } else { HEAD }, if open { LIT } else { rgb(82, 98, 116) });
    ui.text(i18n::lang().name(), [lb[0] + 10.0, lb[1], lb[2] - 26.0, lb[3]], 13.0, 400, TEXT, left);
    ui.text_in(if open { "\u{E70D}" } else { "\u{E70E}" }, [lb[2] - 22.0, lb[1], lb[2] - 8.0, lb[3]], 9.0, 400, DIM, DT_RIGHT | DT_SINGLELINE | DT_VCENTER, icons);
    if let Some((id, label)) = secondary() {
        button(ui, back_box(), label, 1, hot(id));
    }
    let (label, kind) = primary();
    button(ui, primary_box(), &label, kind, hot(ID_MAIN));
}
