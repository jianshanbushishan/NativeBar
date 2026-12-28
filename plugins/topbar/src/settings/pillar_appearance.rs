//! Studio Pillar 0 — Appearance, Workspace Presets, `.wrprofile` Snapshots, and 3-Mode AutoDark.

use super::*;
use winrust_common::{
    autodark::{self, AutoDarkMode, ScheduleKind},
    ipc::StudioAnchor,
    profile::{PRESETS, WorkspacePreset},
    style::{self as st, ALL, Corners, PALS, Style},
};
use winrust_ui::{
    layout::{FlexCol, FlexRow, RectI, grid_cells, grid_total_height},
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_day_night_pair_row, draw_preset_card,
        draw_segmented_row, draw_slider_row, draw_switch_row,
    },
};

fn preset_preview(p: WorkspacePreset) -> (u32, u32, bool) {
    match p {
        WorkspacePreset::Win11Pro => (PALS[3].bg, PALS[3].accent, false),
        WorkspacePreset::FloatingDock => (PALS[1].bg, PALS[1].accent, true),
        WorkspacePreset::DevTopbar => (PALS[0].bg, PALS[0].accent, false),
        WorkspacePreset::OledStealth => (0x000A_0A0C, PALS[3].accent, false),
    }
}

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;

    // 1. Workspace Presets (2x2 grid)
    let preset_h = m.px(82);
    let grid_h = grid_total_height(2, preset_h, m.gap_row, PRESETS.len());
    let app_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Appearance),
        ('\u{E8F1}', t!("Готовые пресеты рабочего пространства", "Workspace Presets", zh: "工作区一键预设"), None),
        &[grid_h, m.ctrl_h],
        |ctx, inner| {
            let cur_style = st::bar_style();
            let cur_float = st::floating();
            let gr = inner.next(grid_h);
            let cells = grid_cells(gr, 2, preset_h, m.gap_row, m.gap_row, PRESETS.len());
            for (idx, (&preset, &cell)) in PRESETS.iter().zip(cells.iter()).enumerate() {
                let id = 1000 + idx as u32;
                let (pbg, pacc, pfloat) = preset_preview(preset);
                let active = match preset {
                    WorkspacePreset::FloatingDock => cur_style == Style::Dock && cur_float,
                    WorkspacePreset::DevTopbar => cur_style == Style::Normal && st::side() == Side::Top,
                    WorkspacePreset::OledStealth => cur_style == Style::Win11Dark && crate::opt(Opt::DimIdle) != 0,
                    WorkspacePreset::Win11Pro => cur_style == Style::Win11Dark && !cur_float && crate::opt(Opt::DimIdle) == 0,
                };
                state.bind(id, StudioAction::ApplyPreset(preset));
                draw_preset_card(ctx, id, cell, preset.title(), preset.subtitle(), pbg, pacc, pfloat, active);
            }

            // `.wrprofile` export/import & share code bar
            let br = inner.next(m.ctrl_h);
            let cells = grid_cells(br, 4, m.ctrl_h, m.px(6), 0, 4);
            let acts = [
                (1010, t!("Экспорт", "Export", zh: "导出配置"), ButtonKind::Secondary, StudioAction::ExportProfile),
                (1011, t!("Импорт", "Import", zh: "导入配置"), ButtonKind::Secondary, StudioAction::ImportProfile),
                (1012, t!("Копировать код", "Copy Code", zh: "复制分享码"), ButtonKind::Secondary, StudioAction::CopyShareCode),
                (1013, t!("Вставить код", "Paste Code", zh: "粘贴导入"), ButtonKind::Primary, StudioAction::PasteShareCode),
            ];
            for (&c, (id, lbl, kind, act)) in cells.iter().zip(acts) {
                let enabled = matches!(act, StudioAction::ExportProfile | StudioAction::CopyShareCode) || !state.locked;
                state.bind(id, act);
                draw_button(ctx, id, c, lbl, kind, enabled);
            }
        },
    );
    state.note_anchor(StudioAnchor::Appearance, app_card.top);

    // 2. 3-Mode AutoDark Core Card
    let ad = autodark::config();
    let mode_idx = match ad.mode {
        AutoDarkMode::Fixed => 0,
        AutoDarkMode::FollowSystem => 1,
        AutoDarkMode::Schedule => 2,
    };
    let is_sched = ad.mode == AutoDarkMode::Schedule;
    let mut ad_heights = vec![row_h, m.px(68)];
    if is_sched {
        ad_heights.push(row_h);
        if ad.schedule_kind == ScheduleKind::Custom {
            ad_heights.push(row_h);
            ad_heights.push(row_h);
        } else {
            ad_heights.push(m.px(28));
        }
    }
    ad_heights.push(row_h);

    let ov_badge = autodark::manual_override_active().then_some((
        t!("Временно", "Override", zh: "临时覆盖"),
        ctx.tok.warn,
    ));
    let ad_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::AutoDark),
        ('\u{E793}', t!("Автоматическая тема (AutoDark)", "3-Mode AutoDark", zh: "三态 AutoDark 智能外观"), ov_badge),
        &ad_heights,
        |ctx, inner| {
            state.bind(1100, StudioAction::SetAutoDarkMode(AutoDarkMode::Fixed));
            state.bind(1101, StudioAction::SetAutoDarkMode(AutoDarkMode::FollowSystem));
            state.bind(1102, StudioAction::SetAutoDarkMode(AutoDarkMode::Schedule));
            draw_segmented_row(
                ctx,
                1100,
                inner.next(row_h),
                t!("Режим", "Mode", zh: "切换模式"),
                t!("Фиксированный, как в Windows или по расписанию", "Fixed, follow Windows, or time/sun schedule", zh: "支持固定主题、跟随系统或日出日落定时"),
                &[
                    t!("Фикс.", "Fixed", zh: "固定"),
                    t!("Windows", "Windows", zh: "跟随系统"),
                    t!("График", "Schedule", zh: "定时"),
                ],
                mode_idx,
            );

            let day_idx = ALL.iter().position(|&s| s == ad.day_style).unwrap_or(2);
            let night_idx = ALL.iter().position(|&s| s == ad.night_style).unwrap_or(3);
            let is_night = !st::bar_style().light();
            state.bind(1110, StudioAction::CycleDayStyle);
            state.bind(1111, StudioAction::CycleNightStyle);
            draw_day_night_pair_row(
                ctx,
                1110,
                1111,
                inner.next(m.px(68)),
                t!("Дневная тема", "Day Theme", zh: "日间主题"),
                style_name(ad.day_style),
                PALS[day_idx].bg,
                PALS[day_idx].accent,
                t!("Ночная тема", "Night Theme", zh: "夜间主题"),
                style_name(ad.night_style),
                PALS[night_idx].bg,
                PALS[night_idx].accent,
                "LIVE",
                is_night,
            );

            if is_sched {
                let sk_idx = usize::from(ad.schedule_kind == ScheduleKind::SunriseSunset);
                state.bind(1120, StudioAction::SetScheduleKind(ScheduleKind::Custom));
                state.bind(1121, StudioAction::SetScheduleKind(ScheduleKind::SunriseSunset));
                draw_segmented_row(
                    ctx,
                    1120,
                    inner.next(row_h),
                    t!("Тип расписания", "Schedule Source", zh: "定时方式"),
                    t!("Заданное время или локальный рассвет/закат", "Fixed times or offline solar calculation", zh: "自定义时间或离线太阳赤纬推算"),
                    &[t!("Своё время", "Custom", zh: "自定义时间"), t!("Солнце", "Sun", zh: "日出日落")],
                    sk_idx,
                );
                if ad.schedule_kind == ScheduleKind::Custom {
                    draw_time_stepper(
                        state,
                        ctx,
                        1130,
                        1131,
                        inner.next(row_h),
                        t!("Включить светлую тему", "Day Start", zh: "切换日间时刻"),
                        &autodark::format_hhmm(ad.light_mins),
                        StudioAction::StepLightMins(-30),
                        StudioAction::StepLightMins(30),
                    );
                    draw_time_stepper(
                        state,
                        ctx,
                        1132,
                        1133,
                        inner.next(row_h),
                        t!("Включить тёмную тему", "Night Start", zh: "切换夜间时刻"),
                        &autodark::format_hhmm(ad.dark_mins),
                        StudioAction::StepDarkMins(-30),
                        StudioAction::StepDarkMins(30),
                    );
                } else {
                    let (_, doy) = autodark::local_clock_now();
                    let (rise, set) = autodark::approx_sun_bounds_for_day(doy, 35.0);
                    let note = tf!(
                        "Сегодня: рассвет {} · закат {} (офлайн-расчёт)",
                        "Today: sunrise {} · sunset {} (offline solar calc)",
                        zh: "今日离线推算：日出 {} · 日落 {}",
                        autodark::format_hhmm(rise),
                        autodark::format_hhmm(set)
                    );
                    ctx.cv.text(&note, inner.next(m.px(28)).inset(m.px(12), 0), m.font_caption, 500, ctx.tok.ink_secondary, winrust_ui::TextAlign::Left, false);
                }
            }

            let sw_t = state.switch_val(1140, ad.sync_global_apps);
            state.bind(1140, StudioAction::ToggleSyncGlobalApps);
            draw_switch_row(
                ctx,
                1140,
                inner.next(row_h),
                t!("Синхронизировать с темой Windows", "Sync Windows global light/dark", zh: "同步切换 Windows 全局深浅色"),
                t!("Обновляет AppsUseLightTheme и SystemUsesLightTheme", "Updates Apps & Shell theme keys with echo guard", zh: "联动系统应用与 Shell 深浅色（含防回声保护）"),
                ad.sync_global_apps,
                sw_t,
            );
        },
    );
    state.note_anchor(StudioAnchor::AutoDark, ad_card.top);

    // 3. Surface, Opacity, OLED Dimming & Custom Colors
    let op = st::bar_opacity();
    let cur_style = st::bar_style();
    let style_idx = ALL.iter().position(|&s| s == cur_style).unwrap_or(0);
    let corner_idx = match st::corners() {
        Corners::Style => 0,
        Corners::Round => 1,
        Corners::Square => 2,
    };
    let dim_on = crate::dim::enabled();
    let mut s_heights = vec![row_h, row_h, row_h, row_h, row_h, row_h];
    if dim_on {
        s_heights.push(row_h);
        s_heights.push(row_h);
    }
    s_heights.push(m.ctrl_h);

    draw_card_block(
        ctx,
        col,
        false,
        ('\u{E790}', t!("Поверхность, прозрачность и цвета", "Surface, Opacity & Colors", zh: "表面质感、透明度与配色"), None),
        &s_heights,
        |ctx, inner| {
            for (i, &s) in ALL.iter().enumerate() {
                state.bind(1200 + i as u32, StudioAction::SetStyle(s));
            }
            draw_segmented_row(
                ctx,
                1200,
                inner.next(row_h),
                t!("Базовый стиль", "Base Style", zh: "基础风格"),
                "",
                &[
                    t!("Обычн.", "Normal", zh: "标准"),
                    t!("Док", "Dock", zh: "Dock"),
                    t!("Светл.", "Light", zh: "浅色"),
                    t!("Тёмн.", "Dark", zh: "深色"),
                ],
                style_idx,
            );

            state.bind(1210, StudioAction::StepOpacity(-5));
            state.bind(1211, StudioAction::StepOpacity(0));
            state.bind(1212, StudioAction::StepOpacity(5));
            let track_r = draw_slider_row(
                ctx,
                1210,
                1211,
                1212,
                inner.next(row_h),
                t!("Непрозрачность панели", "Bar Opacity", zh: "任务栏不透明度"),
                t!("Ниже 100 % — прозрачный фон с чёткими значками", "Translucent backdrop with sharp foreground icons", zh: "低于 100% 时仅背景半透明，图标文字保持锐利"),
                &format!("{op}%"),
                op as f32 / 100.0,
            );
            state.slider_tracks.push((1211, track_r));

            state.bind(1220, StudioAction::SetCorners(Corners::Style));
            state.bind(1221, StudioAction::SetCorners(Corners::Round));
            state.bind(1222, StudioAction::SetCorners(Corners::Square));
            draw_segmented_row(
                ctx,
                1220,
                inner.next(row_h),
                t!("Углы", "Corner Style", zh: "圆角风格"),
                "",
                &[t!("Из стиля", "Theme", zh: "随主题"), t!("Скругл.", "Round", zh: "圆角"), t!("Прямые", "Square", zh: "直角")],
                corner_idx,
            );

            let flat = crate::opt(Opt::FlatBar) != 0;
            let flat_t = state.switch_val(1230, flat);
            state.bind(1230, StudioAction::ToggleOpt(Opt::FlatBar));
            draw_switch_row(ctx, 1230, inner.next(row_h), t!("Плоская панель", "Flat Bar", zh: "扁平无边框模式"), t!("Без линии и свечения у края", "Hide edge hairline and glow", zh: "隐藏边缘分隔线与高光"), flat, flat_t);

            let glass = crate::opt(Opt::PreviewGlass) != 0;
            let glass_t = state.switch_val(1231, glass);
            state.bind(1231, StudioAction::ToggleOpt(Opt::PreviewGlass));
            draw_switch_row(ctx, 1231, inner.next(row_h), t!("Прозрачный фон превью", "Translucent Window Previews", zh: "窗口缩略图玻璃背景"), "", glass, glass_t);

            let dim_t = state.switch_val(1232, dim_on);
            state.bind(1232, StudioAction::ToggleOpt(Opt::DimIdle));
            draw_switch_row(ctx, 1232, inner.next(row_h), t!("Затемнять при простое (OLED)", "OLED Idle Dimming", zh: "OLED 空闲自动暗化"), t!("Защита от выгорания экрана", "Helps prevent screen burn-in", zh: "鼠标移开后自动降亮防烧屏"), dim_on, dim_t);

            if dim_on {
                let strengths = crate::dim::STRENGTH_CHOICES;
                let s_idx = strengths.iter().position(|&v| v == crate::dim::strength()).unwrap_or(2);
                let labels: Vec<String> = strengths.iter().map(|v| format!("{v}%")).collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                for (i, &val) in strengths.iter().enumerate() {
                    state.bind(1240 + i as u32, StudioAction::SetDimStrength(val));
                }
                draw_segmented_row(ctx, 1240, inner.next(row_h), t!("Сила затемнения", "Dim Strength", zh: "暗化强度"), "", &refs, s_idx);

                let delays = crate::dim::DELAY_CHOICES;
                let d_idx = delays.iter().position(|&(k, _)| k == crate::dim::delay_opt()).unwrap_or(1);
                let d_labels: Vec<String> = delays.iter().map(|&(_, ms)| if ms == 0 { "0s".into() } else { format!("{:.1}s", ms as f32 / 1000.0) }).collect();
                let d_refs: Vec<&str> = d_labels.iter().map(String::as_str).collect();
                for (i, &(opt_v, _)) in delays.iter().enumerate() {
                    state.bind(1250 + i as u32, StudioAction::SetDimDelay(opt_v));
                }
                draw_segmented_row(ctx, 1250, inner.next(row_h), t!("Задержка", "Dim Delay", zh: "触发延迟"), "", &d_refs, d_idx);
            }

            let p = st::pal();
            let crow = inner.next(m.ctrl_h);
            let btns = grid_cells(crow, 3, m.ctrl_h, m.px(8), 0, 3);
            state.bind(1260, StudioAction::PickColor(0));
            state.bind(1261, StudioAction::PickColor(4));
            state.bind(1262, StudioAction::ResetColors);
            draw_button(ctx, 1260, btns[0], &format!("BG {}", hex_rgb(p.bg)), ButtonKind::Secondary, !state.locked);
            draw_button(ctx, 1261, btns[1], &format!("Accent {}", hex_rgb(p.accent)), ButtonKind::Secondary, !state.locked);
            draw_button(ctx, 1262, btns[2], t!("Сбросить цвета", "Reset Colors", zh: "恢复主题默认色"), ButtonKind::Subtle, !state.locked);
        },
    );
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
    let (lbl_r, ctrl_r) = inner.split_right(m.px(180), m.px(10));
    ctx.cv.text(title, lbl_r, m.font_body, 550, ctx.tok.ink_primary, winrust_ui::TextAlign::Left, false);

    let ch = m.ctrl_h.min(r.h() - m.px(6));
    let cy = r.top + (r.h() - ch) / 2;
    let mut row = FlexRow::new(RectI::from_xywh(ctrl_r.left, cy, ctrl_r.w(), ch), m.px(6));
    let dec_r = row.take_left(m.px(44));
    let inc_r = row.take_right(m.px(44));
    state.bind(dec_id, dec_act);
    state.bind(inc_id, inc_act);
    draw_button(ctx, dec_id, dec_r, "-30m", ButtonKind::Secondary, !state.locked);
    ctx.cv.text(value, row.remaining(), m.font_body, 650, ctx.tok.ink_primary, winrust_ui::TextAlign::Center, false);
    draw_button(ctx, inc_id, inc_r, "+30m", ButtonKind::Secondary, !state.locked);
}
