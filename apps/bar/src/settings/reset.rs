//! A reset is one undoable transaction. Runtime-only effects run after commit.
use super::*;
use nativebar_common::{autodark, style as st};

fn monitors(p: ConfigPatch) -> ConfigPatch {
    p.user_file("nativebar-bar-monitor.txt", None).user_file("nativebar-primary-only.txt", None)
}

fn tray_order(p: ConfigPatch) -> ConfigPatch {
    p.reset_tray_rules().user_file("nativebar-tray.txt", None).user_file("nativebar-overflow-order.txt", None)
}

fn start_bento_defaults(p: ConfigPatch) -> ConfigPatch {
    p.start_pin_cols(4).start_pin_rows(2)
        .start_weather(true).start_poetry(true).start_pomo(true).start_todo(true)
        .start_media(false)
        .start_weather_city(0)
}

pub(super) fn patch(tab: usize) -> ConfigPatch {
    let p = ConfigPatch::default();
    let (mut patch, options): (_, &[Opt]) = match tab {
        0 => (p.style(st::Style::Win11Dark).colors([u32::MAX; 8]).opacity(88)
            .corners(st::Corners::Style).autodark(autodark::AutoDarkConfig::default()), &[
                Opt::StartOpacity, Opt::CalOpacity, Opt::NotesOpacity, Opt::DesktopNotesOpacity, Opt::IndicatorStyle,
            ]),
        1 => (monitors(p.reset_side().bar_size(1).icon_size(60)
            .autohide(st::AutoHide::Off).floating(false)
            .align_left(!i18n::win11()).start_left(false)), &[
                Opt::FitContent, Opt::Spacing, Opt::SideTitles, Opt::OwnMonitor,
                Opt::SecondNoStart, Opt::SecondNoPins, Opt::SecondNoTray, Opt::SecondNoClock,
            ]),
        2 => (start_bento_defaults(p.user_file(clock_format::FILE, None)), &[
                Opt::StartLogo, Opt::HideStartPower, Opt::NoTaskView,
                Opt::NoClock, Opt::ShowLunar, Opt::CalNoNotifs, Opt::NotesPos, Opt::HideBarPomo,
            ]),
        3 => (tray_order(p.tray_all(false)), &[]),
        4 => return p.reset_shortcuts(),
        5 => (p.user_file("nativebar-lock.txt", None).font(""), &[
                Opt::NeverCombine, Opt::MidNew, Opt::GroupClick, Opt::WheelBright, Opt::FontPct,
            ]),
        _ => {
            let mut all = start_bento_defaults(tray_order(monitors(p.reset_style().reset_shortcuts())))
                .user_file(clock_format::FILE, None)
                .user_file("nativebar-lock.txt", None)
                .font("");
            for (o, _) in crate::OPTS { all = all.opt(o, 0); }
            return all;
        }
    };
    for &o in options { patch = patch.opt(o, 0); }
    patch
}
