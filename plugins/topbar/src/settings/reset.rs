//! Bar settings: per-section reset logic.

use super::*;

pub(super) unsafe fn reset_section(h: HWND, s: usize) {
    use i18n::style::{self as st, Style};
    if bar_settings_locked() && s != 5 {
        RESET_ARMED.set(false);
        InvalidateRect(h, null(), 0);
        return; // the policy forbids changing bar settings: their reset too, as in `activate`
    }
    macro_rules! off {
        ($($o:expr),*) => {{ $(crate::set_opt($o, 0));* }};
    }
    match s {
        0 => {
            st::Theme { name: String::new(), style: Style::Normal, colors: [u32::MAX; 8], opacity: 100 }.apply();
            off!(Opt::PreviewGlass, Opt::DimIdle, Opt::DimStrength, Opt::DimDelay, Opt::FlatBar);
            relook(false);
            second::invalidate();
        }
        1 => {
            st::save_themes(&[]);
            let _ = st::set_windows_looks(&Default::default());
            relook(true);
        }
        2 => {
            st::reset_side();
            st::set_bar_size(1);
            st::set_icon_size(60);
            st::set_autohide_mode(st::AutoHide::Off);
            st::set_floating(false);
            off!(Opt::HideDelay, Opt::HideSlide, Opt::FitContent, Opt::AppIconPx, Opt::NoIconContrast, Opt::IndicatorStyle, Opt::Attention, Opt::FontPct, Opt::FloatDock, Opt::DockSpace, Opt::Spacing, Opt::TrayIconPx, Opt::SystemIcons, Opt::NoChargeAnim, Opt::SideTitles, Opt::NavigationIconPx, Opt::StartLogo);
            reload_icons();
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        3 => {
            st::set_align_left(!i18n::win11());
            st::set_start_left(false);
            st::set_tray_all(false);
            off!(Opt::StartProgram, Opt::StartFirst, Opt::NeverCombine, Opt::NoSearch, Opt::SearchPill, Opt::NoTaskView, Opt::StartGrid, Opt::StartAll, Opt::Keyboard, Opt::NoLang, Opt::NoNet, Opt::NoSound, Opt::ClassicFlyouts, Opt::NoGear, Opt::NoStartPins, Opt::RecycleBin, Opt::PowerOrder, Opt::NoBarHibernate, Opt::NoPowerConfirm, Opt::CpuWidget, Opt::MemWidget, Opt::GpuWidget, Opt::NetWidget, Opt::CompactStats, Opt::NoStartSearch, Opt::StartRecent, Opt::HideStartPower);
            crate::set_power_shown(true);
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        4 => {
            preferences::reset();
            st::set_alttab_per_monitor(false);
            off!(Opt::OwnMonitor, Opt::MenuClick, Opt::PreviewDelay, Opt::GroupClick, Opt::MidNew, Opt::WheelWindow, Opt::WheelVolIcon, Opt::WheelBright, Opt::NoKill, Opt::BigAltTab, Opt::NoAltHover, Opt::AltTabPointer, Opt::NoToasts, Opt::NoLowBattery, Opt::SecondNoStart, Opt::SecondNoSearch, Opt::SecondNoPins, Opt::SecondNoTray, Opt::SecondNoClock, Opt::SecondNoWidgets, Opt::DragCancel, Opt::NoVolKeys, Opt::NoWinNum, Opt::OpenHere);
            crate::barmon::set_chosen("");
            second::set_enabled(true);
            second::invalidate();
            crate::refresh_windows();
            relook(false);
        }
        5 => {
            // the default is Windows' own display language: the choice file goes away, the reload follows Windows
            let f = std::path::PathBuf::from(winrust_common::launch::program_data_dir()).join("WinRust").join("lang.txt");
            _ = std::fs::remove_file(f);
            i18n::reload_lang();
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        }
        // the Bar menu section: its order, lock and hints, nothing else
        7 => {
            _ = std::fs::remove_file(crate::barmenu::file());
            crate::reset_locked();
            off!(Opt::NoMenuHints);
        }
        8 => {
            clock_format::reset();
            off!(Opt::NoClock, Opt::CalClock, Opt::CalNoNotifs, Opt::CalJump);
            relook(true);
        }
        about::SECTION => {} // no settings there
        // the Reset section: everything at once, the way its own row does
        _ => reset_everything(),
    }
    RESET_ARMED.set(false);
    InvalidateRect(h, null(), 0);
}

/// Every bar setting back to its default: the Reset section's row and its corner button.
pub(super) unsafe fn reset_everything() {
    clock_format::reset();
    preferences::reset();
    i18n::style::reset_all();
    crate::OPTS.iter().for_each(|o| crate::set_opt(o.0, 0));
    crate::barmon::set_chosen("");
    crate::set_power_shown(true);
    _ = std::fs::remove_file(crate::barmenu::file()); // the menu's order and the lock go back to their own defaults too
    crate::reset_locked();
    second::set_enabled(true);
    second::invalidate();
    reset_shown();
    crate::refresh_windows();
    relook(true);
}


