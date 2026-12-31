//! Single source of truth for the bar's numeric settings. The enum order indexes
//! topbar's in-memory slots. The variant spelling is the stable NBP2 wire name.
macro_rules! options {
    ($($opt:ident => $file:literal,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Opt { $($opt,)+ }

        pub const OPTS: [(Opt, &str); 26] = [ $((Opt::$opt, $file),)+ ];

        pub fn opt_name(o: Opt) -> &'static str {
            match o { $(Opt::$opt => stringify!($opt),)+ }
        }
    };
}

options! {
    NoTaskView => "nativebar-no-taskview.txt",
    FontPct => "nativebar-font-percent.txt",
    OwnMonitor => "nativebar-own-monitor.txt",
    NeverCombine => "nativebar-never-combine.txt",
    FitContent => "nativebar-fit-content.txt",
    IndicatorStyle => "nativebar-indicator-style.txt",
    GroupClick => "nativebar-group-click.txt",
    Spacing => "nativebar-spacing.txt",
    MidNew => "nativebar-mid-click.txt",
    SecondNoStart => "nativebar-second-no-start.txt",
    SecondNoPins => "nativebar-second-no-pins.txt",
    SecondNoTray => "nativebar-second-no-tray.txt",
    SecondNoClock => "nativebar-second-no-clock.txt",
    NoClock => "nativebar-no-clock.txt",
    SideTitles => "nativebar-side-titles.txt",
    HideStartPower => "nativebar-hide-start-power.txt",
    StartLogo => "nativebar-start-icon.txt",
    CalNoNotifs => "nativebar-cal-no-notifs.txt",
    WheelBright => "nativebar-wheel-brightness.txt",
    ShowLunar => "nativebar-show-lunar.txt",
    StartOpacity => "nativebar-start-opacity.txt",
    CalOpacity => "nativebar-cal-opacity.txt",
    NotesPos => "nativebar-notes-pos.txt",
    HideBarPomo => "nativebar-hide-bar-pomo.txt",
    NotesOpacity => "nativebar-notes-opacity.txt",
    DesktopNotesOpacity => "nativebar-desktop-notes-opacity.txt",
}

/// Union of the options explicitly configured by at least one built-in workspace.
/// Switching between presets resets the others in this set to their defaults.
pub(super) fn preset_owned(o: Opt) -> bool {
    use Opt::*;
    matches!(o, FitContent | IndicatorStyle | NeverCombine | Spacing)
}

/// Before the coverage marker, captures omitted zeros in this smaller set only.
pub(super) fn legacy_covered(o: Opt) -> bool {
    use Opt::*;
    preset_owned(o) || matches!(o, ShowLunar | StartOpacity | CalOpacity)
}
