//! Studio Tab 0 — Appearance & Glass:
//! - Card 1: Independent translucency sliders for Taskbar, Start Menu, and Calendar/Notifications
//!   with one-click quick presets (Airy / Balanced / Solid).
//! - Card 2: AutoDark (Fixed / Follow Windows / Sunrise-Sunset or Custom Schedule) + 12 MyMusic
//!   color themes + collapsible "More appearance details" drawer (base styles, corners, indicator,
//!   custom background/accent with WCAG AA contrast auto-fix).

use super::*;
use winrust_common::{
    autodark::{self, AutoDarkMode, ScheduleKind},
    ipc::StudioAnchor,
    style::{ALL, COLOR_PRESETS, Corners, PALS},
};
use winrust_ui::{
    TextAlign, contrast_ratio,
    layout::{FlexCol, FlexRow, RectI, grid_cells, grid_total_height},
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_card_shell, draw_chip_button,
        draw_color_swatch_card, draw_day_night_pair_row, draw_expander_row,
        draw_mymusic_swatch_card, draw_section_header, draw_segmented_row, draw_slider_row,
        draw_switch_tile, draw_timeline_bar, row_cells,
    },
};

fn slider_val(state: &StudioState, id: u32, fallback: u8) -> u8 {
    state.drag_slider.filter(|&(sid, _)| sid == id).map(|(_, v)| v).unwrap_or(fallback)
}

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    draw_glass_card(state, ctx, col);
    draw_theme_card(state, ctx, col);
}

fn draw_glass_card(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let hdr_h = m.px(28);
    let row_h = m.row_min_h;
    let hint_h = m.px(18);
    let total_h = m.pad_card * 2 + hdr_h + row_h * 3 + hint_h + m.gap_row * 4;
    let card = col.next(total_h);
    draw_card_shell(ctx, card, state.is_highlighted(StudioAnchor::Appearance));

    let bar_op = slider_val(state, SLIDER_BAR, state.view().opacity);
    let start_op = slider_val(state, SLIDER_START, state.view().start_opacity);
    let cal_op = slider_val(state, SLIDER_CAL, state.view().cal_opacity);

    let mut inner = FlexCol::new(card.inset(m.pad_card, m.pad_card), m.gap_row);
    let hr = inner.next(hdr_h);
    let (h_left, h_chips) = hr.split_right(m.px(210).min(hr.w() * 48 / 100), m.px(8));
    draw_section_header(
        ctx,
        h_left,
        '\u{E81E}',
        t!("Прозрачность", "Translucency", zh: "半透明设置", tw: "半透明設定"),
        None,
    );

    let presets = [
        (1000u32, t!("Лёгк.", "Airy", zh: "通透", tw: "通透"), 72u8, 76u8, 76u8),
        (1001, t!("Баланс", "Balanced", zh: "平衡", tw: "平衡"), 88, 88, 88),
        (1002, t!("Плотно", "Solid", zh: "全实色", tw: "全實色"), 100, 100, 100),
    ];
    let chip_cells = row_cells(h_chips, 3, m.px(4));
    for ((id, lbl, b, s, c), &cr) in presets.into_iter().zip(chip_cells.iter()) {
        let active = bar_op == b && start_op == s && cal_op == c;
        state.bind(id, StudioAction::SetGlassPreset(b, s, c));
        draw_chip_button(ctx, id, cr, lbl, active, !state.locked);
    }

    state.bind(1010, StudioAction::StepOpacity(-5));
    state.bind(SLIDER_BAR, StudioAction::StepOpacity(0));
    state.bind(1012, StudioAction::StepOpacity(5));
    draw_slider_row(
        ctx,
        1010,
        SLIDER_BAR,
        1012,
        inner.next(row_h),
        t!("Панель задач", "Taskbar", zh: "任务栏", tw: "工作列"),
        "",
        &format!("{bar_op}%"),
        bar_op as f32 / 100.0,
    );

    let span = (100 - crate::MIN_FLYOUT_OPACITY) as f32;
    state.bind(1020, StudioAction::StepFlyoutOpacity(Opt::StartOpacity, -5));
    state.bind(SLIDER_START, StudioAction::StepFlyoutOpacity(Opt::StartOpacity, 0));
    state.bind(1022, StudioAction::StepFlyoutOpacity(Opt::StartOpacity, 5));
    draw_slider_row(
        ctx,
        1020,
        SLIDER_START,
        1022,
        inner.next(row_h),
        t!("Меню «Пуск»", "Start Menu", zh: "开始菜单", tw: "開始功能表"),
        "",
        &format!("{start_op}%"),
        start_op.saturating_sub(crate::MIN_FLYOUT_OPACITY) as f32 / span,
    );

    state.bind(1030, StudioAction::StepFlyoutOpacity(Opt::CalOpacity, -5));
    state.bind(SLIDER_CAL, StudioAction::StepFlyoutOpacity(Opt::CalOpacity, 0));
    state.bind(1032, StudioAction::StepFlyoutOpacity(Opt::CalOpacity, 5));
    draw_slider_row(
        ctx,
        1030,
        SLIDER_CAL,
        1032,
        inner.next(row_h),
        t!("Календарь", "Calendar & Alerts", zh: "日历与通知", tw: "行事曆與通知"),
        "",
        &format!("{cal_op}%"),
        cal_op.saturating_sub(crate::MIN_FLYOUT_OPACITY) as f32 / span,
    );

    ctx.cv.text(
        t!(
            "100% — непрозрачный фон, влево — полупрозрачное стекло (применяется сразу).",
            "100% is solid, drag left for translucency — updates live on the desktop.",
            zh: "100% 为实色，向左拖动即为半透明；调节会实时生效。"
        ),
        inner.next(hint_h).inset(m.px(10), 0),
        m.font_caption,
        450,
        ctx.tok.ink_secondary,
        TextAlign::Left,
        false,
    );
    state.note_anchor(StudioAnchor::Appearance, card.top);
}

fn draw_theme_card(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(44);
    let sw_h = m.px(34);
    let light_grid_h = grid_total_height(4, sw_h, m.px(6), 8);
    let dark_grid_h = grid_total_height(4, sw_h, m.px(6), 4);

    let ad = state.view().auto.clone();
    let mode_idx = match ad.mode {
        AutoDarkMode::Fixed => 0,
        AutoDarkMode::FollowSystem => 1,
        AutoDarkMode::Schedule => 2,
    };
    let is_fixed = ad.mode == AutoDarkMode::Fixed;
    let is_sched = ad.mode == AutoDarkMode::Schedule;
    let time_invalid = is_sched
        && ad.schedule_kind == ScheduleKind::Custom
        && autodark::schedule_span_too_short(ad.light_mins, ad.dark_mins);

    let mut heights = vec![row_h];
    if !is_fixed {
        heights.push(m.px(64));
        if is_sched {
            heights.push(row_h);
            if ad.schedule_kind == ScheduleKind::Custom {
                heights.extend([row_h, row_h, m.px(20)]);
            } else {
                heights.push(m.ctrl_h);
            }
        }
    }
    heights.push(tile_h);
    heights.extend([m.px(24), light_grid_h, m.px(22), dark_grid_h, m.px(32)]);
    if state.expand_appearance {
        heights.extend([m.px(38), row_h, row_h, m.ctrl_h]);
    }

    let ov_badge = (state.view().manual && !is_fixed).then_some((
        t!("Временно", "Override", zh: "临时覆盖"),
        ctx.tok.warn,
    ));
    let active_preset = state.view().active_color_preset;
    let is_light_now = state.view().style.light();

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::AutoDark),
        ('\u{E790}', t!("Тема и цвета", "Theme & Colors", zh: "主题配色", tw: "主題配色"), ov_badge),
        &heights,
        |ctx, inner| {
            state.bind(1100, StudioAction::SetAutoDarkMode(AutoDarkMode::Fixed));
            state.bind(1101, StudioAction::SetAutoDarkMode(AutoDarkMode::FollowSystem));
            state.bind(1102, StudioAction::SetAutoDarkMode(AutoDarkMode::Schedule));
            draw_segmented_row(
                ctx,
                1100,
                inner.next(row_h),
                t!("Режим", "Mode", zh: "深浅切换"),
                "",
                &[
                    t!("Фикс.", "Fixed", zh: "固定"),
                    t!("Система", "System", zh: "跟随系统"),
                    t!("Солнце", "Sun/Time", zh: "按日出日落"),
                ],
                mode_idx,
            );

            if !is_fixed {
                let day_idx = ALL.iter().position(|&s| s == ad.day_style).unwrap_or(2);
                let night_idx = ALL.iter().position(|&s| s == ad.night_style).unwrap_or(3);
                let is_night = !state.view().style.light();
                state.bind(1110, StudioAction::CycleDayStyle);
                state.bind(1111, StudioAction::CycleNightStyle);
                draw_day_night_pair_row(
                    ctx,
                    1110,
                    1111,
                    inner.next(m.px(64)),
                    t!("День", "Day", zh: "日间"),
                    style_name(ad.day_style),
                    PALS[day_idx].bg,
                    PALS[day_idx].accent,
                    t!("Ночь", "Night", zh: "夜间"),
                    style_name(ad.night_style),
                    PALS[night_idx].bg,
                    PALS[night_idx].accent,
                    t!("Сейчас", "LIVE", zh: "生效"),
                    is_night,
                );

                if is_sched {
                    let sk_idx = usize::from(ad.schedule_kind == ScheduleKind::Custom);
                    state.bind(1120, StudioAction::SetScheduleKind(ScheduleKind::SunriseSunset));
                    state.bind(1121, StudioAction::SetScheduleKind(ScheduleKind::Custom));
                    draw_segmented_row(
                        ctx,
                        1120,
                        inner.next(row_h),
                        t!("Источник", "Schedule", zh: "时间来源"),
                        "",
                        &[t!("Рассвет/Закат", "Sunrise/Sunset", zh: "按日出日落"), t!("Своё время", "Custom", zh: "自定义时刻")],
                        sk_idx,
                    );
                    if ad.schedule_kind == ScheduleKind::Custom {
                        draw_time_stepper(state, ctx, 1130, 1131, inner.next(row_h), t!("Начало дня", "Day Start", zh: "日间时刻"), &autodark::format_hhmm(ad.light_mins), StudioAction::StepLightMins(-30), StudioAction::StepLightMins(30));
                        draw_time_stepper(state, ctx, 1132, 1133, inner.next(row_h), t!("Начало ночи", "Night Start", zh: "夜间时刻"), &autodark::format_hhmm(ad.dark_mins), StudioAction::StepDarkMins(-30), StudioAction::StepDarkMins(30));
                        let tr = inner.next(m.px(20)).inset(m.px(10), 0);
                        if time_invalid {
                            ctx.cv.text(t!("⚠ Интервал < 1 часа", "⚠ Day and Night must be at least 1 hour apart", zh: "⚠ 切换时间间隔需至少 1 小时"), tr, m.font_caption, 600, ctx.tok.bad, TextAlign::Left, false);
                        } else {
                            draw_timeline_bar(ctx, tr, ad.light_mins, ad.dark_mins);
                        }
                    } else {
                        let city = state.view().location_name.clone();
                        let sun_cfg = autodark::AutoDarkConfig {
                            schedule_kind: ScheduleKind::SunriseSunset,
                            sun_lat_x10: state.view().location_lat_x10,
                            ..ad.clone()
                        };
                        let (rise, set) = sun_cfg.effective_bounds(state.view().live.day);
                        let info = tf!(
                            "Город: {} · рассвет {} · закат {}",
                            "City: {} · Sunrise {} · Sunset {}",
                            zh: "当前位置：{} · 今日日出 {} · 日落 {}",
                            city,
                            autodark::format_hhmm(rise),
                            autodark::format_hhmm(set)
                        );
                        let row_r = inner.next(m.ctrl_h).inset(m.px(8), 0);
                        let (txt_r, btn_r) = row_r.split_right(m.px(94), m.px(8));
                        ctx.cv.text(&info, txt_r, m.font_caption, 550, ctx.tok.ink_secondary, TextAlign::Left, false);
                        state.bind(1125, StudioAction::JumpAnchor(StudioAnchor::SystemSafety));
                        draw_button(ctx, 1125, btn_r, t!("Сменить", "Change City", zh: "更改位置"), ButtonKind::Secondary, true);
                    }
                }

                let cells = row_cells(inner.next(tile_h), 2, m.gap_row);
                let sw_t = state.switch_val(1140, ad.sync_global_apps);
                state.bind(1140, StudioAction::ToggleSyncGlobalApps);
                draw_switch_tile(
                    ctx,
                    1140,
                    cells[0],
                    t!("Синхр. с Windows", "Sync Windows Theme", zh: "同步 Windows 主题"),
                    "",
                    ad.sync_global_apps,
                    sw_t,
                    !state.locked,
                );
                state.bind(1141, StudioAction::ToggleAutoDarkOverride);
                let ov_lbl = if state.view().manual {
                    t!("Сбросить врем.", "Clear Override", zh: "解除临时覆盖")
                } else {
                    t!("Переключить", "Quick Flip Now", zh: "临时切换日夜")
                };
                draw_button(ctx, 1141, cells[1], ov_lbl, ButtonKind::Secondary, !state.locked);
            } else {
                let sw_t = state.switch_val(1140, ad.sync_global_apps);
                state.bind(1140, StudioAction::ToggleSyncGlobalApps);
                draw_switch_tile(
                    ctx,
                    1140,
                    inner.next(tile_h),
                    t!("Синхр. с Windows", "Sync Windows Theme", zh: "同步 Windows 主题"),
                    t!(
                        "Синхронизировать тему Windows при переключении светлой/тёмной",
                        "Sync Windows apps & system theme on Light/Dark toggle",
                        zh: "切换深浅主题时同步 Windows 应用与系统主题"
                    ),
                    ad.sync_global_apps,
                    sw_t,
                    !state.locked,
                );
            }

            let lr = inner.next(m.px(24)).inset(m.px(4), 0);
            let (lbl_r, flip_r) = lr.split_right(m.px(108), m.px(8));
            ctx.cv.text(t!("Светлые (8)", "Light Themes (8)", zh: "浅色主题（8）"), lbl_r, m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);
            state.bind(1158, StudioAction::ToggleQuickLightDark);
            let flip_lbl = if is_light_now {
                t!("В тёмную", "Switch Dark", zh: "切换深色")
            } else {
                t!("В светлую", "Switch Light", zh: "切换浅色")
            };
            draw_button(ctx, 1158, flip_r, flip_lbl, ButtonKind::Subtle, !state.locked);

            let lg = inner.next(light_grid_h).inset(m.px(2), 0);
            let lcells = grid_cells(lg, 4, sw_h, m.px(6), m.px(6), 8);
            for (i, &cell) in lcells.iter().enumerate() {
                let pr = COLOR_PRESETS[i];
                let id = 1160 + i as u32;
                state.bind(id, StudioAction::ApplyColorPreset(i));
                draw_mymusic_swatch_card(ctx, id, cell, pr.title(), [pr.accent, pr.light, pr.top], active_preset == Some(i), !state.locked);
            }

            let dr = inner.next(m.px(22)).inset(m.px(4), 0);
            ctx.cv.text(t!("Тёмные (4)", "Dark Themes (4)", zh: "深色主题（4）"), dr, m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);

            let dg = inner.next(dark_grid_h).inset(m.px(2), 0);
            let dcells = grid_cells(dg, 4, sw_h, m.px(6), m.px(6), 4);
            for (k, &cell) in dcells.iter().enumerate() {
                let idx = 8 + k;
                let pr = COLOR_PRESETS[idx];
                let id = 1160 + idx as u32;
                state.bind(id, StudioAction::ApplyColorPreset(idx));
                draw_mymusic_swatch_card(ctx, id, cell, pr.title(), [pr.accent, pr.light, pr.top], active_preset == Some(idx), !state.locked);
            }

            state.bind(1180, StudioAction::ToggleExpand(0));
            draw_expander_row(
                ctx,
                1180,
                inner.next(m.px(32)),
                t!("Ещё детали внешнего вида", "More appearance details", zh: "更多外观细节"),
                t!("Углы · индикатор · цвета", "Corners · indicator · colors", zh: "圆角 · 指示条 · 自定义颜色"),
                state.expand_appearance,
            );

            if state.expand_appearance {
                let cur_style = state.view().style;
                let sr = inner.next(m.px(38)).inset(m.px(4), 0);
                let scells = row_cells(sr, 4, m.px(6));
                let names = [
                    t!("Графит", "Normal", zh: "石墨暗"),
                    t!("Док", "Dock", zh: "悬浮玻璃"),
                    t!("Win11 Светл.", "Win11 Light", zh: "Win11 浅"),
                    t!("Win11 Тёмн.", "Win11 Dark", zh: "Win11 深"),
                ];
                for (i, (&s, &cell)) in ALL.iter().zip(scells.iter()).enumerate() {
                    let id = 1200 + i as u32;
                    state.bind(id, StudioAction::SetStyle(s));
                    draw_color_swatch_card(ctx, id, cell, names[i], PALS[i].bg, PALS[i].accent, cur_style == s, !state.locked);
                }

                let corner_idx = usize::from(state.view().corners == Corners::Square);
                state.bind(1220, StudioAction::SetCorners(Corners::Style));
                state.bind(1221, StudioAction::SetCorners(Corners::Square));
                draw_segmented_row(ctx, 1220, inner.next(row_h), t!("Углы", "Corners", zh: "圆角风格"), "", &[t!("Скругл.", "Round", zh: "圆角"), t!("Прямые", "Square", zh: "直角")], corner_idx);

                let ind = state.view().opt(Opt::IndicatorStyle).min(3) as usize;
                for i in 0..4u32 {
                    state.bind(1230 + i, StudioAction::SetOpt(Opt::IndicatorStyle, i));
                }
                draw_segmented_row(ctx, 1230, inner.next(row_h), t!("Индикатор", "Running Indicator", zh: "运行指示条"), "", &[t!("Полоска", "Pill", zh: "药丸"), t!("Точка", "Dot", zh: "圆点"), t!("Широк.", "Wide", zh: "宽条"), t!("Нет", "None", zh: "无")], ind);

                let p = state.view().pal;
                let cr = contrast_ratio(p.accent, p.bg);
                let low_cr = cr < 4.5;
                let mut crow = FlexRow::new(inner.next(m.ctrl_h), m.px(6));
                if low_cr {
                    let fix_r = crow.take_right(m.px(88));
                    state.bind(1263, StudioAction::FixColorContrast);
                    draw_button(ctx, 1263, fix_r, t!("Авто AA", "Auto Fix", zh: "自动修正"), ButtonKind::Primary, !state.locked);
                }
                let badge_r = crow.take_right(m.px(58));
                let badge_txt = if low_cr { format!("⚠ {cr:.1}:1") } else { format!("✓ {cr:.1}:1") };
                ctx.cv.text(&badge_txt, badge_r, m.font_caption, 650, if low_cr { ctx.tok.warn } else { ctx.tok.good }, TextAlign::Center, false);

                let btns = row_cells(crow.remaining(), 3, m.px(6));
                state.bind(1260, StudioAction::PickColor(0));
                state.bind(1261, StudioAction::PickColor(4));
                state.bind(1262, StudioAction::ResetColors);
                draw_button(ctx, 1260, btns[0], &format!("{} {}", t!("Фон", "BG", zh: "背景"), hex_rgb(p.bg)), ButtonKind::Secondary, !state.locked);
                draw_button(ctx, 1261, btns[1], &format!("{} {}", t!("Акцент", "Accent", zh: "强调"), hex_rgb(p.accent)), ButtonKind::Secondary, !state.locked);
                draw_button(ctx, 1262, btns[2], t!("Сброс", "Reset", zh: "恢复默认"), ButtonKind::Subtle, !state.locked);
            }
        },
    );
    state.note_anchor(StudioAnchor::AutoDark, card.top);
}

fn draw_time_stepper(
    state: &mut StudioState,
    ctx: &mut UiCtx<'_>,
    dec_id: u32,
    inc_id: u32,
    r: RectI,
    title: &str,
    value: &str,
    dec_act: StudioAction,
    inc_act: StudioAction,
) {
    let m = ctx.tok.metrics;
    let inner = r.inset(m.px(12), m.px(4));
    let (lbl_r, ctrl_r) = inner.split_right(m.px(176), m.px(10));
    ctx.cv.text(title, lbl_r, m.font_body, 550, ctx.tok.ink_primary, TextAlign::Left, false);

    let ch = m.ctrl_h.min(r.h() - m.px(6));
    let cy = r.top + (r.h() - ch) / 2;
    let mut row = FlexRow::new(RectI::from_xywh(ctrl_r.left, cy, ctrl_r.w(), ch), m.px(6));
    let dec_r = row.take_left(m.px(46));
    let inc_r = row.take_right(m.px(46));
    state.bind(dec_id, dec_act);
    state.bind(inc_id, inc_act);
    draw_button(ctx, dec_id, dec_r, "-30m", ButtonKind::Secondary, !state.locked);
    ctx.cv.text(value, row.remaining(), m.font_body, 650, ctx.tok.ink_primary, TextAlign::Center, false);
    draw_button(ctx, inc_id, inc_r, "+30m", ButtonKind::Secondary, !state.locked);
}
