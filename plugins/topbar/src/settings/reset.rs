//! Per-pillar and factory reset handlers for WinRust Studio.

use super::*;
use winrust_common::{autodark, profile, shortcuts, style as st};

pub(super) unsafe fn reset_pillar(pillar: usize) {
    if bar_settings_locked() && pillar != 4 {
        return;
    }
    macro_rules! off {
        ($($o:expr),*) => {{ $(crate::set_opt($o, 0));* }};
    }
    match pillar {
        0 => {
            let _ = st::try_set_style(st::Style::Win11Dark);
            st::reset_custom();
            st::set_bar_opacity(88);
            let _ = st::try_set_corners(st::Corners::Style);
            let _ = autodark::save_config(&autodark::AutoDarkConfig::default());
            off!(Opt::PreviewGlass, Opt::FlatBar, Opt::DimIdle, Opt::DimStrength, Opt::DimDelay);
            relook(false);
            second::invalidate();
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
                Opt::FloatDock, Opt::DockSpace, Opt::OwnMonitor, Opt::AltTabPointer,
                Opt::SecondNoStart, Opt::SecondNoSearch, Opt::SecondNoPins, Opt::SecondNoTray,
                Opt::SecondNoClock, Opt::SecondNoWidgets
            );
            reload_icons();
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        2 => {
            st::set_align_left(!i18n::win11());
            st::set_start_left(false);
            st::set_tray_all(false);
            clock_format::reset();
            let _ = std::fs::remove_file(profile::tray_rules_path());
            profile::reload_tray_rules();
            reset_shown();
            off!(
                Opt::StartFirst, Opt::StartLogo, Opt::StartGrid, Opt::StartAll, Opt::StartRecent,
                Opt::NoStartPins, Opt::NoStartSearch, Opt::HideStartPower, Opt::NoPowerConfirm,
                Opt::NoSearch, Opt::SearchPill, Opt::NoTaskView, Opt::RecycleBin, Opt::Keyboard,
                Opt::CpuWidget, Opt::MemWidget, Opt::GpuWidget, Opt::NetWidget, Opt::CompactStats,
                Opt::NoClock, Opt::CalClock, Opt::CalNoNotifs, Opt::CalJump, Opt::TrayIconPx
            );
            crate::widgets::poll();
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        3 => {
            preferences::reset();
            let _ = shortcuts::reset_all();
            let _ = std::fs::remove_file(crate::barmenu::file());
            crate::reset_locked();
            off!(
                Opt::NeverCombine, Opt::JoinCopies, Opt::IndicatorStyle, Opt::MidNew, Opt::GroupClick,
                Opt::MenuClick, Opt::PreviewDelay, Opt::WheelWindow, Opt::WheelVolIcon, Opt::WheelBright,
                Opt::DragCancel, Opt::NoKill, Opt::NoVolKeys, Opt::NoWinNum, Opt::ClassicFlyouts,
                Opt::Attention, Opt::BigAltTab, Opt::NoAltHover, Opt::NoToasts, Opt::NoLowBattery,
                Opt::NoMenuHints, Opt::OpenHere
            );
            refresh_buttons();
            second::invalidate();
            relook(false);
        }
        _ => reset_everything(),
    }
}

/// Restores every taskbar, AutoDark, tray rule, shortcut, clock, and accessibility setting to defaults.
pub(super) unsafe fn reset_everything() {
    clock_format::reset();
    preferences::reset();
    st::reset_all();
    let _ = autodark::save_config(&autodark::AutoDarkConfig::default());
    let _ = std::fs::remove_file(profile::tray_rules_path());
    profile::reload_tray_rules();
    let _ = shortcuts::reset_all();
    crate::OPTS.iter().for_each(|o| crate::set_opt(o.0, 0));
    crate::barmon::set_chosen("");
    let _ = std::fs::remove_file(crate::barmenu::file());
    crate::reset_locked();
    second::set_enabled(true);
    second::invalidate();
    reset_shown();
    crate::widgets::poll();
    crate::refresh_windows();
    relook(true);
}
