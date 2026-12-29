//! Studio Tab 8 — System & Safety (`sub 0`: Accessibility, Font & 15 Languages;
//! `sub 1`: Crash recovery, logon task privileges and resets).

use super::*;
use crate::startup::privilege;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use winrust_common::{
    Lang,
    ipc::{self, StudioAnchor},
    style as st,
};
use winrust_ui::{
    TextAlign,
    layout::{FlexCol, FlexRow, grid_cells, grid_total_height},
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_chip_button, draw_segmented_row, draw_switch_tile,
        row_cells,
    },
};

pub(super) fn admin_label() -> &'static str {
    t!("Запуск от имени администратора", "Run as administrator", zh: "以管理员身份运行", tw: "以系統管理員身分執行", ja: "管理者として実行")
}

type TaskResult = Result<Option<bool>, String>;

/// The installed logon task owns this setting. Keep its last confirmed value during UAC,
/// independent of profile imports, resets, undo and the token of the running bar.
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
        // A refused thread drops the sender and is handled just like a failed worker.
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
            t!("Нужна установленная задача входа WinRust", "Requires an installed WinRust logon task", zh: "仅在已安装且可读取 WinRust 登录任务时可用", tw: "僅在已安裝且可讀取 WinRust 登入工作時可用")
        } else {
            t!("Изменения вступят в силу при следующем входе", "Changes take effect at next sign-in", zh: "更改将在下次登录 Windows 时生效", tw: "變更將於下次登入 Windows 時生效", ja: "次回のサインイン時に反映されます")
        }
    }
}

const ADMIN_SWITCH: u32 = 5181;

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol, sub: usize) {
    if sub == 1 {
        draw_safety(state, ctx, col);
    } else {
        draw_a11y(state, ctx, col);
    }
}

fn draw_a11y(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(44);
    let hc = st::high_contrast();
    let rm = !winrust_common::motion::enabled();
    let show_notice = hc || rm;

    let fonts = [
        ("", t!("По умолч.", "System", zh: "系统默认")),
        ("Segoe UI Variable Text", "Variable"),
        ("Microsoft YaHei UI", "YaHei"),
        ("JetBrains Mono", "Mono"),
    ];
    let cur_font = st::custom_ui_font().unwrap_or_default();
    let f_idx = fonts.iter().position(|&(k, _)| k.eq_ignore_ascii_case(&cur_font)).unwrap_or(0);

    let langs = [
        Lang::En, Lang::Ru, Lang::Zh, Lang::ZhTw, Lang::Ja, Lang::Ko,
        Lang::De, Lang::Fr, Lang::Es, Lang::Pt, Lang::Cs, Lang::Tr,
        Lang::Uk, Lang::Ar, Lang::Pl,
    ];
    let lang_grid_h = grid_total_height(3, m.ctrl_h, m.px(6), langs.len());

    let mut heights = Vec::new();
    if show_notice {
        heights.push(m.px(28));
    }
    heights.extend([row_h, row_h, tile_h, lang_grid_h]);

    draw_card_block(
        ctx,
        col,
        false,
        ('\u{E776}', t!("Доступность и язык", "Accessibility & Language", zh: "无障碍与语言"), None),
        &heights,
        |ctx, inner| {
            if show_notice {
                let msg = match (hc, rm) {
                    (true, true) => t!("Включены высокий контраст и уменьшение анимации", "High Contrast & Reduced Motion active", zh: "已启用高对比度与减弱动画"),
                    (true, false) => t!("Включён режим высокого контраста", "High Contrast active", zh: "已启用高对比度外观"),
                    _ => t!("Включено уменьшение анимации", "Reduced Motion active", zh: "已减弱动态效果"),
                };
                ctx.cv.text(msg, inner.next(m.px(28)).inset(m.px(10), 0), m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);
            }

            let pcts = [85u32, 100, 110, 125];
            let cur_pct = match crate::opt(Opt::FontPct) { 0 => 100, v => v };
            let p_idx = pcts.iter().position(|&v| v == cur_pct).unwrap_or(1);
            for (i, &v) in pcts.iter().enumerate() {
                state.bind(5010 + i as u32, StudioAction::SetOpt(Opt::FontPct, if v == 100 { 0 } else { v }));
            }
            draw_segmented_row(ctx, 5010, inner.next(row_h), t!("Масштаб текста", "Font Scale", zh: "界面字体缩放"), "", &["85%", "100%", "110%", "125%"], p_idx);

            for (i, &(name, _)) in fonts.iter().enumerate() {
                state.bind(5020 + i as u32, StudioAction::SetCustomFont(name.to_string()));
            }
            let f_refs: Vec<&str> = fonts.iter().map(|&(_, l)| l).collect();
            draw_segmented_row(ctx, 5020, inner.next(row_h), t!("Шрифт", "UI Font", zh: "界面字体族"), "", &f_refs, f_idx);

            let ic = crate::opt(Opt::NoIconContrast) == 0;
            let ic_t = state.switch_val(5000, ic);
            state.bind(5000, StudioAction::ToggleOpt(Opt::NoIconContrast));
            draw_switch_tile(ctx, 5000, inner.next(tile_h), t!("Коррекция контраста иконок", "Icon Contrast Boost", zh: "单色图标对比度自动增强"), t!("Автоинверсия под фон", "Adapts to bar surface", zh: "随深浅背景自动反色提亮"), ic, ic_t, !state.locked);

            let gr = inner.next(lang_grid_h);
            let cells = grid_cells(gr, 3, m.ctrl_h, m.px(6), m.px(6), langs.len());
            let cur_lang = lang!();
            for (i, (&l, &cell)) in langs.iter().zip(cells.iter()).enumerate() {
                let id = 5100 + i as u32;
                state.bind(id, StudioAction::SetLang(l));
                draw_button(ctx, id, cell, l.name(), if l == cur_lang { ButtonKind::Primary } else { ButtonKind::Secondary }, true);
            }
        },
    );
}

fn draw_safety(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let alive = ipc::reshell_is_alive();
    let mem_mb = winrust_common::proc::current_working_set_mb();
    let badge_txt = if alive {
        if mem_mb > 0.1 {
            tf!("Работает · {mem_mb:.1} MB", "Active · {mem_mb:.1} MB", zh: "运行中 · {mem_mb:.1} MB")
        } else {
            t!("Работает", "Active", zh: "运行中").to_string()
        }
    } else {
        t!("Защита на паузе", "Paused", zh: "保护已暂停").to_string()
    };
    let badge_col = if alive { ctx.tok.good } else { ctx.tok.warn };
    let chip_grid_h = grid_total_height(4, m.ctrl_h, m.px(6), 8);

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::SystemSafety),
        ('\u{E777}', t!("Защита и сброс", "Safety & Resets", zh: "崩溃自动保护与重置"), Some((badge_txt.as_str(), badge_col))),
        &[m.px(40), m.px(48), chip_grid_h, m.ctrl_h],
        |ctx, inner| {
            let desc_r = inner.next(m.px(40));
            ctx.cv.round_box(desc_r, m.radius_ctrl, Some(ctx.tok.bg_input), Some((ctx.tok.border_subtle, 1.0)));
            let mut row = FlexRow::new(desc_r.inset(m.px(10), m.px(6)), m.px(10));
            if !alive {
                let en_lbl = t!("Включить защиту", "Enable Recovery", zh: "一键开启保护");
                let (ew, _) = ctx.cv.measure(en_lbl, m.font_caption, 600, 0, false);
                let btn_w = (ew + m.px(24)).max(m.px(116)).min(row.remaining().w() / 2);
                let btn_r = row.take_right(btn_w);
                state.bind(5180, StudioAction::StartWatchdog);
                draw_button(ctx, 5180, btn_r, en_lbl, ButtonKind::Primary, true);
            }
            let desc = if alive {
                t!("При сбое процесса панель автоматически перезапустится или вернёт панель Windows.", "If topbar crashes, recovery automatically restarts it or restores Windows' taskbar.", zh: "进程异常退出时将在 5 秒内自动拉起或恢复 Windows 原生任务栏。")
            } else {
                t!("Служба защиты не запущена. Включите её для автоматического восстановления.", "Recovery service is currently paused. Enable it to protect your taskbar.", zh: "保护服务当前未运行，建议立即开启确保桌面稳定。")
            };
            ctx.cv.text(desc, row.remaining(), m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, true);

            let on = state.login_task.enabled.unwrap_or(false);
            let enabled = !state.locked && state.login_task.enabled.is_some() && !state.login_task.busy();
            if enabled {
                state.bind(ADMIN_SWITCH, StudioAction::ToggleRunAsAdmin);
            }
            let thumb = state.switch_val(ADMIN_SWITCH, on);
            draw_switch_tile(ctx, ADMIN_SWITCH, inner.next(m.px(48)), admin_label(), state.login_task.subtitle(), on, thumb, enabled);

            let gr = inner.next(chip_grid_h);
            let cells = grid_cells(gr, 4, m.ctrl_h, m.px(6), m.px(6), 8);
            for (idx, &cell) in cells.iter().enumerate() {
                let (_, lbl) = tab_meta(idx);
                let id = 5190 + idx as u32;
                state.bind(id, StudioAction::SetResetTarget(idx));
                draw_chip_button(ctx, id, cell, lbl, state.reset_target == idx, !state.locked);
            }

            let action_row = row_cells(inner.next(m.ctrl_h), 2, m.gap_row);
            let rp_id = 5200u32;
            let rp_armed = state.armed_confirm == Some(rp_id);
            state.bind(rp_id, StudioAction::ResetPillar(state.reset_target));
            draw_button(
                ctx,
                rp_id,
                action_row[0],
                if rp_armed {
                    t!("Подтвердить сброс", "Click again to reset", zh: "再次点击确认重置")
                } else {
                    t!("Сбросить выбранный раздел", "Reset Selected Tab", zh: "重置所选分类")
                },
                if rp_armed { ButtonKind::ConfirmArmed } else { ButtonKind::Secondary },
                !state.locked,
            );

            let ra_id = 5201u32;
            let ra_armed = state.armed_confirm == Some(ra_id);
            state.bind(ra_id, StudioAction::ResetAll);
            draw_button(
                ctx,
                ra_id,
                action_row[1],
                if ra_armed {
                    t!("Подтвердить полный сброс!", "Click again to factory reset!", zh: "再次点击恢复出厂！")
                } else {
                    t!("Сбросить всё", "Factory Reset All", zh: "恢复全部出厂设置")
                },
                if ra_armed { ButtonKind::ConfirmArmed } else { ButtonKind::Danger },
                !state.locked,
            );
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
        let (_, audit) = audit_scene(&tok, 960, 680, |ctx| {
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
        let mut state = StudioState { active_pillar: 8, ..StudioState::default() };
        state.sub_tabs[8] = 1;
        state.login_task.queried = true;
        check_switch(&mut state, false, false);

        state.login_task.enabled = Some(true);
        state.locked = true;
        check_switch(&mut state, true, false);
        state.locked = false;
        check_switch(&mut state, true, true);

        // Feed worker results directly, without requesting UAC or touching Task Scheduler.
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
