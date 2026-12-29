//! Per-tab (9-tab architecture) and factory reset handlers for WinRust Studio.

use super::*;
use winrust_common::{autodark, profile, shortcuts, style as st};

pub(super) unsafe fn reset_pillar(tab: usize) {
    if bar_settings_locked() && tab != 8 {
        return;
    }
    macro_rules! off {
        ($($o:expr),*) => {{
            $(
                let o = $o;
                if crate::opt(o) != 0 || (matches!(o, Opt::StartGrid) && crate::start_prefs::grid()) {
                    crate::set_opt(o, 0);
                }
            )*
        }};
    }
    match tab {
        0 => {
            let _ = st::try_set_style_quiet(st::Style::Win11Dark);
            st::reset_custom();
            st::set_bar_opacity(88);
            let _ = st::try_set_corners(st::Corners::Style);
            let _ = autodark::save_config_quiet(&autodark::AutoDarkConfig::default());
            off!(Opt::PreviewGlass, Opt::FlatBar, Opt::DimIdle, Opt::DimStrength, Opt::DimDelay);
            st::broadcast();
            repaint_live_bar();
        }
        1 => {
            st::reset_side();
            st::set_bar_size(1);
            st::set_icon_size(60);
            st::set_autohide_mode(st::AutoHide::Off);
            st::set_floating(false);
            st::set_alttab_per_monitor(false);
            crate::barmon::set_chosen("");
            second::set_enabled(true);
            off!(
                Opt::HideDelay, Opt::HideSlide, Opt::FitContent, Opt::Spacing, Opt::SideTitles,
                Opt::FloatDock, Opt::DockSpace, Opt::AppIconPx, Opt::OwnMonitor, Opt::AltTabPointer,
                Opt::SecondNoStart, Opt::SecondNoPins, Opt::SecondNoTray,
                Opt::SecondNoClock, Opt::SecondNoWidgets
            );
            reload_icons_if_needed();
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        2 => {
            st::set_align_left(!i18n::win11());
            st::set_start_left(false);
            off!(
                Opt::StartFirst, Opt::StartLogo, Opt::StartGrid, Opt::StartAll, Opt::StartRecent,
                Opt::NoStartPins, Opt::NoStartSearch, Opt::HideStartPower, Opt::NoPowerConfirm,
                Opt::NoTaskView, Opt::RecycleBin, Opt::Keyboard
            );
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        3 => {
            off!(Opt::CpuWidget, Opt::MemWidget, Opt::GpuWidget, Opt::NetWidget, Opt::CompactStats, Opt::PomoPill, Opt::TodoPill);
            crate::pomodoro::reset();
            crate::widgets::poll();
            second::invalidate();
            relook(true);
        }
        4 => {
            clock_format::reset();
            off!(Opt::NoClock, Opt::ShowLunar, Opt::CalNoNotifs, Opt::CalJump);
            second::invalidate();
            relook(true);
        }
        5 => {
            st::set_tray_all(false);
            let _ = std::fs::remove_file(profile::tray_rules_path());
            profile::reload_tray_rules();
            reset_shown();
            off!(Opt::TrayIconPx);
            fly_refresh();
            second::invalidate();
            relook(true);
        }
        6 => {
            preferences::reset();
            let _ = std::fs::remove_file(crate::barmenu::file());
            crate::reset_locked();
            off!(
                Opt::NeverCombine, Opt::JoinCopies, Opt::IndicatorStyle, Opt::MidNew, Opt::GroupClick,
                Opt::MenuClick, Opt::PreviewDelay, Opt::WheelWindow, Opt::WheelVolIcon, Opt::WheelBright,
                Opt::DragCancel, Opt::NoKill, Opt::NoVolKeys, Opt::NoWinNum, Opt::ClassicFlyouts,
                Opt::Attention, Opt::BigAltTab, Opt::NoAltHover, Opt::NoToasts, Opt::NoLowBattery,
                Opt::NoMenuHints, Opt::OpenHere, Opt::NoGameSilent, Opt::BatterySaver, Opt::PrivacyMode
            );
            refresh_buttons();
            fly_refresh();
            second::invalidate();
            relook(false);
        }
        7 => {
            let _ = shortcuts::reset_all();
        }
        _ => reset_everything(),
    }
}

/// Restores every taskbar, AutoDark, tray rule, shortcut, clock, and accessibility setting to defaults.
pub(super) unsafe fn reset_everything() {
    clock_format::reset();
    preferences::reset();
    st::reset_all_quiet();
    let _ = autodark::save_config_quiet(&autodark::AutoDarkConfig::default());
    let _ = std::fs::remove_file(profile::tray_rules_path());
    profile::reload_tray_rules();
    let _ = std::fs::remove_file(winrust_common::custom_presets::tray_privacy_path());
    profile::reload_tray_privacy();
    let _ = shortcuts::reset_all();
    for &(o, _) in &crate::OPTS {
        if crate::opt(o) != 0 || (matches!(o, Opt::StartGrid) && crate::start_prefs::grid()) {
            crate::set_opt(o, 0);
        }
    }
    crate::barmon::set_chosen("");
    let _ = std::fs::remove_file(crate::barmenu::file());
    crate::reset_locked();
    crate::pomodoro::reset();
    second::set_enabled(true);
    reset_shown();
    st::broadcast();
    reload_icons_if_needed();
    crate::widgets::poll();
    crate::refresh_windows();
    second::invalidate();
    relook(true);
}
