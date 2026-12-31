//! Tracked "Modified Only" filter list comparing live settings against defaults,
//! with deep-link anchors and single-click per-item revert.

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
    pub(super) anchor: StudioAnchor,
    pub(super) def_val: String,
    pub(super) cur_val: String,
}

fn on_off(on: bool) -> String {
    if on { t!("Вкл.", "On", zh: "开启") } else { t!("Выкл.", "Off", zh: "关闭") }.to_string()
}

pub(super) fn collect_modified() -> Vec<ModifiedEntry> {
    let mut out = Vec::new();
    let mut push = |key, label, anchor, def_val: String, cur_val: String| {
        if def_val != cur_val {
            out.push(ModifiedEntry { key, label, anchor, def_val, cur_val });
        }
    };

    // Tab 0: Appearance & Glass
    push("opacity", t!("Прозрачность панели", "Taskbar Opacity", zh: "任务栏不透明度"), StudioAnchor::Appearance, "100%".into(), format!("{}%", st::bar_opacity()));
    push("startOpacity", t!("Прозрачность Пуска", "Start Menu Opacity", zh: "开始菜单不透明度"), StudioAnchor::Appearance, format!("{}%", crate::DEFAULT_FLYOUT_OPACITY), format!("{}%", crate::start_opacity()));
    push("calOpacity", t!("Прозрачность календаря", "Calendar Opacity", zh: "日历通知不透明度"), StudioAnchor::Appearance, format!("{}%", crate::DEFAULT_FLYOUT_OPACITY), format!("{}%", crate::cal_opacity()));
    push("notesOpacity", t!("Прозрачность панели заметок", "Notes Panel Opacity", zh: "便笺弹窗不透明度"), StudioAnchor::Appearance, format!("{}%", crate::DEFAULT_NOTES_OPACITY), format!("{}%", crate::notes_opacity()));
    push("desktopNotesOpacity", t!("Прозрачность заметок на рабочем столе", "Desktop Notes Opacity", zh: "桌面便利贴不透明度"), StudioAnchor::Appearance, format!("{}%", crate::DEFAULT_NOTES_OPACITY), format!("{}%", crate::desktop_notes_opacity()));
    let ad = autodark::config();
    push("autoDark", t!("Режим AutoDark", "AutoDark Mode", zh: "深浅自动切换"), StudioAnchor::AutoDark, AutoDarkMode::Fixed.name().into(), ad.mode.name().into());
    let c_cur = if st::corners() == st::Corners::Square { "square" } else { "round" };
    push("corners", t!("Углы", "Corners", zh: "圆角风格"), StudioAnchor::AutoDark, "round".into(), c_cur.into());
    push("indicator", t!("Индикатор", "Indicator", zh: "运行指示条"), StudioAnchor::AutoDark, "0".into(), crate::opt(Opt::IndicatorStyle).to_string());

    // Tab 1: Layout & Screens
    push("side", t!("Край экрана", "Screen Edge", zh: "停靠边缘"), StudioAnchor::Layout, "bottom".into(), st::side().name().into());
    push("alignLeft", t!("Выравнивание слева", "Align Left", zh: "图标靠左对齐"), StudioAnchor::Layout, on_off(!i18n::win11()), on_off(st::align_left()));
    push("floating", t!("Плавающая капсула", "Floating Dock", zh: "悬浮胶囊模式"), StudioAnchor::Layout, on_off(false), on_off(st::floating()));
    push("fitContent", t!("Ширина по значкам", "Fit Content", zh: "随图标收缩宽度"), StudioAnchor::Layout, on_off(false), on_off(crate::opt(Opt::FitContent) != 0));
    let ah = match st::autohide_mode() { st::AutoHide::Off => "off", st::AutoHide::Smart => "smart", st::AutoHide::Always => "always" };
    push("autoHide", t!("Автоскрытие", "Auto-Hide", zh: "自动隐藏"), StudioAnchor::Layout, "off".into(), ah.into());
    push("primaryMonitor", t!("Главный монитор", "Primary Monitor", zh: "主任务栏屏幕"), StudioAnchor::MultiMonitor, "primary".into(), crate::barmon::chosen().unwrap_or_else(|| "primary".into()));
    push("secondBars", t!("Панель на всех экранах", "Secondary Bars", zh: "副屏独立任务栏"), StudioAnchor::MultiMonitor, on_off(true), on_off(second::enabled()));

    // Tab 2: Start & Clock
    let sp = crate::start_prefs::current();
    push("startPinCols", t!("Колонок закреплённых", "Start Pinned Cols", zh: "开始菜单列数"), StudioAnchor::Modules, "4".into(), sp.cols().to_string());
    push("startPinRows", t!("Строк закреплённых", "Start Pinned Rows", zh: "开始菜单行数"), StudioAnchor::Modules, "2".into(), sp.rows().to_string());
    push("showLunar", t!("Лунный календарь", "Lunar Calendar", zh: "农历与 24 节气"), StudioAnchor::ClockFormat, on_off(false), on_off(crate::opt(Opt::ShowLunar) != 0));
    push("showSeconds", t!("Секунды в часах", "Clock Seconds", zh: "时钟显示秒数"), StudioAnchor::ClockFormat, on_off(false), on_off(clock_format::seconds()));
    push("calNoNotifs", t!("Скрыть уведомления", "Hide Notifications", zh: "隐藏日历通知"), StudioAnchor::ClockFormat, on_off(false), on_off(crate::opt(Opt::CalNoNotifs) != 0));
    push("notesPos", t!("Позиция заметок", "Sticky Notes Position", zh: "任务栏便笺位置"), StudioAnchor::ClockFormat, "0".into(), crate::opt(Opt::NotesPos).to_string());
    push("barPomo", t!("Помодоро на панели", "Taskbar Pomodoro", zh: "任务栏番茄钟"), StudioAnchor::ClockFormat, on_off(true), on_off(crate::opt(Opt::HideBarPomo) == 0));

    // Tab 3: System Tray
    push("trayAll", t!("Показывать все значки", "Show All Tray Icons", zh: "展开全部托盘图标"), StudioAnchor::TrayManager, on_off(false), on_off(st::tray_all()));

    // Tab 5: Habits & System
    push("neverCombine", t!("Не группировать окна", "Never Combine", zh: "从不合并窗口"), StudioAnchor::Interaction, on_off(false), on_off(crate::opt(Opt::NeverCombine) != 0));
    push("wheelBright", t!("Колесо яркости/звука", "Wheel Brightness/Volume", zh: "滚轮调亮度/音量"), StudioAnchor::Interaction, on_off(false), on_off(crate::opt(Opt::WheelBright) != 0));
    push(
        "location",
        t!("Город", "Location", zh: "所在城市"),
        StudioAnchor::SystemSafety,
        crate::weather::city_short_label(0).into(),
        crate::weather::current_display_short(),
    );
    push("fontPct", t!("Масштаб текста", "Font Scale", zh: "界面字体缩放"), StudioAnchor::SystemSafety, "100%".into(), format!("{}%", match crate::opt(Opt::FontPct) { 0 => 100, v => v }));
    out
}

pub(super) fn revert_key(key: &str) -> ConfigPatch {
    let p = ConfigPatch::default();
    match key {
        "opacity" => actions::opacity_patch(100),
        "startOpacity" => p.opt(Opt::StartOpacity, 0),
        "calOpacity" => p.opt(Opt::CalOpacity, 0),
        "notesOpacity" => p.opt(Opt::NotesOpacity, 0),
        "desktopNotesOpacity" => p.opt(Opt::DesktopNotesOpacity, 0),
        "autoDark" => p.autodark(autodark::AutoDarkConfig { mode: AutoDarkMode::Fixed, ..autodark::config() }),
        "corners" => p.corners(st::Corners::Style),
        "indicator" => p.opt(Opt::IndicatorStyle, 0),
        "side" => p.reset_side(),
        "alignLeft" => p.align_left(!i18n::win11()),
        "floating" => p.floating(false),
        "fitContent" => p.opt(Opt::FitContent, 0),
        "autoHide" => p.autohide(st::AutoHide::Off),
        "primaryMonitor" => p.user_file("topbar-bar-monitor.txt", None),
        "secondBars" => p.user_file("topbar-primary-only.txt", None),
        "startPinCols" => p.start_pin_cols(4),
        "startPinRows" => p.start_pin_rows(2),
        "showLunar" => p.opt(Opt::ShowLunar, 0),
        "showSeconds" => clock_format::current().with_seconds(false).patch(),
        "calNoNotifs" => p.opt(Opt::CalNoNotifs, 0),
        "notesPos" => p.opt(Opt::NotesPos, 0),
        "barPomo" => p.opt(Opt::HideBarPomo, 0),
        "trayAll" => p.tray_all(false),
        "neverCombine" => p.opt(Opt::NeverCombine, 0),
        "wheelBright" => p.opt(Opt::WheelBright, 0),
        "location" => {
            let mut cfg = autodark::config();
            cfg.sun_lat_x10 = crate::weather::city_lat_x10(0);
            p.start_weather_city(0).autodark(cfg)
        }
        "fontPct" => p.opt(Opt::FontPct, 0),
        _ => p,
    }
}

pub(super) fn draw_modified_view(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol, list: &[ModifiedEntry]) {
    let m = ctx.tok.metrics;
    if list.is_empty() {
        let card = col.next(m.px(88));
        draw_card_shell(ctx, card, false);
        let mut inner = FlexCol::new(card.inset(m.pad_card, m.pad_card), m.gap_row);
        ctx.cv.text(
            t!("Все настройки соответствуют значениям по умолчанию", "All tracked settings are at default values", zh: "当前所有设置均为默认值"),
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
    let title = tf!("Изменённые ({})", "Modified Settings ({})", zh: "已修改项（{} 项）", list.len());
    ctx.cv.text(&title, hl, m.font_section, 650, ctx.tok.ink_primary, TextAlign::Left, false);
    state.bind(6000, StudioAction::ToggleModifiedOnly);
    draw_button(ctx, 6000, hr, t!("Назад", "Back", zh: "返回"), ButtonKind::Subtle, true);

    for (idx, item) in list.iter().enumerate() {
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
        draw_button(ctx, rid, rev_r, t!("Сброс", "Revert", zh: "还原"), ButtonKind::Secondary, !state.locked && state.pending_save.is_none());
    }
}
