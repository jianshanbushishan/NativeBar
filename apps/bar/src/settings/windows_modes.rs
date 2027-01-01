//! System changes are independent of the profile, factory reset and undo stack.
//! Render only the cached result. Probes and writes run outside Studio.

use super::*;
use crate::modes::{Mode, Status};
use nativebar_common::{Lang, style::mix};
use nativebar_ui::widgets::draw_named_button;

const LITE: u32 = 5300;
const LITE_UPDATE: u32 = 5301;
const NATIVE_START: u32 = 5303;
const NATIVE_EXPLORER: u32 = 5304;
const RUNTIME: u32 = 5305;
// The machine-wide runtime switch works independently of Lite mode.
const MODES: [Mode; 4] = [Mode::Lite, Mode::NativeStart, Mode::NativeExplorer, Mode::Runtime];
pub(super) const TIP_MS: u32 = 3_000;

pub(super) struct Tip {
    outcome: Result<bool, String>,
    expires: u64,
    pub(super) bounds: RectI,
}

impl Tip {
    pub(super) fn draw(&mut self, ctx: &mut UiCtx<'_>, viewport: RectI, lang: Lang) {
        let m = ctx.tok.metrics;
        let (message, tint) = match &self.outcome {
            Ok(true) => (t!(@lang lang, "Settings saved. Sign out and back in.", "设置已保存，请注销并重新登录。"), ctx.tok.good),
            Ok(false) => (t!(@lang lang, "Settings restored. Sign out and back in.", "设置已还原，请注销并重新登录。"), ctx.tok.good),
            Err(msg) => (msg.as_str(), ctx.tok.bad),
        };
        let (pad, icon) = (m.px(12), m.px(24));
        let area = viewport.inset(m.px(8), m.px(6));
        let max_w = (area.w() - 2 * pad - icon).max(1);
        let w = (ctx.cv.measure(message, m.font_body, 600, 0, false).0 + m.px(4)).min(max_w);
        let h = ctx.cv.measure(message, m.font_body, 600, w, true).1 + m.px(2);
        let width = w + icon + 2 * pad;
        let height = h.max(m.px(18)) + m.px(18);
        self.bounds = RectI::from_xywh(area.left + (area.w() - width) / 2, area.bottom - height, width, height);
        let bg = mix(ctx.tok.bg_card, tint, if ctx.tok.is_light { 0.10 } else { 0.18 });
        let fg = nativebar_ui::ensure_contrast(tint, bg, 4.6);
        ctx.cv.round_box(self.bounds, m.radius_ctrl, Some(bg), Some((fg, m.scale)));
        let (symbol, text) = self.bounds.inset(pad, 0).split_left(m.px(16), icon - m.px(16));
        ctx.cv.text(if self.outcome.is_ok() { "✓" } else { "!" }, symbol, m.font_body, 700, fg, TextAlign::Center, false);
        let text = text.inset(0, (text.h() - h) / 2);
        ctx.cv.text(message, text, m.font_body, 600, nativebar_ui::ensure_contrast(ctx.tok.ink_primary, bg, 4.6), TextAlign::Left, true);
    }
}

pub(super) fn title(lang: Lang) -> &'static str {
    t!(@lang lang, "Windows modes", "Windows 模式")
}

fn button_id(mode: Mode) -> u32 {
    match mode {
        Mode::Lite => LITE,
        Mode::NativeStart => NATIVE_START,
        Mode::NativeExplorer => NATIVE_EXPLORER,
        Mode::Runtime => RUNTIME,
    }
}

impl StudioState {
    // Fast operations can finish before the first poll. Consume each result
    // exactly once so hovering, scrolling and repainting never extend its life.
    pub(super) fn take_mode_result(&mut self, now: u64) -> bool {
        let Some(outcome) = self.modes.outcome.take() else { return false };
        self.mode_tip = Some(Tip { outcome, expires: now + u64::from(TIP_MS), bounds: RectI::default() });
        true
    }

    pub(super) fn expire_mode_tip(&mut self, now: u64) -> u32 {
        let Some(tip) = &self.mode_tip else { return 0 };
        let remaining = tip.expires.saturating_sub(now) as u32;
        if remaining == 0 { self.mode_tip = None; }
        remaining
    }

    fn modes_ready(&self) -> bool {
        !self.modes.busy() && self.pending_save.is_none() && self.view().live.remaining.is_none()
    }

    fn mode_action(&self, mode: Mode) -> Option<bool> {
        if !self.modes_ready() { return None; }
        self.modes.action(mode).filter(|enable| !*enable || !self.locked)
    }

    pub(super) fn allows_mode(&self, id: u32, mode: Mode, enable: bool) -> bool {
        if id == LITE_UPDATE {
            return mode == Mode::Lite && enable && !self.locked && self.modes.lite == Status::Upgrade && self.modes_ready();
        }
        id == button_id(mode) && self.mode_action(mode) == Some(enable)
    }
}

fn copy(mode: Mode, status: Status, lang: Lang) -> (&'static str, &'static str) {
    match mode {
        Mode::Lite => (
            t!(@lang lang, "Lite mode", "精简模式"),
            if status == Status::Upgrade {
                t!(@lang lang, "All users (UAC). Update limits Start preloading and automatic crash restarts where supported. Search may also be affected. Restore undoes the original three settings.",
                    "所有用户 · 需 UAC。补齐后尝试限制开始菜单预加载和崩溃后自动重启，也可能影响搜索。直接还原只撤销原有三项。")
            } else {
                t!(@lang lang, "All users (UAC). Disables Search UI, Explorer preloading and Widgets where supported. On Windows 11, limits Start preloading and automatic crash restarts where supported. Search may also be affected.",
                    "所有用户 · 需 UAC。按系统版本关闭搜索界面、资源管理器预加载和小组件。Windows 11 上还会尝试限制开始菜单预加载和崩溃后自动重启，也可能影响搜索。")
            },
        ),
        Mode::NativeStart => (
            t!(@lang lang, "Native Start menu", "原生开始菜单减负"),
            t!(@lang lang, "Your account only. Hides Windows 11 recommendations, recent items, new apps and tips where supported.", "仅当前用户。隐藏推荐、最近项目、新增应用和个性化提示。"),
        ),
        Mode::NativeExplorer => (
            t!(@lang lang, "Native File Explorer", "原生资源管理器减负"),
            t!(@lang lang, "Your account only. Opens This PC and hides recent files, frequent folders, cloud suggestions and the Preview and Details panes.", "仅当前用户。默认打开“此电脑”，隐藏最近文件、常用文件夹和云端推荐，关闭预览与详细信息窗格。"),
        ),
        Mode::Runtime => (
            t!(@lang lang, "Suppress Windows Start and Search", "抑制原生开始菜单和搜索"),
            t!(@lang lang, "All users (UAC). Only affects ShellAppRuntime. Explorer may still start both.",
                "所有用户 · 需 UAC。仅针对 ShellAppRuntime，Explorer 仍可能启动这两项。"),
        ),
    }
}

fn status_label(mode: Mode, status: Status, lite: Status, lang: Lang) -> &'static str {
    match status {
        Status::Off if mode.requires_lite() && !matches!(lite, Status::On | Status::Upgrade) =>
            t!(@lang lang, "Requires Lite", "需精简模式"),
        Status::Off => t!(@lang lang, "Off", "未启用"),
        Status::On if mode == Mode::Runtime => t!(@lang lang, "Configured", "已配置"),
        Status::On => t!(@lang lang, "On", "已启用"),
        Status::Upgrade => t!(@lang lang, "3 of 5 applied", "已启用 3/5 项"),
        Status::Recovery => t!(@lang lang, "Restore needed", "需还原"),
        Status::Restricted => t!(@lang lang, "Read access restricted", "策略读取受限"),
        Status::BackupError => t!(@lang lang, "Check backup", "备份异常"),
        Status::Unavailable => t!(@lang lang, "Unavailable", "不可用"),
    }
}

struct Row {
    mode: Mode,
    status: Status,
    action: Option<bool>,
    name: &'static str,
    description: &'static str,
    tag: &'static str,
    tag_w: i32,
    name_w: i32,
    heading_h: i32,
    indent: i32,
}

impl Row {
    fn heading(&self, ctx: &mut UiCtx<'_>, area: RectI) {
        let m = ctx.tok.metrics;
        let h = m.font_caption + m.px(6);
        let (name, rest) = if self.name_w + m.gap_row + self.tag_w <= area.w() {
            area.split_left(self.name_w, m.gap_row)
        } else {
            area.split_top(area.h() - h - m.px(2), m.px(2))
        };
        let (tag, _) = rest.split_left(self.tag_w, 0);
        let tint = match self.status {
            Status::On => ctx.tok.good,
            Status::Upgrade | Status::Recovery | Status::Restricted | Status::BackupError => ctx.tok.warn,
            _ => ctx.tok.ink_secondary,
        };
        let bg = mix(ctx.tok.bg_card, tint, if ctx.tok.is_light { 0.10 } else { 0.16 });
        let fg = nativebar_ui::ensure_contrast(tint, bg, 4.6);
        let chip = RectI::from_xywh(tag.left, tag.top + (tag.h() - h) / 2, tag.w(), h);
        ctx.cv.round_box(chip, m.radius_pill, Some(bg), None);
        ctx.cv.text(self.tag, chip, m.font_caption, 600, fg, TextAlign::Center, false);
        ctx.cv.text(self.name, name, m.font_body, 600, ctx.tok.ink_primary, TextAlign::Left, self.name_w > area.w());
    }
}

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let lang = state.view().lang;
    let trial = state.view().live.remaining.is_some();
    let enable = t!(@lang lang, "Enable", "启用");
    let restore = t!(@lang lang, "Restore", "还原");
    let update = t!(@lang lang, "Update", "补齐");
    let can_update = state.allows_mode(LITE_UPDATE, Mode::Lite, true);
    if can_update { state.bind(LITE_UPDATE, StudioAction::SetWindowsMode(Mode::Lite, true)); }
    let button_w = [enable, restore, update].into_iter()
        .map(|label| ctx.cv.measure(label, m.font_caption, 600, 0, false).0 + m.px(24))
        .fold(m.px(72), i32::max);
    let mut probe = *col;
    let width = (probe.next(0).w() - m.pad_card * 2).max(1);
    let text_height = |s: &str, w| ctx.cv.measure(s, m.font_caption, 500, w, true).1 + m.px(2);
    let mut heights = Vec::with_capacity(MODES.len() + 1);
    let rows = MODES.map(|mode| {
        let status = if trial { Status::Unavailable } else { state.modes.status(mode) };
        let action = state.mode_action(mode);
        if let Some(enable) = action { state.bind(button_id(mode), StudioAction::SetWindowsMode(mode, enable)); }
        let (name, description) = copy(mode, status, lang);
        let tag = status_label(mode, status, state.modes.lite, lang);
        let tag_w = ctx.cv.measure(tag, m.font_caption, 600, 0, false).0 + m.px(14);
        let indent = if mode.requires_lite() { m.px(18) } else { 0 };
        let body_w = (width - indent - button_w - m.pad_card).max(1);
        let name_w = ctx.cv.measure(name, m.font_body, 600, 0, false).0 + m.px(3);
        let name_h = ctx.cv.measure(name, m.font_body, 600, body_w, true).1 + m.px(2);
        let tag_h = m.font_caption + m.px(8);
        let heading_h = if name_w + m.gap_row + tag_w <= body_w { name_h.max(tag_h) } else { name_h + tag_h };
        let button_h = if status == Status::Upgrade { 2 * m.ctrl_h + m.gap_row } else { m.ctrl_h };
        heights.push((heading_h + m.px(2) + text_height(description, body_w)).max(button_h));
        Row { mode, status, action, name, description, tag, tag_w, name_w, heading_h, indent }
    });
    let hosts = state.modes.hosts;
    let note = if trial {
        Some(t!(@lang lang, "Unavailable during a trial", "试用期间无法更改 Windows 模式"))
    } else if (state.modes.lite == Status::On || state.modes.runtime == Status::On) && !state.modes.busy() {
        match (hosts.start, hosts.search) {
            (true, true) => Some(t!(@lang lang, "Last check found Windows Start and Search running in this session.", "上次检查时，此会话中的原生开始菜单和搜索进程仍在运行。")),
            (true, false) => Some(t!(@lang lang, "Last check found Windows Start running in this session.", "上次检查时，此会话中的原生开始菜单进程仍在运行。")),
            (false, true) => Some(t!(@lang lang, "Last check found Windows Search UI running in this session.", "上次检查时，此会话中的搜索界面进程仍在运行。")),
            (false, false) => None,
        }
    } else { None };
    if let Some(note) = note { heights.push(text_height(note, width)); }
    let badge = state.modes.busy().then_some((t!(@lang lang, "Working…", "处理中…"), ctx.tok.accent));
    draw_card_block(ctx, col, false, ('\u{E770}', title(lang), badge), &heights, |ctx, inner| {
        for (i, row) in rows.into_iter().enumerate() {
            let area = inner.next(heights[i]);
            if row.indent > 0 {
                let line = RectI::from_xywh(area.left + m.px(5), area.top, m.px(2),
                    area.h() + if row.mode == Mode::NativeStart { m.gap_row } else { 0 });
                ctx.cv.fill_rect(line, ctx.tok.border_subtle);
            } else if row.mode == Mode::Runtime {
                ctx.cv.hline(area.left as f32, area.right as f32, (area.top - m.gap_row / 2) as f32, ctx.tok.border_subtle, m.scale);
            }
            let (_, content) = area.split_left(row.indent, 0);
            let (body, button) = content.split_right(button_w, m.pad_card);
            let button = if row.status == Status::Upgrade {
                let stack = button.inset(0, (button.h() - 2 * m.ctrl_h - m.gap_row) / 2);
                let (top, bottom) = stack.split_top(m.ctrl_h, m.gap_row);
                draw_named_button(ctx, LITE_UPDATE, top, update, format!("{} · {update}", row.name), ButtonKind::Primary, can_update);
                bottom
            } else {
                RectI::from_xywh(button.left, button.top + (button.h() - m.ctrl_h) / 2, button.w(), m.ctrl_h)
            };
            let (heading, desc) = body.split_top(row.heading_h, m.px(2));
            row.heading(ctx, heading);
            let (label, kind) = match (row.mode, row.status) {
                (_, Status::On | Status::Upgrade | Status::Recovery | Status::Restricted) => (restore, ButtonKind::Secondary),
                (Mode::Lite, _) => (enable, ButtonKind::Primary),
                _ => (enable, ButtonKind::Secondary),
            };
            draw_named_button(ctx, button_id(row.mode), button, label, format!("{} · {label}", row.name), kind, row.action.is_some());
            ctx.cv.text(row.description, desc, m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, true);
        }
        if let Some(note) = note {
            ctx.cv.text(note, inner.next(heights[MODES.len()]), m.font_caption, 500, ctx.tok.ink_primary, TextAlign::Left, true);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use nativebar_ui::{UiRole, headless::audit_scene};

    fn scene(lite: Status) -> StudioState {
        let mut state = StudioState { active_pillar: 5, ..StudioState::default() };
        state.model.as_mut().unwrap().live.remaining = None;
        state.modes.lite = lite;
        state.modes.native_supported = true;
        state.modes.native_start = Status::Off;
        state.modes.native_explorer = Status::Off;
        state.modes.runtime = Status::Off;
        state
    }

    #[test]
    fn result_expires_three_seconds_after_delivery_and_replaces_older_tips() {
        let mut s = scene(Status::On);
        s.modes.outcome = Some(Ok(true));
        assert!(s.take_mode_result(100));
        assert!(!s.take_mode_result(200));
        assert_eq!(s.expire_mode_tip(3099), 1);
        s.modes.outcome = Some(Err("Denied".into()));
        assert!(s.take_mode_result(3099));
        assert_eq!(s.expire_mode_tip(3100), 2999);
        assert!(s.mode_tip.as_ref().unwrap().outcome.is_err());
        assert_eq!(s.expire_mode_tip(6099), 0);
        assert!(s.mode_tip.is_none());
        assert!(!s.take_mode_result(6100));
    }

    #[test]
    fn mode_tips_stay_visible_without_moving_controls_or_the_scroll_area() {
        for (lang, style, hc, scale) in [(Lang::Zh, Style::Win11Light, false, 1.0),
            (Lang::En, Style::Win11Dark, false, 1.25), (Lang::En, Style::Win11Dark, true, 1.5)] {
            let tok = Tokens::for_style(style, hc, scale, 125);
            let mut s = scene(Status::On);
            s.model.as_mut().unwrap().lang = lang;
            s.dpi_scale = scale;
            let render = |s: &mut StudioState| {
                let (frame, audit) = audit_scene(&tok, tok.metrics.px(664), tok.metrics.px(420), |ctx| render_studio(s, ctx));
                assert!(audit.is_ok(), "{:?}", audit.violations);
                frame
            };
            render(&mut s);
            if lang != Lang::Zh { s.scroll.offset = s.scroll.max_offset(); }
            let before = render(&mut s);
            let height = s.scroll.content_h;
            let error = t!(@lang lang, "Access denied to Explorer preloading (5)", "无权访问资源管理器预加载策略（5）。");
            for (id, outcome) in [Ok(true), Ok(false), Err(error.into())].into_iter().enumerate() {
                s.modes.outcome = Some(outcome);
                assert!(s.take_mode_result(1));
                let frame = render(&mut s);
                let r = s.mode_tip.as_ref().unwrap().bounds;
                assert!(!r.is_empty());
                assert_eq!(r.intersect(s.layout.unwrap().viewport), r);
                assert_eq!(s.scroll.content_h, height);
                assert!(before.focus.nodes().iter().map(|n| (n.id, n.rect)).eq(frame.focus.nodes().iter().map(|n| (n.id, n.rect))));
                assert!(frame.bgra != before.bgra);
                if let Some(dir) = std::env::var_os("NATIVEBAR_MODE_PREVIEWS") {
                    let path = std::path::PathBuf::from(dir).join(format!("tip-{lang:?}-{id}.png"));
                    std::fs::write(path, frame.to_png()).unwrap();
                }
                assert_eq!(s.expire_mode_tip(3001), 0);
                assert!(render(&mut s).bgra == before.bgra);
            }
        }
    }

    #[test]
    fn mode_search_opens_the_system_tab_without_changing_windows() {
        let mut state = StudioState::default();
        let tok = state.view().tokens;
        for query in ["精简模式", "explorer", "lite mode", "widgets", "原生开始菜单减负", "最近添加", "native start menu", "个性化提示",
            "原生资源管理器减负", "此电脑", "最近文件", "常用文件夹", "云端推荐", "预览窗格", "详细信息窗格", "native file explorer", "frequent folders",
            "shellappruntime", "抑制原生开始菜单和搜索", "suppress windows start and search"] {
            state.search_query = query.into();
            let (_, audit) = audit_scene(&tok, 780, 520, |ctx| render_studio(&mut state, ctx));
            assert!(audit.is_ok(), "{:?}", audit.violations);
            assert!(matches!(state.actions.get(&100), Some(StudioAction::SelectPillar(5))));
            assert!(MODES.iter().all(|&m| !state.actions.contains_key(&button_id(m))));
        }
    }

    #[test]
    fn legacy_lite_offers_update_and_restore_with_independent_guards() {
        for lang in [Lang::Zh, Lang::En] {
            let mut state = scene(Status::Upgrade);
            state.model.as_mut().unwrap().lang = lang;
            let tok = Tokens::for_style(Style::Win11Light, false, 1.0, 125);
            let render = |s: &mut StudioState| {
                let (frame, audit) = audit_scene(&tok, 664, 420, |ctx| render_studio(s, ctx));
                assert!(audit.is_ok(), "{:?}", audit.violations);
                frame.focus
            };
            let focus = render(&mut state);
            let update = focus.nodes().iter().find(|n| n.id == LITE_UPDATE).unwrap();
            let restore = focus.nodes().iter().find(|n| n.id == LITE).unwrap();
            assert_eq!(update.label, t!(@lang lang, "Lite mode · Update", "精简模式 · 补齐"));
            assert_eq!(restore.label, t!(@lang lang, "Lite mode · Restore", "精简模式 · 还原"));
            assert!(update.enabled && restore.enabled && update.rect.bottom < restore.rect.top);
            assert!(matches!(state.actions.get(&LITE_UPDATE), Some(StudioAction::SetWindowsMode(Mode::Lite, true))));
            assert!(matches!(state.actions.get(&LITE), Some(StudioAction::SetWindowsMode(Mode::Lite, false))));
            assert!(state.allows_mode(LITE_UPDATE, Mode::Lite, true));
            assert!(!state.allows_mode(LITE_UPDATE, Mode::Lite, false));
            assert!(!state.allows_mode(LITE_UPDATE, Mode::Runtime, true));
            assert!(!state.allows_mode(LITE, Mode::Lite, true));
            assert!(state.allows_mode(NATIVE_START, Mode::NativeStart, true));
            assert!(state.allows_mode(NATIVE_EXPLORER, Mode::NativeExplorer, true));
            state.locked = true;
            render(&mut state);
            assert!(!state.actions.contains_key(&LITE_UPDATE));
            assert!(state.allows_mode(LITE, Mode::Lite, false));
            state.locked = false;
            let job = state.modes.simulate_job();
            assert!(!state.allows_mode(LITE_UPDATE, Mode::Lite, true));
            assert!(!state.allows_mode(LITE, Mode::Lite, false));
            drop(job);
            assert!(state.modes.poll());
            state.model.as_mut().unwrap().live.remaining = Some(90);
            assert!(!render(&mut state).nodes().iter().any(|n| n.id == LITE_UPDATE));
            assert!(!state.allows_mode(LITE_UPDATE, Mode::Lite, true));
            state.model.as_mut().unwrap().live.remaining = None;
            state.modes.lite = Status::On;
            assert!(!render(&mut state).nodes().iter().any(|n| n.id == LITE_UPDATE));
            assert!(!state.allows_mode(LITE_UPDATE, Mode::Lite, true));
        }
    }

    #[test]
    fn either_machine_setting_can_show_running_hosts() {
        let tok = Tokens::for_style(Style::Win11Light, false, 1.0, 100);
        let height = |s: &mut StudioState| {
            let mut h = 0;
            let (_, audit) = audit_scene(&tok, 568, 840, |ctx| {
                let mut col = FlexCol::new(ctx.cv.bounds().inset(12, 12), 0);
                draw(s, ctx, &mut col);
                h = col.total_height();
            });
            assert!(audit.is_ok(), "{:?}", audit.violations);
            h
        };
        for (lite, runtime, show) in [(Status::On, Status::Off, true), (Status::Off, Status::On, true),
            (Status::Upgrade, Status::Off, false), (Status::Off, Status::Off, false)] {
            let mut state = scene(lite);
            state.modes.runtime = runtime;
            let before = height(&mut state);
            state.modes.hosts.search = true;
            assert_eq!(height(&mut state) > before, show);
        }
    }

    #[test]
    fn native_options_require_lite_only_when_enabling_and_need_no_confirmation() {
        let mut state = scene(Status::On);
        assert!(state.allows_mode(NATIVE_START, Mode::NativeStart, true));
        assert!(state.allows_mode(NATIVE_EXPLORER, Mode::NativeExplorer, true));
        assert!(!state.allows_mode(NATIVE_START, Mode::NativeExplorer, true));
        assert_eq!(state.armed_confirm, None);
        for lite in [Status::Off, Status::Recovery, Status::Unavailable] {
            state.modes.lite = lite;
            state.modes.native_start = Status::Off;
            state.modes.native_explorer = Status::Off;
            assert!(!state.allows_mode(NATIVE_START, Mode::NativeStart, true));
            assert!(!state.allows_mode(NATIVE_EXPLORER, Mode::NativeExplorer, true));
            for changed in [Status::On, Status::Recovery] {
                state.modes.native_start = changed;
                state.modes.native_explorer = changed;
                assert!(!state.allows_mode(NATIVE_START, Mode::NativeStart, true));
                assert!(state.allows_mode(NATIVE_START, Mode::NativeStart, false));
                assert!(!state.allows_mode(NATIVE_EXPLORER, Mode::NativeExplorer, true));
                assert!(state.allows_mode(NATIVE_EXPLORER, Mode::NativeExplorer, false));
            }
        }
        assert!(state.undo_stack.is_empty());
    }

    #[test]
    fn short_view_scrolls_between_modes_and_advanced_controls() {
        let mut state = scene(Status::On);
        state.expand_system = true;
        let tok = Tokens::for_style(Style::Win11Light, false, 1.0, 125);
        let render = |s: &mut StudioState| {
            let (frame, audit) = audit_scene(&tok, 664, 420, |ctx| render_studio(s, ctx));
            assert!(audit.is_ok(), "{:?}", audit.violations);
            frame.focus
        };
        let mut focus = render(&mut state);
        focus.set_focus(Some(LITE), true);
        for id in [NATIVE_START, NATIVE_EXPLORER, RUNTIME] {
            assert_eq!(focus.step_and_reveal(true, &mut state.scroll), Some(id));
            focus = render(&mut state);
            let r = focus.nodes().iter().find(|n| n.id == id).unwrap().rect;
            assert!(r.h() >= tok.metrics.ctrl_h);
            assert_eq!(focus.hit_test(r.left + 1, r.top + 1).unwrap().id, id);
            focus.set_focus(Some(id), true);
        }
        state.scroll.offset = state.scroll.max_offset();
        let bottom = render(&mut state);
        assert!(!bottom.nodes().iter().any(|n| matches!(n.id, LITE | NATIVE_START | NATIVE_EXPLORER | RUNTIME)));
        assert!(bottom.nodes().iter().any(|n| n.id == 5201));
    }

    #[test]
    fn mode_buttons_are_independent_and_only_allow_valid_operations() {
        for (scale, hc) in [(1.0, false), (1.5, true)] {
            let tok = Tokens::for_style(Style::Win11Dark, hc, scale, 125);
            let check = |state: &mut StudioState, expected: [Option<bool>; MODES.len()]| {
                state.dpi_scale = scale;
                let (frame, audit) = audit_scene(&tok, tok.metrics.px(680), tok.metrics.px(760), |ctx| {
                    render_studio(state, ctx);
                });
                assert!(audit.is_ok(), "{:?}", audit.violations);
                for (mode, next) in MODES.into_iter().zip(expected) {
                    let id = button_id(mode);
                    let node = frame.focus.nodes().iter().find(|n| n.id == id).unwrap();
                    assert_eq!(node.role, UiRole::Button);
                    assert_eq!(node.enabled, next.is_some());
                    match next {
                        Some(enable) => {
                            let action = &state.actions[&id];
                            assert!(matches!(*action, StudioAction::SetWindowsMode(m, v) if m == mode && v == enable));
                            assert_eq!(actions::is_mutating(action), enable);
                        }
                        None => assert!(!state.actions.contains_key(&id)),
                    }
                }
            };
            let mut state = scene(Status::Off);
            check(&mut state, [Some(true), None, None, Some(true)]);
            assert!(state.allows_mode(LITE, Mode::Lite, true));
            assert!(state.allows_mode(RUNTIME, Mode::Runtime, true));
            assert!(!state.allows_mode(LITE, Mode::Runtime, true));
            let job = state.modes.simulate_job();
            assert!(!state.bind_watchdog(33));
            state.modes.native_start = Status::On;
            assert!(!state.allows_mode(RUNTIME, Mode::Runtime, true));
            check(&mut state, [None; MODES.len()]);
            drop(job);
            assert!(state.modes.poll());
            assert!(state.can_start_watchdog());
            check(&mut state, [Some(true), Some(false), None, Some(true)]);
            state.modes.native_start = Status::Off;
            state.modes.native_explorer = Status::On;
            check(&mut state, [Some(true), None, Some(false), Some(true)]);
            state.modes.native_explorer = Status::Off;
            state.modes.lite = Status::On;
            check(&mut state, [Some(false), Some(true), Some(true), Some(true)]);
            assert!(state.allows_mode(RUNTIME, Mode::Runtime, true));
            state.modes.runtime = Status::On;
            state.modes.hosts.start = true;
            check(&mut state, [Some(false), Some(true), Some(true), Some(false)]);
            assert!(state.allows_mode(RUNTIME, Mode::Runtime, false));
            state.modes.lite = Status::Off;
            check(&mut state, [Some(true), None, None, Some(false)]);
            state.modes.runtime = Status::Off;
            check(&mut state, [Some(true), None, None, Some(true)]);
            state.modes.lite = Status::Restricted;
            check(&mut state, [Some(false), None, None, Some(true)]);
            state.modes.lite = Status::On;
            state.locked = true;
            check(&mut state, [Some(false), None, None, None]);
            state.modes.native_start = Status::Recovery;
            state.modes.native_explorer = Status::Recovery;
            state.modes.runtime = Status::Recovery;
            check(&mut state, [Some(false); MODES.len()]);
            state.modes.lite = Status::BackupError;
            check(&mut state, [None, Some(false), Some(false), Some(false)]);
            state.modes.lite = Status::Unavailable;
            state.modes.runtime = Status::Restricted;
            check(&mut state, [None, Some(false), Some(false), Some(false)]);
            assert!(state.allows_mode(RUNTIME, Mode::Runtime, false));
            state.model.as_mut().unwrap().live.remaining = Some(90);
            check(&mut state, [None; MODES.len()]);
        }
    }

    #[test]
    fn localized_card_keeps_actions_aligned_at_narrow_widths() {
        for lang in [Lang::Zh, Lang::En] {
            for (width, scale, font, style) in [(568, 1.0, 100, Style::Win11Light), (440, 1.0, 125, Style::Win11Dark),
                (1108, 2.0, 100, Style::Win11Light)] {
                let tok = Tokens::for_style(style, false, scale, font);
                let mut state = scene(if width == 440 { Status::Off } else { Status::On });
                state.model.as_mut().unwrap().lang = lang;
                state.modes.native_start = state.modes.lite;
                let padding = tok.metrics.px(12);
                let mut height = 0;
                let (mut frame, audit) = audit_scene(&tok, width + 2 * padding, tok.metrics.px(840), |ctx| {
                    let mut col = FlexCol::new(ctx.cv.bounds().inset(padding, padding), 0);
                    draw(&mut state, ctx, &mut col);
                    height = col.total_height() + 2 * padding;
                    assert!(height <= ctx.cv.bounds().h());
                });
                assert!(audit.is_ok(), "{:?}", audit.violations);
                let nodes = frame.focus.nodes();
                assert_eq!(nodes.len(), MODES.len());
                assert!(nodes.iter().all(|n| n.rect.left == nodes[0].rect.left && n.rect.right == nodes[0].rect.right));
                assert_eq!(nodes[2].label, t!(@lang lang, "Native File Explorer · Enable", "原生资源管理器减负 · 启用"));
                assert_eq!(nodes[3].label, t!(@lang lang, "Suppress Windows Start and Search · Enable", "抑制原生开始菜单和搜索 · 启用"));
                if let Some(dir) = std::env::var_os("NATIVEBAR_MODE_PREVIEWS") {
                    let path = std::path::PathBuf::from(dir).join(format!("modes-{lang:?}-{width}.png"));
                    frame.height = height;
                    frame.bgra.truncate((frame.width * height * 4) as usize);
                    std::fs::write(path, frame.to_png()).unwrap();
                }
            }
        }
    }
}
