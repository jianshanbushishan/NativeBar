//! Single source of truth for the bar's numeric settings. The enum order indexes
//! topbar's in-memory slots. The variant spelling is the stable WRP2 wire name.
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
    NoTaskView => "topbar-no-taskview.txt",
    FontPct => "topbar-font-percent.txt",
    OwnMonitor => "topbar-own-monitor.txt",
    NeverCombine => "topbar-never-combine.txt",
    FitContent => "topbar-fit-content.txt",
    IndicatorStyle => "topbar-indicator-style.txt",
    GroupClick => "topbar-group-click.txt",
    Spacing => "topbar-spacing.txt",
    MidNew => "topbar-mid-click.txt",
    SecondNoStart => "topbar-second-no-start.txt",
    SecondNoPins => "topbar-second-no-pins.txt",
    SecondNoTray => "topbar-second-no-tray.txt",
    SecondNoClock => "topbar-second-no-clock.txt",
    NoClock => "topbar-no-clock.txt",
    SideTitles => "topbar-side-titles.txt",
    HideStartPower => "topbar-hide-start-power.txt",
    StartLogo => "topbar-start-icon.txt",
    CalNoNotifs => "topbar-cal-no-notifs.txt",
    WheelBright => "topbar-wheel-brightness.txt",
    ShowLunar => "topbar-show-lunar.txt",
    StartOpacity => "topbar-start-opacity.txt",
    CalOpacity => "topbar-cal-opacity.txt",
    NotesPos => "topbar-notes-pos.txt",
    HideBarPomo => "topbar-hide-bar-pomo.txt",
    NotesOpacity => "topbar-notes-opacity.txt",
    DesktopNotesOpacity => "topbar-desktop-notes-opacity.txt",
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
