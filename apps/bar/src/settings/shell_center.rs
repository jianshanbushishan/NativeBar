//! Studio's recovery card uses only the worker snapshot and live heartbeat.
use super::*;
use crate::modes::{self, Job, Status};
use crate::file_browser::{Home, Manager};
use crate::modes::BrowserChoice as Choice;
use nativebar_common::{Lang, shell_mode::{self, Restart}, shell_report::{Outcome, Report}};

const REFRESH: u32 = 5320;
const COPY: u32 = 5321;
const ONCE: u32 = 5322;
const BAR_RESTART: u32 = 5323;
const DESKTOP_RESTART: u32 = 5324;
const CONFIRM: u32 = 5325;
const TOGGLE: u32 = 5326;
const PREV: u32 = 5327;
const NEXT: u32 = 5328;
const PAGE: usize = 5;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Command { Refresh, Copy, Arm(u32), Confirm(u32), Page(Option<usize>) }

pub(super) fn run(state: &mut StudioState, job: Job) {
    if state.modes.busy || state.view().live.remaining.is_some() { return; }
    modes::start(job);
    state.modes = modes::snapshot();
}

fn approved(s: &StudioState, armed: Option<u32>, target: u32) -> Option<Job> {
    let r = s.modes.recovery.as_ref()?;
    if armed != Some(target) || s.modes.busy || s.pending_save.is_some() || s.view().live.remaining.is_some() {
        return None;
    }
    match target {
        ONCE if !r.session && !s.locked && s.modes.shell == Status::Off => Some(Job::Once),
        BAR_RESTART if r.session && s.view().live.alive => Some(Job::Restart(Restart::Bar)),
        DESKTOP_RESTART if r.session && s.view().live.alive => Some(Job::Restart(Restart::Desktop)),
        _ => None,
    }
}

pub(super) unsafe fn dispatch(studio: &RefCell<StudioState>, h: HWND, id: u32, command: Command) {
    let armed = studio.borrow_mut().armed_confirm.take();
    match command {
        Command::Refresh => run(&mut studio.borrow_mut(), Job::Refresh),
        Command::Copy => {
            let ok = crate::shared::set_clip_text(h, shell_mode::RESCUE);
            let msg = if ok { t!("Recovery command copied", "已复制应急还原命令") }
                else { t!("Could not copy the command", "无法复制命令") };
            studio.borrow_mut().set_status(msg, ok);
        }
        Command::Page(page) => studio.borrow_mut().report_page = page,
        Command::Arm(target) if id == target => studio.borrow_mut().armed_confirm = Some(target),
        Command::Confirm(target) if id == CONFIRM => {
            let mut s = studio.borrow_mut();
            if let Some(job) = approved(&s, armed, target) { run(&mut s, job); }
        }
        _ => {}
    }
}

struct Button(u32, String, StudioAction, bool);

fn button(id: u32, label: &str, command: Command, enabled: bool) -> Button {
    Button(id, label.into(), StudioAction::ShellCenter(command), enabled)
}

enum Line {
    Text(String, bool),
    Value(&'static str, String),
    Buttons(Button, Option<Button>),
    Entry(String, String, bool),
}

fn report_lines(lines: &mut Vec<Line>, report: &Report, page: Option<usize>, lang: Lang) {
    let started = report.entries.iter().filter(|e| e.outcome == Outcome::Started).count();
    let failed = report.entries.iter().filter(|e| e.outcome == Outcome::Failed).count();
    let skipped = report.entries.len() - started - failed;
    let mut summary = report.state.label(lang).to_string();
    if !report.entries.is_empty() {
        summary.push_str(&tf!(@lang lang, " · {} requested, {} skipped, {} failed", " · 已请求 {}，跳过 {}，失败 {}", started, skipped, failed));
    }
    if report.omitted != 0 {
        summary.push_str(&tf!(@lang lang, " · {} more omitted", " · 另有 {} 项未列出", report.omitted));
    }
    lines.push(Line::Text(summary, failed > 0));
    if report.entries.is_empty() { return; }
    let label = if page.is_some() { t!(@lang lang, "Hide startup details", "收起自启详情") }
        else { t!(@lang lang, "View startup details", "查看自启详情") };
    lines.push(Line::Buttons(button(TOGGLE, label, Command::Page(page.is_none().then_some(0)), true), None));
    let Some(page) = page else { return };
    let last = (report.entries.len() - 1) / PAGE;
    let page = page.min(last);
    if last > 0 {
        let back = tf!(@lang lang, "Previous · {}/{}", "上一页 · {}/{}", page + 1, last + 1);
        lines.push(Line::Buttons(
            button(PREV, &back, Command::Page(Some(page.saturating_sub(1))), page > 0),
            Some(button(NEXT, t!(@lang lang, "Next", "下一页"), Command::Page(Some(page + 1)), page < last))));
    }
    for e in report.entries.iter().skip(page * PAGE).take(PAGE) {
        let detail = format!("{}  ·  {}", e.source.label(lang), e.outcome.label(lang));
        lines.push(Line::Entry(e.name.clone(), detail, e.outcome == Outcome::Failed));
    }
}

fn browser_lines(s: &StudioState, r: &modes::Recovery, lang: Lang) -> Vec<Line> {
    let p = &r.browser;
    let enabled = !s.locked && !s.modes.busy && s.pending_save.is_none();
    let mut lines = vec![Line::Text(t!(@lang lang,
        "Applies only in Standalone Shell. Auto prefers Arke. Windows handles folders if the selected app cannot open them.",
        "仅独立 Shell 生效。自动模式优先使用 Arke，所选程序无法打开时由系统接管。").into(), false)];
    let control = |id, label: &str, action, selected| {
        let text = if selected { format!("✓  {label}") } else { label.into() };
        Button(id, text, StudioAction::BrowserChoice(action), enabled)
    };
    let manager = |id, label: &str, value| control(id, label, Choice::Manager(value), p.manager == value);
    lines.push(Line::Buttons(manager(5330, t!(@lang lang, "Auto", "自动"), Manager::Auto), Some(manager(5331, "Arke", Manager::Arke))));
    lines.push(Line::Buttons(manager(5332, t!(@lang lang, "System default", "系统默认"), Manager::System),
        Some(manager(5333, t!(@lang lang, "Custom app…", "自定义程序…"), Manager::Custom))));
    if p.manager == Manager::Custom {
        let path = p.custom.trim();
        let display = if path.chars().take(181).count() > 180 {
            let offset = path.char_indices().rev().nth(159).map_or(0, |(i, _)| i);
            format!("…{}", &path[offset..])
        } else { path.to_owned() };
        lines.push(Line::Text(display, false));
        if !r.browser_available {
            lines.push(Line::Text(t!(@lang lang, "Custom app unavailable. Using the system default.",
                "自定义程序不可用，将使用系统默认程序。").into(), true));
        }
    } else if p.manager == Manager::Arke && !r.browser_available {
        lines.push(Line::Text(t!(@lang lang, "Arke not found. Using the system default.", "未找到 Arke，将使用系统默认程序。").into(), true));
    }
    let home = |id, label: &str, value| control(id, label, Choice::Home(value), p.home == value);
    let key = s.view().shortcuts[ScAction::ShellOpenFiles as usize].display();
    lines.push(Line::Value(t!(@lang lang, "Start location", "启动位置"), key));
    lines.push(Line::Buttons(home(5334, t!(@lang lang, "Default", "默认"), Home::Default),
        Some(home(5335, t!(@lang lang, "This PC", "此电脑"), Home::ThisPc))));
    lines.push(Line::Buttons(home(5336, t!(@lang lang, "Desktop", "桌面"), Home::Desktop),
        Some(home(5337, t!(@lang lang, "Downloads", "下载"), Home::Downloads))));
    if matches!(p.manager, Manager::Arke | Manager::Auto) {
        lines.push(Line::Buttons(control(5338, t!(@lang lang, "Always open a new Arke window", "始终在新 Arke 窗口打开"),
            Choice::NewWindow(!p.new_window), p.new_window), None));
    }
    lines
}

fn plan(s: &StudioState) -> Vec<Line> {
    let Some(r) = s.modes.recovery.as_ref() else { return Vec::new() };
    let lang = s.view().lang;
    let alive = s.view().live.alive;
    let idle = !s.modes.busy && s.pending_save.is_none();
    let next = match s.modes.shell {
        Status::On if r.once => t!(@lang lang, "NativeBar once", "NativeBar（仅一次）"),
        Status::On => "NativeBar",
        Status::Off => "Explorer",
        Status::Recovery => t!(@lang lang, "Changed externally", "已由外部更改"),
        _ => t!(@lang lang, "Unknown", "未能确认"),
    };
    let mut lines = vec![
        Line::Value(t!(@lang lang, "Current session", "当前会话"), if r.session { "NativeBar" } else { "Explorer + NativeBar" }.into()),
        Line::Value(t!(@lang lang, "Next sign-in", "下次登录"), next.into()),
        Line::Value(t!(@lang lang, "File manager", "文件管理器"), match r.browser.manager {
            Manager::Custom if r.browser_available => t!(@lang lang, "Custom", "自定义"),
            Manager::Arke | Manager::Auto if r.browser_available => "Arke",
            _ => t!(@lang lang, "System default", "系统默认"),
        }.into()),
    ];
    if r.session {
        let desktop = r.desktop.map_or_else(|| t!(@lang lang, "No response", "未响应").to_string(), |id| format!("PID {id}"));
        lines.push(Line::Value(t!(@lang lang, "Bar / desktop", "任务栏 / 桌面"), format!("PID {}  /  {desktop}", r.bar)));
        if !alive {
            lines.push(Line::Text(t!(@lang lang, "Protection is paused. Enable it before switching desktops.", "保护已暂停，请先开启保护再切换桌面。").into(), true));
            lines.push(Line::Buttons(Button(5329, t!(@lang lang, "Enable protection", "开启保护").into(), StudioAction::StartWatchdog, idle), None));
        }
    }
    if let Some(e) = &r.error { lines.push(Line::Text(e.clone(), true)); }
    let hint = match (s.modes.shell, r.session) {
        (Status::Recovery, _) => t!(@lang lang, "Restore removes only NativeBar’s backup. Your replacement shell stays unchanged.", "还原只清理 NativeBar 的备份，保留外部设置的 Shell。"),
        (Status::On, true) => t!(@lang lang, "The footer switches only this session. Restore above also resets the next sign-in to Explorer.", "底栏仅切换本次会话。要让下次登录也使用 Explorer，请点上方“还原”。"),
        (Status::Off, true) => t!(@lang lang, "Sign out to return to Explorer. Enable above to keep NativeBar at future sign-ins.", "注销后将回到 Explorer。要继续使用独立桌面，请点上方“启用”。"),
        (Status::Off, false) => t!(@lang lang, "Try one sign-in. Later sign-ins return to Explorer unless you enable the shell again. Some startup apps may be skipped.", "可仅体验一次，下次登录进入独立桌面，之后默认回到 Explorer。部分自启应用可能被跳过。"),
        (Status::On, false) => t!(@lang lang, "Sign out and back in to switch. Choose Restore above to cancel.", "注销并重新登录后切换。点上方“还原”可取消。"),
        _ => t!(@lang lang, "Refresh to check your settings.", "请刷新并检查登录设置。"),
    };
    lines.push(Line::Text(hint.into(), false));
    if let Some(target @ (ONCE | BAR_RESTART | DESKTOP_RESTART)) = s.armed_confirm {
        let text = match target {
            ONCE => t!(@lang lang, "Replace Explorer once", "确认替换一次"),
            BAR_RESTART => t!(@lang lang, "Restart bar now", "确认重启任务栏"),
            _ => t!(@lang lang, "Restart desktop now", "确认重启桌面"),
        };
        // Keep Cancel under the initiating pointer, including after a double click.
        let cancel = Button(target, t!(@lang lang, "Cancel", "取消").into(), StudioAction::CancelConfirm, true);
        let confirm = button(CONFIRM, text, Command::Confirm(target), approved(s, Some(target), target).is_some());
        if target == ONCE {
            lines.push(Line::Buttons(cancel, None));
            lines.push(Line::Buttons(confirm, None));
        } else if target == DESKTOP_RESTART {
            lines.push(Line::Buttons(confirm, Some(cancel)));
        } else {
            lines.push(Line::Buttons(cancel, Some(confirm)));
        }
    } else if r.session && alive {
        lines.push(Line::Buttons(
            button(BAR_RESTART, t!(@lang lang, "Restart bar…", "重启任务栏…"), Command::Arm(BAR_RESTART), idle),
            Some(button(DESKTOP_RESTART, t!(@lang lang, "Restart desktop…", "重启桌面…"), Command::Arm(DESKTOP_RESTART), idle))));
    } else if !r.session && s.modes.shell == Status::Off {
        lines.push(Line::Buttons(button(ONCE, t!(@lang lang, "Try at next sign-in only…", "仅下次登录体验…"), Command::Arm(ONCE), idle && !s.locked), None));
    }
    lines.push(Line::Text(t!(@lang lang, "If Studio is unavailable, press Ctrl+Shift+Esc and use Run new task without elevation. Run the recovery command, then sign out.", "若无法打开 Studio，按 Ctrl+Shift+Esc，在“运行新任务”中以普通权限执行应急命令，再注销。").into(), false));
    lines.push(Line::Buttons(
        button(COPY, t!(@lang lang, "Copy rescue command", "复制应急命令"), Command::Copy, true),
        Some(button(REFRESH, t!(@lang lang, "Refresh status", "刷新状态"), Command::Refresh, !s.modes.busy))));
    if r.session {
        if let Some(report) = r.report.as_deref() {
            report_lines(&mut lines, report, s.report_page, lang);
        } else {
            lines.push(Line::Text(t!(@lang lang, "No startup report for this session. Refresh after sign-in. Reconnecting protection does not rerun apps.", "暂无本次登录自启报告，登录后可刷新。重新接管保护不会重复启动应用。").into(), false));
        }
    }
    lines
}

pub(super) fn draw(s: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    if s.modes.recovery.is_none() || s.view().live.remaining.is_some() { return; }
    let lang = s.view().lang;
    let badge = if s.view().live.alive { (t!(@lang lang, "Protected", "保护中"), ctx.tok.good) }
        else { (t!(@lang lang, "Paused", "保护暂停"), ctx.tok.warn) };
    let title = t!(@lang lang, "Shell recovery", "独立 Shell 安全恢复中心");
    card(s, ctx, col, ('\u{E72E}', title, Some(badge)), plan(s));
    let files = browser_lines(s, s.modes.recovery.as_ref().unwrap(), lang);
    card(s, ctx, col, ('\u{E8B7}', t!(@lang lang, "Shell file manager", "独立 Shell 文件管理器"), None), files);
}

fn card(s: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol, header: (char, &str, Option<(&str, u32)>), lines: Vec<Line>) {
    let m = ctx.tok.metrics;
    let mut probe = *col;
    let w = (probe.next(0).w() - 2 * m.pad_card).max(1);
    let height = |text: &str| ctx.cv.measure(text, m.font_caption, 500, w, true).1 + m.px(4);
    let heights: Vec<_> = lines.iter().map(|line| match line {
        Line::Text(text, _) => height(text),
        Line::Entry(_, detail, _) => m.font_body + m.px(6) + height(detail),
        Line::Value(..) => m.font_body + m.px(6),
        Line::Buttons(..) => m.ctrl_h,
    }).collect();
    draw_card_block(ctx, col, false, header, &heights, |ctx, inner| {
        for (line, &height) in lines.into_iter().zip(&heights) {
            let area = inner.next(height);
            let detail = |ctx: &mut UiCtx<'_>, text: &str, rect, alert| {
                let color = if alert { ctx.tok.bad } else { ctx.tok.ink_secondary };
                ctx.cv.text(text, rect, m.font_caption, 500, nativebar_ui::ensure_contrast(color, ctx.tok.bg_card, 4.6), TextAlign::Left, true);
            };
            match line {
                Line::Text(text, alert) => detail(ctx, &text, area, alert),
                Line::Entry(name, info, alert) => {
                    let (a, b) = area.split_top(m.font_body + m.px(6), 0);
                    ctx.cv.text(&name, a, m.font_body, 600, ctx.tok.ink_primary, TextAlign::Left, false);
                    detail(ctx, &info, b, alert);
                }
                Line::Value(key, value) => {
                    let (a, b) = area.split_left(w * 39 / 100, m.gap_row);
                    ctx.cv.text(key, a, m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, false);
                    ctx.cv.text(&value, b, m.font_caption, 600, ctx.tok.ink_primary, TextAlign::Right, false);
                }
                Line::Buttons(first, second) => {
                    let mut draw = |rect, Button(id, label, action, enabled)| {
                        if enabled { s.bind(id, action); }
                        let kind = if id == CONFIRM { ButtonKind::ConfirmArmed } else { ButtonKind::Secondary };
                        draw_button(ctx, id, rect, &label, kind, enabled);
                    };
                    if let Some(second) = second {
                        let (a, b) = area.split_left((w - m.gap_row) / 2, m.gap_row);
                        draw(a, first);
                        draw(b, second);
                    } else { draw(area, first); }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use nativebar_common::shell_report::{Source, State};
    use nativebar_ui::headless::audit_scene;

    fn scene(session: bool) -> StudioState {
        let mut s = StudioState { active_pillar: 5, report_page: Some(0), ..StudioState::default() };
        let live = &mut s.model.as_mut().unwrap().live;
        live.alive = true;
        live.remaining = None;
        s.modes.shell = if session { Status::On } else { Status::Off };
        let mut report = Report::new(State::Complete);
        for i in 0..12 {
            report.record(Source::MachineRun32, &format!("Startup app {i}"), if i == 0 { Outcome::Failed } else { Outcome::Started });
        }
        s.modes.recovery = Some(modes::Recovery { session, bar: 1000, desktop: Some(2000),
            report: Some(report.into()), ..Default::default() });
        s
    }

    #[test]
    fn unavailable_custom_app_shows_fallback_and_bounds_the_path() {
        let mut s = scene(true);
        let r = s.modes.recovery.as_mut().unwrap();
        r.browser.manager = Manager::Custom;
        r.browser.custom = format!("C:/{}missing.exe", "目录/".repeat(500));
        let lines = browser_lines(&s, s.modes.recovery.as_ref().unwrap(), Lang::En);
        assert!(lines.iter().any(|l| matches!(l, Line::Text(path, false) if path.ends_with("missing.exe") && path.chars().count() <= 180)));
        assert!(lines.iter().any(|l| matches!(l, Line::Text(_, true))));
        assert!(plan(&s).iter().any(|l| matches!(l, Line::Value("File manager", v) if v == "System default")));
    }

    #[test]
    fn confirm_rechecks_session_policy_and_watchdog() {
        let mut s = scene(false);
        assert_eq!(approved(&s, Some(ONCE), ONCE), Some(Job::Once));
        s.locked = true;
        assert_eq!(approved(&s, Some(ONCE), ONCE), None);
        let mut s = scene(true);
        assert_eq!(approved(&s, Some(ONCE), ONCE), None);
        assert_eq!(approved(&s, Some(BAR_RESTART), DESKTOP_RESTART), None);
        assert_eq!(approved(&s, Some(BAR_RESTART), BAR_RESTART), Some(Job::Restart(Restart::Bar)));
        s.model.as_mut().unwrap().live.alive = false;
        assert_eq!(approved(&s, Some(BAR_RESTART), BAR_RESTART), None);
        s.model.as_mut().unwrap().live.remaining = Some(1);
        assert_eq!(approved(&s, Some(ONCE), ONCE), None);
    }

    #[test]
    fn bilingual_recovery_card_pages_without_replaying_startup() {
        for (lang, scale, hc) in [(Lang::Zh, 1.0, false), (Lang::En, 1.25, false), (Lang::En, 1.5, true)] {
            let tok = Tokens::for_style(Style::Win11Dark, hc, scale, 125);
            let m = tok.metrics;
            let render = |s: &mut StudioState| {
                s.model.as_mut().unwrap().lang = lang;
                s.actions.clear();
                let (frame, audit) = audit_scene(&tok, m.px(440), m.px(1350), |ctx| {
                    let mut col = FlexCol::new(ctx.cv.bounds().inset(m.px(6), m.px(6)), m.gap_section);
                    draw(s, ctx, &mut col);
                    assert!(col.total_height() < ctx.cv.bounds().h());
                });
                assert!(audit.is_ok(), "{:?}", audit.violations);
                frame
            };
            for id in [ONCE, BAR_RESTART, DESKTOP_RESTART] {
                let mut s = scene(id != ONCE);
                let frame = render(&mut s);
                let old = frame.focus.nodes().iter().find(|n| n.id == id).unwrap().rect;
                if id == BAR_RESTART && let Some(dir) = std::env::var_os("NATIVEBAR_MODE_PREVIEWS") {
                    let file = PathBuf::from(dir).join(format!("recovery-{lang:?}-{hc}.png"));
                    std::fs::write(file, frame.to_png()).unwrap();
                }
                s.armed_confirm = Some(id);
                let updated = render(&mut s);
                assert_eq!(updated.focus.hit_test(old.left + 1, old.top + 1).unwrap().id, id);
                assert!(matches!(s.actions.get(&id), Some(StudioAction::CancelConfirm)));
                assert!(s.actions.contains_key(&CONFIRM));
                if id != ONCE {
                    assert!(s.actions.contains_key(&NEXT) && !s.actions.contains_key(&PREV));
                    s.report_page = Some(usize::MAX);
                    render(&mut s);
                    assert!(!s.actions.contains_key(&NEXT) && s.actions.contains_key(&PREV));
                    assert_eq!(plan(&s).iter().filter(|line| matches!(line, Line::Entry(..))).count(), 2);
                }
            }
        }
    }
}
