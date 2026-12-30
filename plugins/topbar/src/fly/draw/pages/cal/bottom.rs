#![allow(unsafe_op_in_unsafe_fn)]
//! Bottom card of the Calendar & Notifications flyout: upcoming festival/solar-term & custom
//! countdowns arranged in a crisp 2-column glass tile grid matching the V2 design.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint(
    dc: HDC,
    w: i32,
    cm: CalMetrics,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_glyph: HFONT,
    f_small: HFONT,
    f_semi: HFONT,
    f_label: HFONT,
    f_tiny: HFONT,
) {
    let by = cm.bottom_y;
    draw_glass_card(dc, r(CARD_L, by, CARD_R, by + cm.bottom_h), gt.card_bg, gt.card_bg, 90.0, gt.card_border, sc(32), gt);

    // ---- Countdown Header: clock glyph + "倒计时" + neutral pill "节气 · 日程" | "+ 自定义" ----
    SelectObject(dc, f_glyph);
    text(dc, "\u{E823}", r(22, by + 7, 38, by + 31), gt.accent, DT_CENTER);
    SelectObject(dc, f_semi);
    let head = t!("Отсчёт", "Countdown", zh: "倒计时", tw: "倒數計時", ja: "カウントダウン");
    let (hw_px, _) = winrust_common::dwrite::measure_text(dc, head, 0, DT_SINGLELINE | DT_NOPREFIX);
    let hw_log = ((hw_px as f32) / SCALE.get().max(0.5)).ceil() as i32;
    text(dc, head, r(40, by + 7, 44 + hw_log, by + 31), gt.ink, DT_LEFT);

    let sub_l = (40 + hw_log + 8).min(w - 172);
    let sub_rc = r(sub_l, by + 10, sub_l + 68, by + 28);
    draw_bordered_pill(dc, sub_rc, gt.pill_bg, gt.card_border, sub_rc.bottom - sub_rc.top);
    SelectObject(dc, f_tiny);
    text(dc, t!("Даты", "Schedule", zh: "节气 · 日程", tw: "節氣 · 日程", ja: "予定"), sub_rc, gt.sec, DT_CENTER);

    let add_open = cal_cd_input::open();
    let add_rc = r(w - 94, by + 8, w - 22, by + 30);
    draw_bordered_pill(dc, add_rc, gt.pill_accent_bg, gt.pill_accent_border, sc(14));
    g(Act::CdToggleAdd, inset(add_rc, 1), gt.pill_accent_bg, mix(gt.pill_accent_bg, gt.accent, 0.14), sc(12));
    let add_lbl = if add_open {
        t!("Свернуть", "Close", zh: "收起", tw: "收起", ja: "閉じる")
    } else {
        t!("+ Дата", "+ Custom", zh: "+ 自定义", tw: "+ 自訂", ja: "+ 追加")
    };
    text(dc, add_lbl, add_rc, gt.accent, DT_CENTER);

    // ---- Optional Inline Custom Countdown Creator ----
    if cm.cd_form_h > 0 {
        let fy = cm.cd_form_y;
        let in_rc = r(22, fy, w - 74, fy + 26);
        let focused = cal_cd_input::focused();
        draw_bordered_pill(dc, in_rc, gt.pill_bg, if focused { gt.accent } else { gt.card_border }, sc(14));
        let draft = cal_cd_input::draft();
        let pre = cal_cd_input::preedit();
        SelectObject(dc, f_small);
        let disp = r(30, fy, w - 80, fy + 26);
        if draft.is_empty() && pre.is_empty() {
            let ph = t!("Название события (Enter)…", "Event name (Enter)…", zh: "输入倒计时名称（点上方日历选日期）…", tw: "輸入倒數名稱（點上方日曆選日期）…");
            text(dc, ph, disp, gt.sec, DT_LEFT);
            if focused {
                fill(dc, r(30, fy + 5, 32, fy + 21), gt.accent, 0);
            }
        } else {
            let shown = if pre.is_empty() { draft } else { format!("{draft}{pre}") };
            text(dc, &shown, disp, gt.ink, DT_LEFT);
            if focused {
                let (tw, _) = winrust_common::dwrite::measure_text(dc, &shown, 0, DT_SINGLELINE | DT_NOPREFIX);
                let cx = (sc(30) + tw + sc(1)).min(sc(w - 80));
                fill(dc, RECT { left: cx, top: sc(fy + 5), right: cx + sc(1).max(1), bottom: sc(fy + 21) }, gt.accent, 0);
            }
        }

        let ok_rc = r(w - 68, fy, w - 22, fy + 26);
        fill(dc, ok_rc, gt.accent, sc(14));
        g(Act::CdAdd, ok_rc, gt.accent, gt.hot, sc(14));
        SelectObject(dc, f_tiny);
        text(dc, t!("ОК", "Add", zh: "保存", tw: "儲存"), ok_rc, gt.on_accent, DT_CENTER);

        // Date stepper row
        let dy = fy + 30;
        draw_bordered_pill(dc, r(22, dy, w - 22, dy + 24), gt.pill_bg, gt.card_border, sc(12));
        let (ty, tm, td) = cal_cd_input::target_date();
        let btns = [
            (r(22, dy, 56, dy + 24), Act::CdDateStep(-7), "-7d"),
            (r(60, dy, 92, dy + 24), Act::CdDateStep(-1), "-1d"),
            (r(w - 92, dy, w - 60, dy + 24), Act::CdDateStep(1), "+1d"),
            (r(w - 56, dy, w - 22, dy + 24), Act::CdDateStep(7), "+7d"),
        ];
        SelectObject(dc, f_tiny);
        for (rc, act, lbl) in btns {
            g(act, rc, gt.pill_bg, gt.hover_card, sc(10));
            text(dc, lbl, rc, gt.sec, DT_CENTER);
        }
        SelectObject(dc, f_label);
        text(dc, &format!("{ty:04}-{tm:02}-{td:02}"), r(96, dy, w - 96, dy + 24), gt.accent, DT_CENTER);
    }

    // ---- 2-Column Countdown Tiles (exact V2 `#cal-countdown-grid`) ----
    let today = local_ymd();
    let items = crate::countdown::entries(today, CD_COLS * cm.cd_vis_rows);
    let ly = cm.cd_list_y;
    let tile_gap = 6;
    let tile_w = (w - 44 - tile_gap) / 2;
    let over = OVER.get();

    for (i, item) in items.iter().enumerate() {
        let (col, row) = ((i % CD_COLS) as i32, (i / CD_COLS) as i32);
        let tx = 22 + col * (tile_w + tile_gap);
        let ty = ly + CD_ROW_H * row;
        let trc = r(tx, ty + 2, tx + tile_w, ty + CD_ROW_H - 4);
        fill(dc, trc, gt.hover_card, sc(20));

        // Left: Title + short M/D date
        let days_lbl = if item.days_left == 0 {
            t!("Сегодня", "Today", zh: "今天", tw: "今天").to_string()
        } else {
            tf!("{}д", "{}d", zh: "{}天", tw: "{}天", item.days_left)
        };
        let right_pad = if item.custom_id.is_some() { 64 } else { 52 };
        SelectObject(dc, f_label);
        text(dc, &item.name, r(tx + 10, ty + 5, tx + tile_w - right_pad, ty + 21), gt.ink, DT_LEFT);
        SelectObject(dc, f_tiny);
        let short_date = format!("{}/{}", item.date.1, item.date.2);
        text(dc, &short_date, r(tx + 10, ty + 21, tx + tile_w - right_pad, ty + CD_ROW_H - 6), gt.sec, DT_LEFT);

        // Right: bold tabular countdown days (accent for nearest or <= 3 days)
        let days_col = if i == 0 || item.days_left <= 3 { gt.accent } else { gt.ink };
        let days_r = if item.custom_id.is_some() { tx + tile_w - 22 } else { tx + tile_w - 10 };
        SelectObject(dc, f_semi);
        text(dc, &days_lbl, r(days_r - 48, ty + 4, days_r, ty + CD_ROW_H - 6), days_col, DT_RIGHT);

        if let Some(id) = item.custom_id {
            let del_rc = r(tx + tile_w - 22, ty + 3, tx + tile_w - 4, ty + 21);
            let del_hot = over == Some(Act::CdDelete(id));
            g(Act::CdDelete(id), del_rc, gt.hover_card, mix(gt.hover_card, BAD, 0.16), sc(8));
            SelectObject(dc, f_tiny);
            text(dc, "×", del_rc, if del_hot { BAD } else { mix(gt.sec, gt.hover_card, 0.35) }, DT_CENTER);
        }
    }
}
