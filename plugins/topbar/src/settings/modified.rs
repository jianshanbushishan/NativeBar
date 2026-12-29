//! Tracked "Modified Only" filter list comparing live settings against defaults, with exact
//! `(tab, sub_tab, anchor)` deep links, per-item revert, and dirty indicators for sub-tab pills.

use super::*;
use winrust_common::{
    autodark::{self, AutoDarkMode},
    ipc::StudioAnchor,
    style as st,
};
use winrust_ui::{
    TextAlign,
    layout::FlexCol,
    widgets::{ButtonKind, UiCtx, draw_button, draw_card_shell},
};

#[derive(Clone, Debug)]
pub(super) struct ModifiedEntry {
    pub(super) key: &'static str,
    pub(super) label: &'static str,
    pub(super) tab: usize,
    pub(super) sub: usize,
    pub(super) anchor: StudioAnchor,
    pub(super) def_val: String,
    pub(super) cur_val: String,
}

fn on_off(on: bool) -> String {
    if on { t!("Вкл.", "On", zh: "开启") } else { t!("Выкл.", "Off", zh: "关闭") }.to_string()
}

pub(super) fn collect_modified() -> Vec<ModifiedEntry> {
    let mut out = Vec::new();
    let mut push = |key, label, tab, sub, anchor, def_val: String, cur_val: String| {
        if def_val != cur_val {
            out.push(ModifiedEntry { key, label, tab, sub, anchor, def_val, cur_val });
        }
    };

    let ad = autodark::config();
    push("autoDark", t!("Режим AutoDark", "AutoDark Mode", zh: "切换方式"), 0, 1, StudioAnchor::AutoDark, AutoDarkMode::Fixed.name().into(), ad.mode.name().into());
    push("opacity", t!("Непрозрачность", "Bar Opacity", zh: "任务栏不透明度"), 0, 1, StudioAnchor::AutoDark, "100%".into(), format!("{}%", st::bar_opacity()));
    let c_cur = if st::corners() == st::Corners::Square { "square" } else { "round" };
    push("corners", t!("Углы", "Corners", zh: "圆角风格"), 0, 1, StudioAnchor::AutoDark, "round".into(), c_cur.into());
    push("flatBar", t!("Плоская панель", "Flat Bar", zh: "扁平无边框"), 0, 1, StudioAnchor::AutoDark, on_off(false), on_off(crate::opt(Opt::FlatBar) != 0));
    push("dimIdle", t!("OLED затемнение", "OLED Dimming", zh: "OLED 空闲暗化"), 0, 1, StudioAnchor::AutoDark, on_off(false), on_off(crate::opt(Opt::DimIdle) != 0));

    push("side", t!("Край экрана", "Screen Edge", zh: "停靠边缘"), 1, 0, StudioAnchor::Layout, "bottom".into(), st::side().name().into());
    push("floating", t!("Плавающая капсула", "Floating Dock", zh: "悬浮胶囊模式"), 1, 0, StudioAnchor::Layout, on_off(false), on_off(st::floating()));
    push("fitContent", t!("Ширина по значкам", "Fit Content", zh: "自适应内容宽度"), 1, 0, StudioAnchor::Layout, on_off(false), on_off(crate::opt(Opt::FitContent) != 0));
    let ah = match st::autohide_mode() { st::AutoHide::Off => "off", st::AutoHide::Smart => "smart", st::AutoHide::Always => "always" };
    push("autoHide", t!("Автоскрытие", "Auto-Hide", zh: "智能自动隐藏"), 1, 0, StudioAnchor::Layout, "off".into(), ah.into());
    let app_ic = crate::opt(Opt::AppIconPx);
    push("appIconPx", t!("Значки", "Icon Size", zh: "应用图标尺寸"), 1, 0, StudioAnchor::Layout, "auto".into(), if app_ic == 0 { "auto".into() } else { format!("{app_ic}px") });
    push("primaryMonitor", t!("Главный монитор", "Primary Monitor", zh: "主任务栏显示器"), 1, 1, StudioAnchor::MultiMonitor, "primary".into(), crate::barmon::chosen().unwrap_or_else(|| "primary".into()));
    push("secondBars", t!("Панель на всех экранах", "Secondary Bars", zh: "副屏独立任务栏"), 1, 1, StudioAnchor::MultiMonitor, on_off(true), on_off(second::enabled()));

    push("alignLeft", t!("Выравнивание слева", "Align Left", zh: "应用靠左对齐"), 2, 0, StudioAnchor::Modules, on_off(!i18n::win11()), on_off(st::align_left()));
    push("pomoPill", t!("Капсула Помодоро", "Pomodoro Pill", zh: "任务栏番茄钟胶囊"), 3, 0, StudioAnchor::Telemetry, on_off(false), on_off(crate::opt(Opt::PomoPill) != 0));
    push("todoPill", t!("Капсула задач", "To-Do Pill", zh: "微待办进度胶囊"), 3, 0, StudioAnchor::Telemetry, on_off(false), on_off(crate::opt(Opt::TodoPill) != 0));
    push("cpuMode", "CPU", 3, 0, StudioAnchor::Telemetry, "0".into(), crate::opt(Opt::CpuWidget).to_string());
    push("memWidget", "RAM", 3, 0, StudioAnchor::Telemetry, on_off(false), on_off(crate::opt(Opt::MemWidget) != 0));
    push("gpuWidget", "GPU", 3, 0, StudioAnchor::Telemetry, on_off(false), on_off(crate::opt(Opt::GpuWidget) != 0));
    push("showLunar", t!("Лунный календарь", "Lunar Calendar", zh: "农历与 24 节气"), 4, 0, StudioAnchor::ClockFormat, on_off(false), on_off(crate::opt(Opt::ShowLunar) != 0));
    let cf = clock_format::current();
    push("showSeconds", t!("Секунды в часах", "Clock Seconds", zh: "时钟显示秒数"), 4, 0, StudioAnchor::ClockFormat, on_off(false), on_off(clock_format::seconds()));
    push("clockInline", t!("Часы в одну строку", "Single-Line Clock", zh: "日期时间单行显示"), 4, 0, StudioAnchor::ClockFormat, on_off(false), on_off(cf.inline));

    push("neverCombine", t!("Не группировать окна", "Never Combine", zh: "从不合并窗口"), 6, 0, StudioAnchor::Interaction, on_off(false), on_off(crate::opt(Opt::NeverCombine) != 0));
    push("indicator", t!("Индикатор", "Indicator", zh: "运行指示条"), 6, 0, StudioAnchor::Interaction, "0".into(), crate::opt(Opt::IndicatorStyle).to_string());
    push("noGameSilent", t!("Тихий режим в играх", "Game Silent Mode", zh: "全屏游戏自动静默"), 6, 1, StudioAnchor::Interaction, on_off(true), on_off(crate::opt(Opt::NoGameSilent) == 0));
    push("batterySaver", t!("Экономия батареи", "Battery Saver", zh: "电池模式自动节能"), 6, 1, StudioAnchor::Interaction, on_off(false), on_off(crate::opt(Opt::BatterySaver) != 0));
    push("privacyMode", t!("Режим конфиденциальности", "Privacy Mode", zh: "演示/录屏隐私保护"), 6, 1, StudioAnchor::Interaction, on_off(false), on_off(crate::opt(Opt::PrivacyMode) != 0));
    push("blockF1", t!("Блокировать F1", "Block F1", zh: "屏蔽单按 F1"), 6, 2, StudioAnchor::Interaction, on_off(false), on_off(preferences::get("BlockF1", 0) != 0));
    push("fontPct", t!("Масштаб текста", "Font Scale", zh: "界面字体缩放"), 8, 0, StudioAnchor::SystemSafety, "100%".into(), format!("{}%", match crate::opt(Opt::FontPct) { 0 => 100, v => v }));
    out
}

pub(super) fn subtab_has_modified(tab: usize, sub: usize) -> bool {
    collect_modified().iter().any(|e| e.tab == tab && e.sub == sub)
}

pub(super) unsafe fn revert_key(key: &str) {
    match key {
        "autoDark" => {
            let mut cfg = autodark::config();
            cfg.mode = AutoDarkMode::Fixed;
            let _ = autodark::save_config(&cfg);
        }
        "opacity" => actions::apply_opacity_pct(100),
        "corners" => { let _ = st::try_set_corners(st::Corners::Style); }
        "flatBar" => crate::set_opt(Opt::FlatBar, 0),
        "dimIdle" => crate::set_opt(Opt::DimIdle, 0),
        "side" => st::reset_side(),
        "floating" => st::set_floating(false),
        "fitContent" => crate::set_opt(Opt::FitContent, 0),
        "autoHide" => st::set_autohide_mode(st::AutoHide::Off),
        "appIconPx" => { crate::set_opt(Opt::AppIconPx, 0); reload_icons_if_needed(); }
        "primaryMonitor" => { crate::barmon::set_chosen(""); crate::refresh_windows(); }
        "secondBars" => second::set_enabled(true),
        "alignLeft" => st::set_align_left(!i18n::win11()),
        "pomoPill" => crate::set_opt(Opt::PomoPill, 0),
        "todoPill" => crate::set_opt(Opt::TodoPill, 0),
        "cpuMode" => { crate::set_opt(Opt::CpuWidget, 0); crate::widgets::poll(); }
        "memWidget" => { crate::set_opt(Opt::MemWidget, 0); crate::widgets::poll(); }
        "gpuWidget" => { crate::set_opt(Opt::GpuWidget, 0); crate::widgets::poll(); }
        "showLunar" => crate::set_opt(Opt::ShowLunar, 0),
        "showSeconds" => {
            if !clock_format::custom_time() && crate::SHOW_SECONDS.get() {
                crate::set_system_clock_seconds(false);
            }
            let f = clock_format::current();
            clock_format::save(clock_format::Format { seconds: false, ..f });
        }
        "clockInline" => { let f = clock_format::current(); clock_format::save(clock_format::Format { inline: false, ..f }); }
        "neverCombine" => { crate::set_opt(Opt::NeverCombine, 0); refresh_buttons(); }
        "indicator" => crate::set_opt(Opt::IndicatorStyle, 0),
        "noGameSilent" => crate::set_opt(Opt::NoGameSilent, 0),
        "batterySaver" => crate::set_opt(Opt::BatterySaver, 0),
        "privacyMode" => { crate::set_opt(Opt::PrivacyMode, 0); fly_refresh(); }
        "blockF1" => preferences::put("BlockF1", 0),
        "fontPct" => crate::set_opt(Opt::FontPct, 0),
        _ => {}
    }
    second::invalidate();
    relook(true);
}

pub(super) fn draw_modified_view(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let list = collect_modified();
    if list.is_empty() {
        let card = col.next(m.px(88));
        draw_card_shell(ctx, card, false);
        let mut inner = FlexCol::new(card.inset(m.pad_card, m.pad_card), m.gap_row);
        ctx.cv.text(
            t!("Все настройки соответствуют значениям по умолчанию", "All tracked settings are at default values", zh: "当前所有配置均为出厂默认值"),
            inner.next(m.px(28)),
            m.font_body,
            650,
            ctx.tok.ink_primary,
            TextAlign::Center,
            false,
        );
        let br = inner.next(m.ctrl_h);
        state.bind(6000, StudioAction::ToggleModifiedOnly);
        draw_button(ctx, 6000, br.inset(br.w() / 3, 0), t!("Назад", "Back to Settings", zh: "返回设置页"), ButtonKind::Secondary, true);
        return;
    }

    let hdr_h = m.px(28);
    let total_h = m.pad_card * 2 + hdr_h + m.gap_row + list.len() as i32 * (m.row_min_h + m.gap_row) - m.gap_row;
    let card = col.next(total_h);
    draw_card_shell(ctx, card, false);
    let mut inner = FlexCol::new(card.inset(m.pad_card, m.pad_card), m.gap_row);
    let (hl, hr) = inner.next(hdr_h).split_right(m.px(74), m.px(8));
    let title = tf!("Изменённые ({})", "Modified Settings ({})", zh: "已修改项清单（{} 项）", list.len());
    ctx.cv.text(&title, hl, m.font_section, 650, ctx.tok.ink_primary, TextAlign::Left, false);
    state.bind(6000, StudioAction::ToggleModifiedOnly);
    draw_button(ctx, 6000, hr, t!("Назад", "Back", zh: "返回"), ButtonKind::Subtle, true);

    for (idx, item) in list.into_iter().enumerate() {
        let row_r = inner.next(m.row_min_h);
        let (lbl_r, btn_area) = row_r.inset(m.px(8), m.px(2)).split_right(m.px(138), m.px(8));
        let mid = lbl_r.top + (lbl_r.h() * 54) / 100;
        ctx.cv.text(item.label, RectI::new(lbl_r.left, lbl_r.top, lbl_r.right, mid), m.font_body, 600, ctx.tok.ink_primary, TextAlign::Left, false);
        ctx.cv.text(&format!("{} → {}", item.def_val, item.cur_val), RectI::new(lbl_r.left, mid, lbl_r.right, lbl_r.bottom), m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, false);

        let (jump_r, rev_r) = btn_area.inset(0, m.px(4)).split_left(m.px(64), m.px(6));
        let jid = 6010 + (idx as u32) * 2;
        let rid = jid + 1;
        state.bind(jid, StudioAction::JumpAnchor(item.anchor));
        state.bind(rid, StudioAction::RevertModified(item.key));
        draw_button(ctx, jid, jump_r, t!("Перейти", "Locate", zh: "定位"), ButtonKind::Subtle, true);
        draw_button(ctx, rid, rev_r, t!("Сброс", "Revert", zh: "还原"), ButtonKind::Secondary, !state.locked);
    }
}
