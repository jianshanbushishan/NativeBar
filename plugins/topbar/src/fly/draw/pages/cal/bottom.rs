#![allow(unsafe_op_in_unsafe_fn)]
//! Bottom card of the Calendar & Notifications flyout: upcoming festival/solar-term & custom
//! countdowns with a 1-row Calendar-linked composer and clickable 2-column glass tiles.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint(
    dc: HDC,
    w: i32,
    cm: CalMetrics,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_glyph: HFONT,
    f_gs: HFONT,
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

    // ---- 1-Row Calendar-Synced Countdown Composer ----
    if cm.cd_form_h > 0 {
        let fy = cd_form_row_y(cm);
        let (chip_rc, in_rc, ok_rc) = cd_form_rects(w, cm);

        // Left: Target Date Chip (clicking jumps Calendar back to target month/day)
        draw_bordered_pill(dc, chip_rc, gt.pill_accent_bg, gt.pill_accent_border, sc(14));
        g(Act::CdTargetJump, inset(chip_rc, 1), gt.pill_accent_bg, mix(gt.pill_accent_bg, gt.accent, 0.16), sc(12));
        SelectObject(dc, f_gs);
        text(dc, "\u{E787}", r(25, fy, 40, fy + 28), gt.accent, DT_CENTER);
        let (_, tm, td) = cal_cd_input::target_date();
        let days = cal_cd_input::days_until_target();
        let chip_lbl = if days == 0 {
            tf!("{tm}/{td} · сег.", "{tm}/{td} · 0d", zh: "{tm}/{td} · 今天", tw: "{tm}/{td} · 今天", ja: "{tm}/{td} · 今日")
        } else {
            tf!("{tm}/{td} · {days}д", "{tm}/{td} · {days}d", zh: "{tm}/{td} · {days}天", tw: "{tm}/{td} · {days}天", ja: "{tm}/{td} · {days}日")
        };
        SelectObject(dc, f_tiny);
        text(dc, &chip_lbl, r(40, fy, 118, fy + 28), gt.accent, DT_LEFT);

        // Middle: Event Name Input (with Chinese IME preedit)
        let focused = cal_cd_input::focused();
        draw_bordered_pill(dc, in_rc, gt.pill_bg, if focused { gt.accent } else { gt.card_border }, sc(14));
        let draft = cal_cd_input::draft();
        let pre = cal_cd_input::preedit();
        SelectObject(dc, f_small);
        let disp = r(134, fy, w - 78, fy + 28);
        if draft.is_empty() && pre.is_empty() {
            let ph = t!("Название (Enter)…", "Name (Enter)…", zh: "名称 (Enter)…", tw: "名稱 (Enter)…", ja: "名前 (Enter)…");
            text(dc, ph, disp, gt.sec, DT_LEFT);
            if focused {
                fill(dc, r(134, fy + 6, 136, fy + 22), gt.accent, 0);
            }
        } else {
            let shown = if pre.is_empty() { draft.clone() } else { format!("{draft}{pre}") };
            text(dc, &shown, disp, gt.ink, DT_LEFT);
            let (tw, _) = winrust_common::dwrite::measure_text(dc, &shown, 0, DT_SINGLELINE | DT_NOPREFIX);
            if !pre.is_empty() {
                let (dw, _) = winrust_common::dwrite::measure_text(dc, &draft, 0, DT_SINGLELINE | DT_NOPREFIX);
                let ul = (sc(134) + dw).min(sc(w - 78));
                let ur = (sc(134) + tw).min(sc(w - 78));
                if ur > ul {
                    fill(dc, RECT { left: ul, top: sc(fy + 22), right: ur, bottom: sc(fy + 23).max(sc(fy + 22) + 1) }, gt.accent, 0);
                }
            }
            if focused {
                let cx = (sc(134) + tw + sc(1)).min(sc(w - 78));
                fill(dc, RECT { left: cx, top: sc(fy + 6), right: cx + sc(1).max(1), bottom: sc(fy + 22) }, gt.accent, 0);
            }
        }

        // Right: Solid Accent Save Button
        fill(dc, ok_rc, gt.accent, sc(14));
        g(Act::CdAdd, ok_rc, gt.accent, gt.hot, sc(14));
        SelectObject(dc, f_tiny);
        text(dc, t!("ОК", "Add", zh: "保存", tw: "儲存", ja: "保存"), ok_rc, gt.on_accent, DT_CENTER);
    }

    // ---- Clickable 2-Column Countdown Tiles (exact V2 `#cal-countdown-grid`) ----
    let today = local_ymd();
    let picked = pick_day();
    let items = crate::countdown::entries(today, CD_COLS * cm.cd_vis_rows);
    let ly = cm.cd_list_y;
    let tile_gap = 6;
    let tile_w = (w - 44 - tile_gap) / 2;
    let over = OVER.get();

    for (i, item) in items.iter().enumerate() {
        let (col, row) = ((i % CD_COLS) as i32, (i / CD_COLS) as i32);
        let tx = 22 + col * (tile_w + tile_gap);
        let ty = ly + CD_ROW_H * row;
        let (trc, _, del_rc) = cd_tile_rects(w, cm, i, item.custom_id.is_some());
        let is_selected = picked == item.date;
        let base_bg = if is_selected {
            mix(gt.hover_card, gt.accent, if gt.dark { 0.12 } else { 0.08 })
        } else {
            gt.hover_card
        };
        let hot_bg = mix(gt.hover_card, gt.accent, if gt.dark { 0.18 } else { 0.12 });
        if is_selected {
            draw_bordered_pill(dc, trc, base_bg, gt.pill_accent_border, sc(20));
        } else {
            fill(dc, trc, base_bg, sc(20));
        }
        g(Act::CdJump(item.date.0, item.date.1, item.date.2), inset(trc, 1), base_bg, hot_bg, sc(18));

        // Left: Title + short M/D date
        let days_lbl = if item.days_left == 0 {
            t!("Сегодня", "Today", zh: "今天", tw: "今天", ja: "今日").to_string()
        } else {
            tf!("{}д", "{}d", zh: "{}天", tw: "{}天", ja: "{}日", item.days_left)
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

        if let (Some(id), Some(del_rc)) = (item.custom_id, del_rc) {
            let del_hot = over == Some(Act::CdDelete(id));
            g(Act::CdDelete(id), del_rc, base_bg, mix(base_bg, BAD, 0.16), sc(8));
            SelectObject(dc, f_tiny);
            text(dc, "×", del_rc, if del_hot { BAD } else { mix(gt.sec, base_bg, 0.35) }, DT_CENTER);
        }
    }
}
