//! Studio Tab 5 — Habits, Location, Language & System:
//! - Windows modes, then window grouping & mouse wheel/middle-click habits.
//! - Language (Chinese & English only), unified Location city picker (shared by AutoDark
//!   Sunrise/Sunset & Start Menu Weather), font scale, and collapsible Advanced & Reset drawer.

use super::*;
use crate::startup::privilege;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use winrust_common::{
    Lang,
    autodark::{self, ScheduleKind},
    ipc::StudioAnchor,
};
use winrust_ui::{
    TextAlign,
    layout::{FlexCol, FlexRow, grid_cells, grid_total_height},
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_chip_button, draw_expander_row, draw_search_input,
        draw_segmented_row, draw_switch_tile, row_cells,
    },
};

pub(super) fn admin_label() -> &'static str {
    t!("Запуск от имени администратора", "Run as administrator", zh: "以管理员身份运行", tw: "以系統管理員身分執行", ja: "管理者として実行")
}

type TaskResult = Result<Option<bool>, String>;

/// The installed logon task owns this setting. Keep its last confirmed value during UAC,
/// independent of resets, undo and the token of the running bar.
#[derive(Default)]
pub(super) struct LoginTask {
    queried: bool,
    enabled: Option<bool>,
    pending: Option<Receiver<TaskResult>>,
    error: Option<String>,
}

impl LoginTask {
    pub(super) fn busy(&self) -> bool { self.pending.is_some() }

    fn start(&mut self, work: impl FnOnce() -> TaskResult + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.error = None;
        crate::shared::spawn(move || { let _ = tx.send(work()); });
    }

    pub(super) fn toggle(&mut self) {
        if let Some(old) = self.enabled && !self.busy() {
            self.start(move || privilege::change(!old).map(|()| Some(!old)));
        }
    }

    /// Called by the live window only. Painting headless scenes never opens Task Scheduler.
    pub(super) fn update(&mut self, visible: bool) {
        if visible && !self.queried {
            self.queried = true;
            self.start(|| Ok(privilege::configured()));
        }
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.error = Some(t!("Задача входа недоступна", "Could not access the logon task", zh: "无法访问登录任务", tw: "無法存取登入工作").into());
            }
            Ok(Err(msg)) => self.error = Some(msg),
            Ok(Ok(value)) => self.enabled = value,
        }
        self.pending = None;
    }

    fn subtitle(&self) -> &str {
        if let Some(error) = &self.error {
            error
        } else if self.busy() && self.enabled.is_some() {
            t!("Сохранение…", "Saving…", zh: "正在保存…", tw: "正在儲存…", ja: "保存中…")
        } else if self.busy() || !self.queried {
            t!("Проверка задачи входа…", "Checking the logon task…", zh: "正在读取登录任务…", tw: "正在讀取登入工作…")
        } else if self.enabled.is_none() {
            t!("Нужна задача входа системной установки", "Requires a machine-wide logon task", zh: "仅支持已配置登录任务的机器版", tw: "僅支援已設定登入工作的全機版")
        } else {
            t!("Вступит в силу при следующем входе", "Takes effect at next sign-in", zh: "下次登录 Windows 时生效", tw: "下次登入 Windows 時生效")
        }
    }
}

const ADMIN_SWITCH: u32 = 5181;

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    windows_modes::draw(state, ctx, col);
    draw_habits_card(state, ctx, col);
    draw_system_card(state, ctx, col);
}

fn draw_habits_card(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(46);

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Interaction),
        ('\u{E962}', t!("Окна и мышь", "Window & Mouse Habits", zh: "窗口与鼠标习惯", tw: "視窗與滑鼠習慣"), None),
        &[tile_h, row_h, row_h],
        |ctx, inner| {
            let cells = row_cells(inner.next(tile_h), 2, m.gap_row);
            let nc = state.view().opt(Opt::NeverCombine) != 0;
            let nc_t = state.switch_val(4000, nc);
            state.bind(4000, StudioAction::ToggleOpt(Opt::NeverCombine));
            draw_switch_tile(
                ctx,
                4000,
                cells[0],
                t!("Не группировать окна", "Never Combine", zh: "从不合并同应用窗口"),
                "",
                nc,
                nc_t,
                !state.locked,
            );

            let wh_b = state.view().opt(Opt::WheelBright) != 0;
            let wb_t = state.switch_val(4040, wh_b);
            state.bind(4040, StudioAction::ToggleOpt(Opt::WheelBright));
            draw_switch_tile(
                ctx,
                4040,
                cells[1],
                t!("Колесо: яркость/звук", "Wheel Bright/Volume", zh: "滚轮调亮度 / 音量"),
                t!("Слева ярк. · справа звук", "Left bright · right vol", zh: "左侧亮度 · 右侧音量"),
                wh_b,
                wb_t,
                !state.locked,
            );

            let mid = state.view().opt(Opt::MidNew).min(2) as usize;
            for i in 0..3u32 {
                state.bind(4020 + i, StudioAction::SetOpt(Opt::MidNew, i));
            }
            draw_segmented_row(
                ctx,
                4020,
                inner.next(row_h),
                t!("Средний клик", "Middle Click App", zh: "鼠标中键点击应用"),
                "",
                &[t!("Закрыть", "Close", zh: "关闭窗口"), t!("Новое", "New", zh: "新开实例"), t!("Нет", "None", zh: "无动作")],
                mid,
            );

            let gc = state.view().opt(Opt::GroupClick).min(2) as usize;
            for i in 0..3u32 {
                state.bind(4030 + i, StudioAction::SetOpt(Opt::GroupClick, i));
            }
            draw_segmented_row(
                ctx,
                4030,
                inner.next(row_h),
                t!("Клик по группе", "Click Window Group", zh: "点击多窗口分组"),
                "",
                &[t!("Превью", "Preview", zh: "弹出预览"), t!("Сверн.", "Min", zh: "最小化"), t!("Цикл", "Cycle", zh: "轮换聚焦")],
                gc,
            );
        },
    );
    state.note_anchor(StudioAnchor::Interaction, card.top);
}

fn draw_system_card(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let hc = ctx.tok.high_contrast;
    let rm = state.view().reduced_motion;
    let show_notice = hc || rm;

    let loc_q = state.location_input.trim().to_string();
    let mut loc_candidates = Vec::new();
    let mut loc_searching = false;
    let mut loc_err: Option<&'static str> = None;
    if !loc_q.is_empty() {
        loc_candidates = crate::weather::search_offline(&loc_q, 4);
        let (searching, online, err) = crate::weather::geocode_results_for(&loc_q);
        loc_searching = searching;
        loc_err = err;
        for c in online {
            if loc_candidates.len() >= 4 { break; }
            if !loc_candidates.iter().any(|x| x.name.eq_ignore_ascii_case(&c.name)) {
                loc_candidates.push(c);
            }
        }
    }
    let show_cand_row = !loc_q.is_empty();
    let cand_h = if !loc_candidates.is_empty() {
        grid_total_height(2, m.ctrl_h, m.px(6), loc_candidates.len())
    } else {
        m.px(22)
    };

    let alive = state.view().live.alive;
    let mem_mb = state.view().live.mem_mb;
    let badge_txt = if alive {
        if mem_mb > 0.1 {
            tf!("Защита · {mem_mb:.1} MB", "Protected · {mem_mb:.1} MB", zh: "保护中 · {mem_mb:.1} MB")
        } else {
            t!("Защита активна", "Protected", zh: "保护运行中").to_string()
        }
    } else {
        t!("Защита на паузе", "Paused", zh: "保护已暂停").to_string()
    };
    let badge_col = if alive { ctx.tok.good } else { ctx.tok.warn };

    let mut heights = Vec::new();
    if show_notice {
        heights.push(m.px(22));
    }
    heights.extend([row_h, m.px(20), m.ctrl_h]);
    if show_cand_row {
        heights.push(cand_h);
    }
    heights.extend([row_h, m.px(32)]);
    if state.expand_system {
        heights.extend([row_h, m.px(48), m.px(40), m.ctrl_h]);
    }

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::SystemSafety),
        ('\u{E713}', t!("Язык, город и система", "Language, Location & System", zh: "语言、位置与系统", tw: "語言、位置與系統"), Some((badge_txt.as_str(), badge_col))),
        &heights,
        |ctx, inner| {
            if show_notice {
                let msg = match (hc, rm) {
                    (true, true) => t!("Включены высокий контраст и уменьшение анимации", "High Contrast & Reduced Motion active", zh: "已启用高对比度与减弱动画"),
                    (true, false) => t!("Включён режим высокого контраста", "High Contrast active", zh: "已启用高对比度外观"),
                    _ => t!("Включено уменьшение анимации", "Reduced Motion active", zh: "已减弱动态效果"),
                };
                ctx.cv.text(msg, inner.next(m.px(22)).inset(m.px(8), 0), m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);
            }

            // Language: Chinese & English only
            let lang_idx = usize::from(state.view().lang != Lang::Zh);
            state.bind(5100, StudioAction::SetLang(Lang::Zh));
            state.bind(5101, StudioAction::SetLang(Lang::En));
            draw_segmented_row(
                ctx,
                5100,
                inner.next(row_h),
                t!("Язык интерфейса", "Language", zh: "显示语言"),
                "",
                &["简体中文", "English"],
                lang_idx,
            );

            // Unified Location driving both AutoDark Sunrise/Sunset and Start Menu Weather
            let loc_name = state.view().location_name.clone();
            let sun_cfg = autodark::AutoDarkConfig {
                schedule_kind: ScheduleKind::SunriseSunset,
                sun_lat_x10: state.view().location_lat_x10,
                ..state.view().auto.clone()
            };
            let (rise, set) = sun_cfg.effective_bounds(state.view().live.day);
            let loc_hdr = inner.next(m.px(20)).inset(m.px(6), 0);
            let (loc_l, loc_r) = loc_hdr.split_right(m.px(164), m.px(8));
            let loc_title = tf!(
                "Город (сейчас: {})",
                "Location (current: {})",
                zh: "所在位置（当前：{}）",
                loc_name
            );
            ctx.cv.text(&loc_title, loc_l, m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);
            let sun_txt = tf!(
                "☀ {} · 🌙 {}",
                "☀ {} · 🌙 {}",
                zh: "日出 {} · 日落 {}",
                autodark::format_hhmm(rise),
                autodark::format_hhmm(set)
            );
            ctx.cv.text(&sun_txt, loc_r, m.font_caption, 550, ctx.tok.ink_secondary, TextAlign::Right, false);

            let (search_r, apply_r) = inner.next(m.ctrl_h).split_right(m.px(108), m.px(6));
            state.bind(5105, StudioAction::FocusLocationInput);
            state.bind(5106, StudioAction::ClearLocationInput);
            draw_search_input(
                ctx,
                5105,
                Some(5106),
                search_r,
                &state.location_input,
                t!("Введите город (напр. Токио)…", "Type any city (e.g. Suzhou, Tokyo)…", zh: "输入任意城市名（如 广州、苏州、Tokyo）…"),
                state.active_input == ActiveInput::LocationInput,
            );
            state.bind(5107, StudioAction::SubmitLocationInput);
            draw_button(
                ctx,
                5107,
                apply_r,
                t!("Найти", "Search / Set", zh: "搜索 / 应用"),
                ButtonKind::Secondary,
                !state.locked && !loc_q.is_empty(),
            );

            if show_cand_row {
                if !loc_candidates.is_empty() {
                    let cand_r = inner.next(cand_h);
                    let ccells = grid_cells(cand_r, 2, m.ctrl_h, m.px(6), m.px(6), loc_candidates.len());
                    for (i, (cand, &cell)) in loc_candidates.iter().zip(ccells.iter()).enumerate() {
                        let id = 5120 + i as u32;
                        let lbl = if cand.sub.is_empty() {
                            cand.name.clone()
                        } else {
                            format!("{} · {}", cand.name, cand.sub)
                        };
                        let act = if let Some(pidx) = cand.preset_idx {
                            StudioAction::SetLocation(pidx)
                        } else {
                            let lat_x100 = (cand.lat * 100.0).round().clamp(-9000.0, 9000.0) as i32;
                            let lon_x100 = (cand.lon * 100.0).round().clamp(-18000.0, 18000.0) as i32;
                            StudioAction::SetCustomLocation(cand.name.clone(), lat_x100, lon_x100)
                        };
                        state.bind(id, act);
                        draw_chip_button(ctx, id, cell, &lbl, false, !state.locked);
                    }
                } else {
                    let status_txt = if loc_searching {
                        tf!("Поиск «{}»…", "Searching \"{}\"…", zh: "正在联网查找「{}」…", loc_q)
                    } else if let Some(err) = loc_err {
                        err.to_string()
                    } else {
                        t!("Нажмите «Найти» для поиска в сети", "Click Search / Set to look up online", zh: "点击「搜索 / 应用」联网查找此城市").to_string()
                    };
                    ctx.cv.text(&status_txt, inner.next(cand_h).inset(m.px(6), 0), m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, false);
                }
            }

            let pcts = [85u32, 100, 110, 125];
            let cur_pct = match state.view().opt(Opt::FontPct) { 0 => 100, v => v };
            let p_idx = pcts.iter().position(|&v| v == cur_pct).unwrap_or(1);
            for (i, &v) in pcts.iter().enumerate() {
                state.bind(5010 + i as u32, StudioAction::SetOpt(Opt::FontPct, if v == 100 { 0 } else { v }));
            }
            draw_segmented_row(ctx, 5010, inner.next(row_h), t!("Масштаб текста", "Font Scale", zh: "界面字体缩放"), "", &["85%", "100%", "110%", "125%"], p_idx);

            state.bind(5150, StudioAction::ToggleExpand(3));
            draw_expander_row(
                ctx,
                5150,
                inner.next(m.px(32)),
                t!("Дополнительно и сброс", "Advanced & Reset", zh: "高级选项与出厂重置"),
                t!("Шрифт · права · сброс", "Font · admin · reset", zh: "字体 · 管理员 · 恢复默认"),
                state.expand_system,
            );

            if state.expand_system {
                let fonts = [
                    ("", t!("Сист.", "System", zh: "系统默认")),
                    ("Segoe UI Variable Text", "Variable"),
                    ("Microsoft YaHei UI", "YaHei"),
                    ("JetBrains Mono", "Mono"),
                ];
                let cur_font = state.view().font.as_str();
                let f_idx = fonts.iter().position(|&(k, _)| k.eq_ignore_ascii_case(cur_font)).unwrap_or(0);
                for (i, &(name, _)) in fonts.iter().enumerate() {
                    state.bind(5020 + i as u32, StudioAction::SetCustomFont(name.to_string()));
                }
                let f_refs: Vec<&str> = fonts.iter().map(|&(_, l)| l).collect();
                draw_segmented_row(ctx, 5020, inner.next(row_h), t!("Шрифт", "UI Font", zh: "界面字体"), "", &f_refs, f_idx);

                let on = state.login_task.enabled.unwrap_or(false);
                let enabled = !state.locked && state.pending_save.is_none() && state.login_task.enabled.is_some() && !state.login_task.busy();
                if enabled {
                    state.bind(ADMIN_SWITCH, StudioAction::ToggleRunAsAdmin);
                }
                let thumb = state.switch_val(ADMIN_SWITCH, on);
                draw_switch_tile(ctx, ADMIN_SWITCH, inner.next(m.px(48)), admin_label(), state.login_task.subtitle(), on, thumb, enabled);

                let desc_r = inner.next(m.px(40));
                ctx.cv.round_box(desc_r, m.radius_ctrl, Some(ctx.tok.bg_input), Some((ctx.tok.border_subtle, 1.0)));
                let mut row = FlexRow::new(desc_r.inset(m.px(10), m.px(6)), m.px(10));
                if !alive {
                    let en_lbl = t!("Включить", "Enable", zh: "开启保护");
                    let (ew, _) = ctx.cv.measure(en_lbl, m.font_caption, 600, 0, false);
                    let btn_w = (ew + m.px(22)).max(m.px(92)).min(row.remaining().w() / 2);
                    let btn_r = row.take_right(btn_w);
                    state.bind(5180, StudioAction::StartWatchdog);
                    draw_button(ctx, 5180, btn_r, en_lbl, ButtonKind::Primary, true);
                }
                let desc = if alive {
                    t!("При сбое панель автоматически перезапустится или вернёт панель Windows.", "If topbar crashes, recovery restarts it or restores Windows' taskbar.", zh: "进程异常退出时自动拉起或恢复 Windows 原生任务栏。")
                } else {
                    t!("Служба защиты не запущена. Включите её для стабильности.", "Recovery service is paused. Enable it to protect your taskbar.", zh: "保护服务未运行，建议开启以确保桌面稳定。")
                };
                ctx.cv.text(desc, row.remaining(), m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, true);

                let ra_id = 5201u32;
                let ra_armed = state.armed_confirm == Some(ra_id);
                state.bind(ra_id, StudioAction::ResetAll);
                draw_button(
                    ctx,
                    ra_id,
                    inner.next(m.ctrl_h),
                    if ra_armed {
                        t!("Нажмите ещё раз для сброса!", "Click again to factory reset!", zh: "再次点击确认恢复全部出厂默认！")
                    } else {
                        t!("Сбросить все настройки", "Factory Reset All Settings", zh: "恢复全部出厂默认")
                    },
                    if ra_armed { ButtonKind::ConfirmArmed } else { ButtonKind::Danger },
                    !state.locked && state.pending_save.is_none(),
                );
            }
        },
    );
    state.note_anchor(StudioAnchor::SystemSafety, card.top);
}

#[cfg(test)]
mod tests {
    use super::*;
    use winrust_ui::{UiRole, headless::audit_scene};

    fn check_switch(state: &mut StudioState, checked: bool, enabled: bool) {
        let tok = Tokens::for_style(Style::Win11Dark, false, 1.0, 100);
        let (_, audit) = audit_scene(&tok, 780, 520, |ctx| {
            render_studio(state, ctx);
            let node = ctx.focus.nodes().iter().find(|n| n.id == ADMIN_SWITCH).unwrap();
            assert_eq!(node.role, UiRole::Switch);
            assert_eq!(node.checked, Some(checked));
            assert_eq!(node.enabled, enabled);
        });
        assert!(audit.is_ok(), "{:?}", audit.violations);
        assert_eq!(matches!(state.actions.get(&ADMIN_SWITCH), Some(StudioAction::ToggleRunAsAdmin)), enabled);
    }

    #[test]
    fn admin_switch_requires_a_readable_task_and_waits_for_confirmation() {
        let mut state = StudioState { active_pillar: 5, expand_system: true, ..StudioState::default() };
        let tok = Tokens::for_style(Style::Win11Dark, false, 1.0, 100);
        state.pending_scroll_anchor = Some(StudioAnchor::SystemSafety);
        winrust_ui::render_offscreen(&tok, 780, 520, None, None, |ctx| render_studio(&mut state, ctx));
        state.login_task.queried = true;
        check_switch(&mut state, false, false);

        state.login_task.enabled = Some(true);
        state.locked = true;
        check_switch(&mut state, true, false);
        state.locked = false;
        check_switch(&mut state, true, true);

        let (tx, rx) = mpsc::channel();
        state.login_task.pending = Some(rx);
        state.login_task.update(false);
        check_switch(&mut state, true, false);
        tx.send(Err("cancelled".into())).unwrap();
        state.login_task.update(false);
        check_switch(&mut state, true, true);
        assert_eq!(state.login_task.subtitle(), "cancelled");

        let (tx, rx) = mpsc::channel();
        state.login_task.pending = Some(rx);
        state.login_task.error = None;
        tx.send(Ok(Some(false))).unwrap();
        state.login_task.update(false);
        check_switch(&mut state, false, true);
        assert!(state.undo_stack.is_empty());
    }
}
