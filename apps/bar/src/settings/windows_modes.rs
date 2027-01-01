//! System changes are independent of the profile, factory reset and undo stack.
//! Render only the cached result. Probes and writes run outside Studio.

use super::*;
use crate::modes::{Mode, Status};
use nativebar_common::{Lang, style::mix};
use nativebar_ui::widgets::draw_named_button;

const LITE: u32 = 5300;
const SHELL: u32 = 5301;
const CANCEL: u32 = 5302;
const NATIVE_START: u32 = 5303;
const NATIVE_EXPLORER: u32 = 5304;
const RUNTIME: u32 = 5305;
// One machine-wide switch, also accessible when Explorer is the shell.
// Grouping it with Lite preferences does not make either mode a prerequisite.
const MODES: [Mode; 5] = [Mode::Lite, Mode::NativeStart, Mode::NativeExplorer, Mode::Runtime, Mode::Shell];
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
            Ok(true) => (t!(@lang lang, "Enabled. Sign out and back in.", "已启用，注销并重新登录后生效。"), ctx.tok.good),
            Ok(false) => (t!(@lang lang, "Restored. Sign out and back in.", "已还原，注销并重新登录后生效。"), ctx.tok.good),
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
        Mode::Shell => SHELL,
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

    fn mode_action(&self, mode: Mode) -> Option<bool> {
        if self.modes.busy || self.pending_save.is_some() || self.view().live.remaining.is_some() { return None; }
        self.modes.action(mode).filter(|enable| !*enable || !self.locked)
    }

    pub(super) fn confirm_mode(&mut self, id: u32, mode: Mode, enable: bool) -> bool {
        let armed = self.armed_confirm.take();
        if id != button_id(mode) || self.mode_action(mode) != Some(enable) { return false; }
        // A queued second press before WM_PAINT must also wait for the
        // confirmation frame, where Cancel is registered beside Confirm.
        if mode == Mode::Shell && enable && (armed != Some(id) || !self.actions.contains_key(&CANCEL)) {
            self.armed_confirm = Some(id);
            return false;
        }
        true
    }
}

fn copy(mode: Mode, lang: Lang) -> (&'static str, &'static str) {
    match mode {
        Mode::Lite => (
            t!(@lang lang, "Lite mode", "精简模式"),
            t!(@lang lang, "All users (UAC). Turns off the Search UI, Explorer preloading and Widgets at next sign-in.", "所有用户 · 需 UAC。下次登录关闭搜索界面、资源管理器预加载和小组件。"),
        ),
        Mode::NativeStart => (
            t!(@lang lang, "Native Start menu", "原生开始菜单减负"),
            t!(@lang lang, "Your account only. Hides Windows 11 recommendations, recent items, new apps and tips where supported.", "仅当前用户。隐藏推荐、最近项目、新增应用和个性化提示。"),
        ),
        Mode::NativeExplorer => (
            t!(@lang lang, "Native File Explorer", "原生资源管理器减负"),
            t!(@lang lang, "Your account only. Opens This PC and hides recent files, frequent folders, cloud suggestions and the Preview and Details panes.", "仅当前用户。默认打开“此电脑”，隐藏最近文件、常用文件夹和云端推荐，关闭预览与详细信息窗格。"),
        ),
        Mode::Shell => (
            t!(@lang lang, "Standalone Shell (experimental)", "独立 Shell（实验）"),
            t!(@lang lang, "Per-user installs only. NativeBar replaces Explorer at next sign-in. Desktop features and startup apps may stop working.", "仅当前用户安装版。下次登录替换 Explorer，可能影响桌面和应用自启。"),
        ),
        Mode::Runtime => (
            t!(@lang lang, "Suppress Windows Start and Search", "抑制原生开始菜单和搜索"),
            t!(@lang lang, "Shared by Lite mode and Standalone Shell. All users (UAC). Only affects ShellAppRuntime. Explorer may still start both.",
                "精简模式与独立 Shell 共用，影响所有用户，需管理员授权。仅针对 ShellAppRuntime，Explorer 仍可能启动这两项。"),
        ),
    }
}

fn status_label(mode: Mode, status: Status, lite: Status, lang: Lang) -> &'static str {
    match status {
        Status::Off if mode.requires_lite() && lite != Status::On =>
            t!(@lang lang, "Requires Lite", "需精简模式"),
        Status::Off => t!(@lang lang, "Off", "未启用"),
        Status::On => t!(@lang lang, "On", "已启用"),
        Status::Recovery => t!(@lang lang, "Restore needed", "需还原"),
        Status::Restricted => t!(@lang lang, "Read access restricted", "策略读取受限"),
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
            Status::Recovery | Status::Restricted => ctx.tok.warn,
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
    let enable_shell = t!(@lang lang, "Enable…", "启用…");
    let restore = t!(@lang lang, "Restore", "还原");
    let cancel = t!(@lang lang, "Cancel", "取消");
    let confirm = t!(@lang lang, "Replace Explorer", "确认替换 Explorer");
    // Reserve the same button column even while confirming a Shell change.
    let button_w = [enable, enable_shell, restore, cancel].into_iter()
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
        let (name, description) = copy(mode, lang);
        let tag = if mode == Mode::Shell && status == Status::On && state.modes.recovery.as_ref().is_some_and(|r| r.once) {
            t!(@lang lang, "Once", "仅一次")
        } else { status_label(mode, status, state.modes.lite, lang) };
        let tag_w = ctx.cv.measure(tag, m.font_caption, 600, 0, false).0 + m.px(14);
        let indent = if mode.requires_lite() || mode == Mode::Runtime { m.px(18) } else { 0 };
        let body_w = (width - indent - button_w - m.pad_card).max(1);
        let name_w = ctx.cv.measure(name, m.font_body, 600, 0, false).0 + m.px(3);
        let name_h = ctx.cv.measure(name, m.font_body, 600, body_w, true).1 + m.px(2);
        let tag_h = m.font_caption + m.px(8);
        let mut heading_h = if name_w + m.gap_row + tag_w <= body_w { name_h.max(tag_h) } else { name_h + tag_h };
        if mode == Mode::Shell { heading_h = heading_h.max(m.ctrl_h); }
        heights.push(heading_h + m.px(2) + text_height(description, body_w));
        Row { mode, status, action, name, description, tag, tag_w, name_w, heading_h, indent }
    });
    let note = t!(@lang lang, "Unavailable during a trial", "试用期间无法更改 Windows 模式");
    if trial { heights.push(text_height(note, width)); }
    let badge = state.modes.busy.then_some((t!(@lang lang, "Working…", "处理中…"), ctx.tok.accent));
    draw_card_block(ctx, col, false, ('\u{E770}', title(lang), badge), &heights, |ctx, inner| {
        for (i, row) in rows.into_iter().enumerate() {
            let area = inner.next(heights[i]);
            if row.indent > 0 {
                let line = RectI::from_xywh(area.left + m.px(5), area.top, m.px(2),
                    area.h() + if row.mode.requires_lite() { m.gap_row } else { 0 });
                ctx.cv.fill_rect(line, ctx.tok.border_subtle);
            } else if row.mode == Mode::Shell {
                ctx.cv.hline(area.left as f32, area.right as f32, (area.top - m.gap_row / 2) as f32, ctx.tok.border_subtle, m.scale);
            }
            let (_, content) = area.split_left(row.indent, 0);
            let (body, button) = content.split_right(button_w, m.pad_card);
            let button = RectI::from_xywh(button.left, button.top + (button.h() - m.ctrl_h) / 2, button.w(), m.ctrl_h);
            let (heading, desc) = body.split_top(row.heading_h, m.px(2));
            if row.mode == Mode::Shell && state.armed_confirm == Some(SHELL) && row.action == Some(true) {
                // Cancel stays under the original pointer so a double-click cannot approve.
                state.bind(CANCEL, StudioAction::CancelConfirm);
                draw_button(ctx, SHELL, heading, confirm, ButtonKind::ConfirmArmed, true);
                draw_button(ctx, CANCEL, button, cancel, ButtonKind::Secondary, true);
            } else {
                row.heading(ctx, heading);
                let (label, kind) = match (row.mode, row.status) {
                    (_, Status::On | Status::Recovery | Status::Restricted) => (restore, ButtonKind::Secondary),
                    (Mode::Lite, _) => (enable, ButtonKind::Primary),
                    (Mode::Shell, _) => (enable_shell, ButtonKind::Secondary),
                    _ => (enable, ButtonKind::Secondary),
                };
                draw_named_button(ctx, button_id(row.mode), button, label, format!("{} · {label}", row.name), kind, row.action.is_some());
            }
            ctx.cv.text(row.description, desc, m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, true);
        }
        if trial {
            ctx.cv.text(note, inner.next(heights[MODES.len()]), m.font_caption, 500, ctx.tok.ink_primary, TextAlign::Left, true);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use nativebar_ui::{UiRole, headless::audit_scene};

    fn scene(lite: Status, shell: Status) -> StudioState {
        let mut state = StudioState { active_pillar: 5, ..StudioState::default() };
        state.model.as_mut().unwrap().live.remaining = None;
        state.modes.lite = lite;
        state.modes.native_supported = true;
        state.modes.native_start = Status::Off;
        state.modes.native_explorer = Status::Off;
        state.modes.shell = shell;
        state.modes.runtime = Status::Off;
        state
    }

    #[test]
    fn result_expires_three_seconds_after_delivery_and_replaces_older_tips() {
        let mut s = scene(Status::On, Status::Off);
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
            let mut s = scene(Status::On, Status::Off);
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
        for query in ["精简模式", "独立 shell", "explorer", "lite mode", "widgets", "原生开始菜单减负", "最近添加", "native start menu", "个性化提示",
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
    fn native_options_require_lite_only_when_enabling_and_need_no_confirmation() {
        let mut state = scene(Status::On, Status::Off);
        assert!(state.confirm_mode(NATIVE_START, Mode::NativeStart, true));
        assert!(state.confirm_mode(NATIVE_EXPLORER, Mode::NativeExplorer, true));
        assert!(!state.confirm_mode(NATIVE_START, Mode::NativeExplorer, true));
        assert_eq!(state.armed_confirm, None);
        for lite in [Status::Off, Status::Recovery, Status::Unavailable] {
            state.modes.lite = lite;
            state.modes.native_start = Status::Off;
            state.modes.native_explorer = Status::Off;
            assert!(!state.confirm_mode(NATIVE_START, Mode::NativeStart, true));
            assert!(!state.confirm_mode(NATIVE_EXPLORER, Mode::NativeExplorer, true));
            for changed in [Status::On, Status::Recovery] {
                state.modes.native_start = changed;
                state.modes.native_explorer = changed;
                assert!(!state.confirm_mode(NATIVE_START, Mode::NativeStart, true));
                assert!(state.confirm_mode(NATIVE_START, Mode::NativeStart, false));
                assert!(!state.confirm_mode(NATIVE_EXPLORER, Mode::NativeExplorer, true));
                assert!(state.confirm_mode(NATIVE_EXPLORER, Mode::NativeExplorer, false));
            }
        }
        assert!(state.undo_stack.is_empty());
    }

    #[test]
    fn lite_is_direct_but_shell_enable_needs_two_matching_presses() {
        let mut state = scene(Status::Off, Status::Off);
        let tok = state.view().tokens;
        let render = |s: &mut StudioState| {
            let (frame, audit) = audit_scene(&tok, 680, 460, |ctx| render_studio(s, ctx));
            assert!(audit.is_ok(), "{:?}", audit.violations);
            frame.focus
        };
        let initial = render(&mut state);
        let button = initial.nodes().iter().find(|node| node.id == SHELL).unwrap().rect;
        assert!(state.confirm_mode(LITE, Mode::Lite, true));
        assert!(!state.confirm_mode(SHELL, Mode::Shell, true));
        assert_eq!(state.armed_confirm, Some(SHELL));
        assert!(state.confirm_mode(LITE, Mode::Lite, true));
        assert_eq!(state.armed_confirm, None);
        assert!(!state.confirm_mode(SHELL, Mode::Shell, true));
        assert!(!state.confirm_mode(SHELL, Mode::Shell, true));
        let armed = render(&mut state);
        assert_eq!(armed.hit_test(button.left + 1, button.top + 1).unwrap().id, CANCEL);
        assert!(matches!(state.actions.get(&CANCEL), Some(StudioAction::CancelConfirm)));
        assert!(state.confirm_mode(SHELL, Mode::Shell, true));
        assert_eq!(state.armed_confirm, None);
        state.modes.shell = Status::Recovery;
        assert!(!state.confirm_mode(SHELL, Mode::Shell, true));
        assert!(state.confirm_mode(SHELL, Mode::Shell, false));
        assert!(state.undo_stack.is_empty());
    }

    #[test]
    fn short_view_scrolls_between_modes_and_advanced_controls() {
        let mut state = scene(Status::On, Status::On);
        state.expand_system = true;
        let tok = Tokens::for_style(Style::Win11Light, false, 1.0, 125);
        let render = |s: &mut StudioState| {
            let (frame, audit) = audit_scene(&tok, 664, 420, |ctx| render_studio(s, ctx));
            assert!(audit.is_ok(), "{:?}", audit.violations);
            frame.focus
        };
        let mut focus = render(&mut state);
        focus.set_focus(Some(LITE), true);
        for id in [NATIVE_START, NATIVE_EXPLORER, RUNTIME, SHELL] {
            assert_eq!(focus.step_and_reveal(true, &mut state.scroll), Some(id));
            focus = render(&mut state);
            let r = focus.nodes().iter().find(|n| n.id == id).unwrap().rect;
            assert!(r.h() >= tok.metrics.ctrl_h);
            assert_eq!(focus.hit_test(r.left + 1, r.top + 1).unwrap().id, id);
            focus.set_focus(Some(id), true);
        }
        state.scroll.offset = state.scroll.max_offset();
        let bottom = render(&mut state);
        assert!(!bottom.nodes().iter().any(|n| matches!(n.id, LITE | NATIVE_START | NATIVE_EXPLORER | SHELL | RUNTIME)));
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
            let mut state = scene(Status::Off, Status::Off);
            check(&mut state, [Some(true), None, None, Some(true), Some(true)]);
            assert!(state.confirm_mode(RUNTIME, Mode::Runtime, true));
            assert!(!state.confirm_mode(SHELL, Mode::Runtime, true));
            assert!(!state.confirm_mode(SHELL, Mode::Shell, true));
            check(&mut state, [Some(true), None, None, Some(true), Some(true)]);
            state.modes.busy = true;
            state.modes.native_start = Status::On;
            assert!(!state.confirm_mode(SHELL, Mode::Shell, true));
            check(&mut state, [None; MODES.len()]);
            state.modes.busy = false;
            check(&mut state, [Some(true), Some(false), None, Some(true), Some(true)]);
            state.modes.native_start = Status::Off;
            state.modes.native_explorer = Status::On;
            check(&mut state, [Some(true), None, Some(false), Some(true), Some(true)]);
            state.modes.native_explorer = Status::Off;
            state.modes.lite = Status::On;
            check(&mut state, [Some(false), Some(true), Some(true), Some(true), Some(true)]);
            // Machine installations can use Lite mode with no standalone
            // shell support. Both paths use the same toggle and backup.
            state.modes.shell = Status::Unavailable;
            check(&mut state, [Some(false), Some(true), Some(true), Some(true), None]);
            assert!(state.confirm_mode(RUNTIME, Mode::Runtime, true));
            state.modes.runtime = Status::On;
            check(&mut state, [Some(false), Some(true), Some(true), Some(false), None]);
            assert!(state.confirm_mode(RUNTIME, Mode::Runtime, false));
            state.modes.lite = Status::Off;
            state.modes.shell = Status::On;
            check(&mut state, [Some(true), None, None, Some(false), Some(false)]);
            state.modes.runtime = Status::Off;
            check(&mut state, [Some(true), None, None, Some(true), Some(false)]);
            state.modes.shell = Status::Off;
            state.modes.lite = Status::Restricted;
            check(&mut state, [Some(false), None, None, Some(true), Some(true)]);
            state.modes.lite = Status::On;
            state.locked = true;
            check(&mut state, [Some(false), None, None, None, None]);
            state.modes.native_start = Status::Recovery;
            state.modes.native_explorer = Status::Recovery;
            state.modes.shell = Status::Recovery;
            state.modes.runtime = Status::Recovery;
            check(&mut state, [Some(false); MODES.len()]);
            state.modes.lite = Status::Unavailable;
            state.modes.runtime = Status::Restricted;
            check(&mut state, [None, Some(false), Some(false), Some(false), Some(false)]);
            assert!(state.confirm_mode(RUNTIME, Mode::Runtime, false));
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
                let mut state = scene(if width == 440 { Status::Off } else { Status::On }, Status::Off);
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
                assert_eq!(nodes[4].id, SHELL);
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
