//! Studio Tab 0 — Appearance & Theme (`sub 0`: Presets + custom snapshots + share drawer with
//! Pre-Import Diff; `sub 1`: Unified AutoDark with 4-swatch Fixed grid, 24h timeline bar,
//! city solar picker, surface, opacity, OLED & live WCAG contrast auto-fix).

use super::*;
use winrust_common::{
    autodark::{self, AutoDarkMode, ScheduleKind},
    ipc::StudioAnchor,
    profile::{self, PRESETS, WorkspacePreset},
    style::{self as st, ALL, Corners, PALS, Style},
};
use winrust_ui::{
    TextAlign, contrast_ratio,
    layout::{FlexCol, FlexRow, RectI, grid_cells, grid_total_height},
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_card_shell, draw_chip_button,
        draw_color_swatch_card, draw_day_night_pair_row, draw_diff_row, draw_preset_card_ex,
        draw_section_header, draw_segmented_row, draw_slider_row, draw_switch_tile,
        draw_timeline_bar, row_cells,
    },
};

fn preset_preview(p: WorkspacePreset) -> (u32, u32, bool, bool) {
    match p {
        WorkspacePreset::Win11Pro => (PALS[3].bg, PALS[3].accent, false, false),
        WorkspacePreset::FloatingDock => (PALS[1].bg, PALS[1].accent, true, false),
        WorkspacePreset::DevTopbar => (PALS[0].bg, PALS[0].accent, false, true),
        WorkspacePreset::OledStealth => (0x000A_0A0C, PALS[3].accent, false, false),
    }
}

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol, sub: usize) {
    if sub == 1 {
        draw_theme_and_surface(state, ctx, col);
    } else {
        draw_presets(state, ctx, col);
    }
}

fn draw_presets(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let hdr_h = m.px(28);
    let preset_h = m.px(88);
    let custom_list = profile::list_custom_presets();
    let total_cards = PRESETS.len() + custom_list.len();
    let grid_h = grid_total_height(2, preset_h, m.gap_row, total_cards);

    let err_h = if state.share_error.is_some() { m.px(24) + m.gap_row } else { 0 };
    let diff_h = if state.pending_import.is_some() { m.px(24) + 5 * m.px(22) + m.ctrl_h + m.gap_row * 2 } else { 0 };
    let drawer_h = if state.share_drawer_open { m.ctrl_h + m.gap_row + err_h + diff_h } else { 0 };
    let total_h = m.pad_card * 2 + hdr_h + m.gap_row + drawer_h + grid_h;
    let card = col.next(total_h);
    draw_card_shell(ctx, card, state.is_highlighted(StudioAnchor::Appearance));
    let mut inner = FlexCol::new(card.inset(m.pad_card, m.pad_card), m.gap_row);

    let hr = inner.next(hdr_h);
    let (h_left, h_btns) = hr.split_right(m.px(248), m.px(8));
    draw_section_header(ctx, h_left, '\u{E8F1}', t!("Пресеты рабочего пространства", "Workspace Presets", zh: "工作区一键预设"), None);
    let (save_r, share_r) = h_btns.split_left(m.px(126), m.px(6));
    state.bind(1008, StudioAction::SaveCustomPreset);
    draw_button(ctx, 1008, save_r, t!("+ Сохранить мой", "+ Save Preset", zh: "+ 存为我的方案"), ButtonKind::Secondary, !state.locked);
    state.bind(1009, StudioAction::ToggleShareDrawer);
    draw_button(
        ctx,
        1009,
        share_r,
        if state.share_drawer_open { t!("Профиль ▴", "Backup ▴", zh: "备份与分享 ▴") } else { t!("Профиль ▾", "Backup ▾", zh: "备份与分享 ▾") },
        ButtonKind::Subtle,
        true,
    );

    if state.share_drawer_open {
        let br = inner.next(m.ctrl_h);
        let btns = row_cells(br, 4, m.px(6));
        let acts = [
            (1010, t!("Экспорт", "Export", zh: "导出 .wrprofile"), ButtonKind::Secondary, StudioAction::ExportProfile),
            (1011, t!("Импорт", "Import", zh: "导入文件"), ButtonKind::Secondary, StudioAction::ImportProfile),
            (1012, t!("Копировать код", "Copy Code", zh: "复制分享码"), ButtonKind::Secondary, StudioAction::CopyShareCode),
            (1013, t!("Вставить код", "Verify Code", zh: "粘贴校验"), ButtonKind::Primary, StudioAction::PasteShareCode),
        ];
        for (&c, (id, lbl, kind, act)) in btns.iter().zip(acts) {
            let enabled = matches!(act, StudioAction::ExportProfile | StudioAction::CopyShareCode) || !state.locked;
            state.bind(id, act);
            draw_button(ctx, id, c, lbl, kind, enabled);
        }
        if let Some(err) = state.share_error.clone() {
            let er = inner.next(m.px(24));
            ctx.cv.text(&format!("⚠ {err}"), er.inset(m.px(8), 0), m.font_caption, 600, ctx.tok.bad, TextAlign::Left, false);
        }
        if let Some((source, snap)) = state.pending_import.clone() {
            let box_h = m.px(24) + 5 * m.px(22) + m.ctrl_h + m.gap_row;
            let dr = inner.next(box_h);
            ctx.cv.round_box(dr, m.radius_ctrl, Some(ctx.tok.bg_input), Some((ctx.tok.good, 1.2)));
            let mut dc = FlexCol::new(dr.inset(m.px(6), m.px(4)), m.px(2));
            let hdr = dc.next(m.px(20));
            ctx.cv.text(&tf!("✓ {} — предпросмотр изменений", "✓ {} — Review Changes", zh: "✓ 校验通过（{}）— 导入前差异对比", source), hdr.inset(m.px(6), 0), m.font_caption, 650, ctx.tok.good, TextAlign::Left, false);
            draw_diff_row(ctx, dc.next(m.px(20)), t!("Стиль", "Style", zh: "外观风格"), style_name(st::bar_style()), style_name(snap.style));
            draw_diff_row(ctx, dc.next(m.px(20)), t!("Прозрачность", "Opacity", zh: "不透明度"), &format!("{}%", st::bar_opacity()), &format!("{}%", snap.opacity));
            draw_diff_row(ctx, dc.next(m.px(20)), t!("Край экрана", "Edge", zh: "停靠边缘"), side_name(st::side()), side_name(snap.side));
            draw_diff_row(ctx, dc.next(m.px(20)), t!("Капсула", "Floating", zh: "悬浮胶囊"), if st::floating() { "On" } else { "Off" }, if snap.floating { "On" } else { "Off" });
            draw_diff_row(ctx, dc.next(m.px(20)), "AutoDark", autodark::config().mode.name(), snap.autodark.mode.name());
            let act_r = dc.next(m.ctrl_h);
            let (cancel_r, apply_r) = act_r.split_right(m.px(108), m.px(6));
            let (_, cr) = cancel_r.split_right(m.px(74), 0);
            state.bind(1015, StudioAction::CancelImportProfile);
            state.bind(1014, StudioAction::ConfirmImportProfile);
            draw_button(ctx, 1015, cr, t!("Отмена", "Cancel", zh: "取消"), ButtonKind::Subtle, true);
            draw_button(ctx, 1014, apply_r, t!("Применить", "Confirm Apply", zh: "确认应用"), ButtonKind::Primary, !state.locked);
        }
    }

    let cur_style = st::bar_style();
    let cur_float = st::floating();
    let gr = inner.next(grid_h);
    let cells = grid_cells(gr, 2, preset_h, m.gap_row, m.gap_row, total_cards);
    for (idx, (&preset, &cell)) in PRESETS.iter().zip(cells.iter()).enumerate() {
        let id = 1000 + idx as u32;
        let (pbg, pacc, pfloat, ptop) = preset_preview(preset);
        let active = match preset {
            WorkspacePreset::FloatingDock => cur_style == Style::Dock && cur_float,
            WorkspacePreset::DevTopbar => cur_style == Style::Normal && st::side() == Side::Top,
            WorkspacePreset::OledStealth => cur_style == Style::Win11Dark && crate::opt(Opt::DimIdle) != 0,
            WorkspacePreset::Win11Pro => cur_style == Style::Win11Dark && !cur_float && crate::opt(Opt::DimIdle) == 0,
        };
        state.bind(id, StudioAction::ApplyPreset(preset));
        draw_preset_card_ex(ctx, id, cell, preset.title(), preset.subtitle(), pbg, pacc, pfloat, ptop, active, !state.locked, None, None);
    }
    for (ci, cp) in custom_list.into_iter().enumerate() {
        let cell = cells[PRESETS.len() + ci];
        let apply_id = 1020 + (ci as u32) * 2;
        let del_id = apply_id + 1;
        let s_idx = ALL.iter().position(|&s| s == cp.snapshot.style).unwrap_or(3);
        let pbg = PALS[s_idx].bg;
        let pacc = PALS[s_idx].accent;
        let pfloat = cp.snapshot.floating;
        let ptop = cp.snapshot.side == Side::Top;
        let active = cur_style == cp.snapshot.style && cur_float == pfloat && st::side() == cp.snapshot.side && st::bar_opacity() == cp.snapshot.opacity;
        state.bind(apply_id, StudioAction::ApplyCustomPreset(cp.id.clone()));
        state.bind(del_id, StudioAction::DeleteCustomPreset(cp.id));
        draw_preset_card_ex(
            ctx,
            apply_id,
            cell,
            &cp.name,
            &cp.subtitle,
            pbg,
            pacc,
            pfloat,
            ptop,
            active,
            !state.locked,
            Some(t!("Мой", "Mine", zh: "我的")),
            Some(del_id),
        );
    }
    state.note_anchor(StudioAnchor::Appearance, card.top);
}

fn draw_theme_and_surface(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(46);

    let ad = autodark::config();
    let mode_idx = match ad.mode {
        AutoDarkMode::Fixed => 0,
        AutoDarkMode::FollowSystem => 1,
        AutoDarkMode::Schedule => 2,
    };
    let is_fixed = ad.mode == AutoDarkMode::Fixed;
    let is_sched = ad.mode == AutoDarkMode::Schedule;
    let time_invalid = is_sched && ad.schedule_kind == ScheduleKind::Custom && autodark::schedule_span_too_short(ad.light_mins, ad.dark_mins);

    let mut ad_heights = vec![row_h];
    if is_fixed {
        ad_heights.push(m.px(40));
    } else {
        ad_heights.push(m.px(66));
    }
    if is_sched {
        ad_heights.push(row_h);
        if ad.schedule_kind == ScheduleKind::Custom {
            ad_heights.push(row_h);
            ad_heights.push(row_h);
            ad_heights.push(m.px(20));
        } else {
            ad_heights.push(m.ctrl_h);
            ad_heights.push(m.px(22));
        }
    }
    ad_heights.push(tile_h);

    let ov_badge = (autodark::manual_override_active() && !is_fixed).then_some((
        t!("Временно", "Override", zh: "临时覆盖"),
        ctx.tok.warn,
    ));
    let ad_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::AutoDark),
        ('\u{E793}', t!("Тема и AutoDark", "Theme & AutoDark", zh: "智能深浅色 (AutoDark)"), ov_badge),
        &ad_heights,
        |ctx, inner| {
            state.bind(1100, StudioAction::SetAutoDarkMode(AutoDarkMode::Fixed));
            state.bind(1101, StudioAction::SetAutoDarkMode(AutoDarkMode::FollowSystem));
            state.bind(1102, StudioAction::SetAutoDarkMode(AutoDarkMode::Schedule));
            draw_segmented_row(
                ctx,
                1100,
                inner.next(row_h),
                t!("Режим", "Mode", zh: "切换方式"),
                "",
                &[
                    t!("Фикс.", "Fixed", zh: "固定风格"),
                    t!("Система", "System", zh: "跟随系统"),
                    t!("График", "Schedule", zh: "按时间自动"),
                ],
                mode_idx,
            );

            if is_fixed {
                let cur_style = st::bar_style();
                let sr = inner.next(m.px(40)).inset(m.px(8), 0);
                let cells = row_cells(sr, 4, m.px(8));
                let names = [
                    t!("Графит", "Normal", zh: "石墨专业暗"),
                    t!("Док", "Dock", zh: "悬浮毛玻璃"),
                    t!("Win11 Светл.", "Win11 Light", zh: "Win11 浅色"),
                    t!("Win11 Тёмн.", "Win11 Dark", zh: "Win11 深色"),
                ];
                for (i, (&s, &cell)) in ALL.iter().zip(cells.iter()).enumerate() {
                    let id = 1200 + i as u32;
                    state.bind(id, StudioAction::SetStyle(s));
                    draw_color_swatch_card(ctx, id, cell, names[i], PALS[i].bg, PALS[i].accent, cur_style == s, !state.locked);
                }
            } else {
                let day_idx = ALL.iter().position(|&s| s == ad.day_style).unwrap_or(2);
                let night_idx = ALL.iter().position(|&s| s == ad.night_style).unwrap_or(3);
                let is_night = !st::bar_style().light();
                state.bind(1110, StudioAction::CycleDayStyle);
                state.bind(1111, StudioAction::CycleNightStyle);
                draw_day_night_pair_row(
                    ctx,
                    1110,
                    1111,
                    inner.next(m.px(66)),
                    t!("День", "Day", zh: "日间外观"),
                    style_name(ad.day_style),
                    PALS[day_idx].bg,
                    PALS[day_idx].accent,
                    t!("Ночь", "Night", zh: "夜间外观"),
                    style_name(ad.night_style),
                    PALS[night_idx].bg,
                    PALS[night_idx].accent,
                    t!("Сейчас", "LIVE", zh: "生效"),
                    is_night,
                );
            }

            if is_sched {
                let sk_idx = usize::from(ad.schedule_kind == ScheduleKind::SunriseSunset);
                state.bind(1120, StudioAction::SetScheduleKind(ScheduleKind::Custom));
                state.bind(1121, StudioAction::SetScheduleKind(ScheduleKind::SunriseSunset));
                draw_segmented_row(
                    ctx,
                    1120,
                    inner.next(row_h),
                    t!("Источник", "Source", zh: "时间来源"),
                    "",
                    &[t!("Своё время", "Custom", zh: "自定义时刻"), t!("Солнце", "Sun", zh: "本地日出日落")],
                    sk_idx,
                );
                if ad.schedule_kind == ScheduleKind::Custom {
                    draw_time_stepper(state, ctx, 1130, 1131, inner.next(row_h), t!("Начало дня", "Day Start", zh: "日间时刻"), &autodark::format_hhmm(ad.light_mins), StudioAction::StepLightMins(-30), StudioAction::StepLightMins(30));
                    draw_time_stepper(state, ctx, 1132, 1133, inner.next(row_h), t!("Начало ночи", "Night Start", zh: "夜间时刻"), &autodark::format_hhmm(ad.dark_mins), StudioAction::StepDarkMins(-30), StudioAction::StepDarkMins(30));
                    let tr = inner.next(m.px(20)).inset(m.px(12), 0);
                    if time_invalid {
                        ctx.cv.text(t!("⚠ Интервал между переключениями < 1 часа", "⚠ Light and Dark times must be at least 1 hour apart", zh: "⚠ 切换时间间隔需至少 1 小时"), tr, m.font_caption, 600, ctx.tok.bad, TextAlign::Left, false);
                    } else {
                        draw_timeline_bar(ctx, tr, ad.light_mins, ad.dark_mins);
                    }
                } else {
                    let cities = [
                        (399i16, t!("Пекин 39.9°", "Beijing 39.9°", zh: "北京 39.9°")),
                        (312, t!("Шанхай 31.2°", "Shanghai 31.2°", zh: "上海 31.2°")),
                        (231, t!("Гуанчжоу 23.1°", "Guangzhou 23.1°", zh: "广州 23.1°")),
                        (350, t!("Стандарт 35°", "Standard 35°", zh: "标准 35°")),
                    ];
                    let cr = row_cells(inner.next(m.ctrl_h).inset(m.px(10), 0), 4, m.px(6));
                    for (i, &(lat, lbl)) in cities.iter().enumerate() {
                        let id = 1134 + i as u32;
                        state.bind(id, StudioAction::SetSunLat(lat));
                        draw_chip_button(ctx, id, cr[i], lbl, (ad.sun_lat_x10 - lat).abs() <= 5, !state.locked);
                    }
                    let (_, doy) = autodark::local_clock_now();
                    let (rise, set) = ad.effective_bounds(doy);
                    let note = tf!("Рассвет {} · закат {}", "Sunrise {} · Sunset {}", zh: "今日推算：日出 {} · 日落 {}", autodark::format_hhmm(rise), autodark::format_hhmm(set));
                    ctx.cv.text(&note, inner.next(m.px(22)).inset(m.px(12), 0), m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, false);
                }
            }

            let tr = inner.next(tile_h);
            let sw_t = state.switch_val(1140, ad.sync_global_apps);
            state.bind(1140, StudioAction::ToggleSyncGlobalApps);
            if !is_fixed {
                let cells = row_cells(tr, 2, m.gap_row);
                draw_switch_tile(ctx, 1140, cells[0], t!("Синхронизация с Windows", "Sync Windows Theme", zh: "同步 Windows 深浅色"), t!("Меняет тему системы и приложений", "Updates OS & apps theme", zh: "联动系统与应用外观"), ad.sync_global_apps, sw_t, !state.locked);
                state.bind(1141, StudioAction::ToggleAutoDarkOverride);
                let ov_lbl = if autodark::manual_override_active() {
                    t!("Сбросить временную тему", "Clear Override", zh: "解除临时日夜覆盖")
                } else {
                    t!("Временно переключить тему", "Quick Flip Now", zh: "临时切换一次日夜")
                };
                draw_button(ctx, 1141, cells[1], ov_lbl, ButtonKind::Secondary, !state.locked);
            } else {
                draw_switch_tile(ctx, 1140, tr, t!("Синхронизация с Windows", "Sync Windows Theme", zh: "同步 Windows 深浅色"), t!("Меняет тему системы и приложений", "Updates OS & apps theme", zh: "联动系统与应用外观"), ad.sync_global_apps, sw_t, !state.locked);
            }
        },
    );
    state.note_anchor(StudioAnchor::AutoDark, ad_card.top);

    // 2. Surface, Opacity, OLED & live WCAG Contrast Auto-Fix
    let op = st::bar_opacity();
    let corner_idx = match st::corners() {
        Corners::Style => 0,
        Corners::Round => 1,
        Corners::Square => 2,
    };
    let dim_on = crate::dim::enabled();
    let mut s_heights = vec![row_h, row_h, tile_h, tile_h];
    if dim_on {
        s_heights.push(row_h);
        s_heights.push(row_h);
    }
    s_heights.push(m.ctrl_h);

    draw_card_block(
        ctx,
        col,
        false,
        ('\u{E790}', t!("Поверхность и цвета", "Surface & Colors", zh: "表面材质、透明度与护眼配色"), None),
        &s_heights,
        |ctx, inner| {
            state.bind(1210, StudioAction::StepOpacity(-5));
            state.bind(1211, StudioAction::StepOpacity(0));
            state.bind(1212, StudioAction::StepOpacity(5));
            let track_r = draw_slider_row(ctx, 1210, 1211, 1212, inner.next(row_h), t!("Непрозрачность", "Bar Opacity", zh: "任务栏不透明度"), "", &format!("{op}%"), op as f32 / 100.0);
            state.slider_tracks.push((1211, track_r));

            state.bind(1220, StudioAction::SetCorners(Corners::Style));
            state.bind(1221, StudioAction::SetCorners(Corners::Round));
            state.bind(1222, StudioAction::SetCorners(Corners::Square));
            draw_segmented_row(ctx, 1220, inner.next(row_h), t!("Углы", "Corners", zh: "圆角风格"), "", &[t!("Тема", "Theme", zh: "随主题"), t!("Скругл.", "Round", zh: "圆角"), t!("Прямые", "Square", zh: "直角")], corner_idx);

            let c1 = row_cells(inner.next(tile_h), 2, m.gap_row);
            let flat = crate::opt(Opt::FlatBar) != 0;
            let flat_t = state.switch_val(1230, flat);
            state.bind(1230, StudioAction::ToggleOpt(Opt::FlatBar));
            draw_switch_tile(ctx, 1230, c1[0], t!("Плоская панель", "Flat Bar", zh: "扁平无边框"), "", flat, flat_t, !state.locked);

            let glass = crate::opt(Opt::PreviewGlass) != 0;
            let glass_t = state.switch_val(1231, glass);
            state.bind(1231, StudioAction::ToggleOpt(Opt::PreviewGlass));
            draw_switch_tile(ctx, 1231, c1[1], t!("Стеклянное превью", "Glass Previews", zh: "缩略图玻璃背景"), "", glass, glass_t, !state.locked);

            let dim_t = state.switch_val(1232, dim_on);
            state.bind(1232, StudioAction::ToggleOpt(Opt::DimIdle));
            draw_switch_tile(ctx, 1232, inner.next(tile_h), t!("OLED затемнение при простое", "OLED Idle Dimming", zh: "OLED 空闲暗化"), t!("Защита от выгорания", "Helps prevent burn-in", zh: "空闲自动降亮防烧屏"), dim_on, dim_t, !state.locked);

            if dim_on {
                let strengths = crate::dim::STRENGTH_CHOICES;
                let s_idx = strengths.iter().position(|&v| v == crate::dim::strength()).unwrap_or(2);
                let labels: Vec<String> = strengths.iter().map(|v| format!("{v}%")).collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                for (i, &val) in strengths.iter().enumerate() {
                    state.bind(1240 + i as u32, StudioAction::SetDimStrength(val));
                }
                draw_segmented_row(ctx, 1240, inner.next(row_h), t!("Сила", "Strength", zh: "降亮强度"), "", &refs, s_idx);

                let delays = crate::dim::DELAY_CHOICES;
                let d_idx = delays.iter().position(|&(k, _)| k == crate::dim::delay_opt()).unwrap_or(1);
                let d_labels: Vec<String> = delays.iter().map(|&(_, ms)| if ms == 0 { "0s".into() } else { format!("{:.1}s", ms as f32 / 1000.0) }).collect();
                let d_refs: Vec<&str> = d_labels.iter().map(String::as_str).collect();
                for (i, &(opt_v, _)) in delays.iter().enumerate() {
                    state.bind(1250 + i as u32, StudioAction::SetDimDelay(opt_v));
                }
                draw_segmented_row(ctx, 1250, inner.next(row_h), t!("Задержка", "Delay", zh: "触发延迟"), "", &d_refs, d_idx);
            }

            let p = st::pal();
            let cr = contrast_ratio(p.accent, p.bg);
            let low_cr = cr < 4.5;
            let mut crow = FlexRow::new(inner.next(m.ctrl_h), m.px(6));
            if low_cr {
                let fix_r = crow.take_right(m.px(94));
                state.bind(1263, StudioAction::FixColorContrast);
                draw_button(ctx, 1263, fix_r, t!("Исправ. AA", "Auto Fix", zh: "自动修正"), ButtonKind::Primary, !state.locked);
            }
            let badge_r = crow.take_right(m.px(64));
            let badge_txt = if low_cr { format!("⚠ {cr:.1}:1") } else { format!("✓ {cr:.1}:1") };
            ctx.cv.text(&badge_txt, badge_r, m.font_caption, 650, if low_cr { ctx.tok.warn } else { ctx.tok.good }, TextAlign::Center, false);

            let btns = row_cells(crow.remaining(), 3, m.px(6));
            state.bind(1260, StudioAction::PickColor(0));
            state.bind(1261, StudioAction::PickColor(4));
            state.bind(1262, StudioAction::ResetColors);
            draw_button(ctx, 1260, btns[0], &format!("{} {}", t!("Фон", "BG", zh: "背景"), hex_rgb(p.bg)), ButtonKind::Secondary, !state.locked);
            draw_button(ctx, 1261, btns[1], &format!("{} {}", t!("Акцент", "Accent", zh: "强调"), hex_rgb(p.accent)), ButtonKind::Secondary, !state.locked);
            draw_button(ctx, 1262, btns[2], t!("Сброс", "Reset", zh: "恢复默认"), ButtonKind::Subtle, !state.locked);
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
