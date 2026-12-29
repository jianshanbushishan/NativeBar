//! A reset is one undoable transaction. Runtime-only effects run after commit.
use super::*;
use winrust_common::{autodark, style as st};

fn monitors(p: ConfigPatch) -> ConfigPatch {
    p.user_file("topbar-bar-monitor.txt", None).user_file("topbar-primary-only.txt", None)
}

fn tray_order(p: ConfigPatch) -> ConfigPatch {
    p.reset_tray_rules().user_file("topbar-tray.txt", None).user_file("topbar-overflow-order.txt", None)
}

fn behavior(p: ConfigPatch) -> ConfigPatch {
    preferences::reset(p).user_file("topbar-barmenu.txt", None).user_file("topbar-lock.txt", None)
}

pub(super) fn patch(tab: usize) -> ConfigPatch {
    let p = ConfigPatch::default();
    let (mut patch, options): (_, &[Opt]) = match tab {
        0 => (p.style(st::Style::Win11Dark).colors([u32::MAX; 8]).opacity(88)
            .corners(st::Corners::Style).autodark(autodark::AutoDarkConfig::default()), &[Opt::PreviewGlass, Opt::FlatBar, Opt::DimIdle, Opt::DimStrength, Opt::DimDelay]),
        1 => (monitors(p.reset_side().bar_size(1).icon_size(60)
            .autohide(st::AutoHide::Off).floating(false).alttab_per_monitor(false)), &[
                Opt::HideDelay, Opt::HideSlide, Opt::FitContent, Opt::Spacing, Opt::SideTitles,
                Opt::FloatDock, Opt::DockSpace, Opt::AppIconPx, Opt::OwnMonitor, Opt::AltTabPointer,
                Opt::SecondNoStart, Opt::SecondNoPins, Opt::SecondNoTray,
                Opt::SecondNoClock, Opt::SecondNoWidgets
            ]),
        2 => (p.align_left(!i18n::win11()).start_left(false), &[
                Opt::StartFirst, Opt::StartLogo, Opt::StartGrid, Opt::StartAll, Opt::StartRecent,
                Opt::NoStartPins, Opt::NoStartSearch, Opt::HideStartPower, Opt::NoPowerConfirm,
                Opt::NoTaskView, Opt::RecycleBin, Opt::Keyboard
            ]),
        3 => (p, &[Opt::CpuWidget, Opt::MemWidget, Opt::GpuWidget, Opt::NetWidget, Opt::CompactStats, Opt::PomoPill, Opt::TodoPill]),
        4 => (p.user_file(clock_format::FILE, None), &[Opt::NoClock, Opt::ShowLunar, Opt::CalNoNotifs, Opt::CalJump]),
        5 => (tray_order(p.tray_all(false)), &[Opt::TrayIconPx]),
        6 => (behavior(p), &[
                Opt::NeverCombine, Opt::JoinCopies, Opt::IndicatorStyle, Opt::MidNew, Opt::GroupClick,
                Opt::MenuClick, Opt::PreviewDelay, Opt::WheelWindow, Opt::WheelVolIcon, Opt::WheelBright,
                Opt::DragCancel, Opt::NoKill, Opt::NoVolKeys, Opt::NoWinNum, Opt::ClassicFlyouts,
                Opt::Attention, Opt::BigAltTab, Opt::NoAltHover, Opt::NoToasts, Opt::NoLowBattery,
                Opt::NoMenuHints, Opt::OpenHere, Opt::NoGameSilent, Opt::BatterySaver, Opt::PrivacyMode
            ]),
        7 => return p.reset_shortcuts(),
        _ => {
            let mut all = behavior(tray_order(monitors(p.reset_style().reset_shortcuts())))
                .user_file(clock_format::FILE, None).user_file(r"WinRust\tray-privacy.txt", None);
            for (o, _) in crate::OPTS { all = all.opt(o, 0); }
            return all;
        }
    };
    for &o in options { patch = patch.opt(o, 0); }
    patch
}
