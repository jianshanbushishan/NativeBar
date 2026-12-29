//! Single source of truth for the bar's numeric settings. The enum order indexes
//! topbar's in-memory slots. The variant spelling is the stable WRP2 wire name.
//! StartGrid's file here is the legacy fallback for the typed Start menu file.
macro_rules! options {
    ($($opt:ident => $file:literal,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Opt { $($opt,)+ }

        pub const OPTS: [(Opt, &str); 78] = [ $((Opt::$opt, $file),)+ ];

        pub fn opt_name(o: Opt) -> &'static str {
            match o { $(Opt::$opt => stringify!($opt),)+ }
        }
    };
}

options! {
    NoTaskView => "topbar-no-taskview.txt",
    NoGear => "topbar-no-gear.txt",
    StartFirst => "topbar-start-first.txt",
    Keyboard => "topbar-keyboard.txt",
    BigAltTab => "topbar-big-alttab.txt",
    HideDelay => "topbar-hide-delay.txt",
    FontPct => "topbar-font-percent.txt",
    NoToasts => "topbar-no-toasts.txt",
    CpuWidget => "topbar-widget-cpu.txt",
    MemWidget => "topbar-widget-memory.txt",
    NoAltHover => "topbar-no-alttab-hover.txt",
    MenuClick => "topbar-menu-click.txt",
    OwnMonitor => "topbar-own-monitor.txt",
    NoKill => "topbar-no-kill.txt",
    NeverCombine => "topbar-never-combine.txt",
    PreviewGlass => "topbar-preview-glass.txt",
    AppIconPx => "topbar-app-icon-px.txt",
    NetWidget => "topbar-widget-network.txt",
    FitContent => "topbar-fit-content.txt",
    IndicatorStyle => "topbar-indicator-style.txt",
    StartGrid => "topbar-start-grid.txt",
    StartAll => "topbar-start-all-shortcuts.txt",
    GroupClick => "topbar-group-click.txt",
    TrayIconPx => "topbar-tray-icon-px.txt",
    GpuWidget => "topbar-widget-gpu.txt",
    RecycleBin => "topbar-recycle-bin.txt",
    NoLang => "topbar-no-lang.txt",
    NoStartPins => "topbar-no-start-pins.txt",
    NoIconContrast => "topbar-no-icon-contrast.txt",
    Spacing => "topbar-spacing.txt",
    MidNew => "topbar-mid-click.txt",
    CompactStats => "topbar-compact-stats.txt",
    FloatDock => "topbar-float-dock.txt",
    StartRecent => "topbar-start-recent.txt",
    NoMenuHints => "topbar-no-menu-hints.txt",
    DragCancel => "topbar-drag-cancel.txt",
    NavigationIconPx => "topbar-navigation-icon-px.txt",
    SecondNoStart => "topbar-second-no-start.txt",
    SecondNoPins => "topbar-second-no-pins.txt",
    SecondNoTray => "topbar-second-no-tray.txt",
    SecondNoClock => "topbar-second-no-clock.txt",
    SecondNoWidgets => "topbar-second-no-widgets.txt",
    Attention => "topbar-attention.txt",
    NoStartSearch => "topbar-no-start-search.txt",
    DimIdle => "topbar-dim-idle.txt",
    DimStrength => "topbar-dim-strength.txt",
    DimDelay => "topbar-dim-delay.txt",
    NoNet => "topbar-no-network.txt",
    NoSound => "topbar-no-sound.txt",
    NoClock => "topbar-no-clock.txt",
    WheelWindow => "topbar-wheel-window.txt",
    NoChargeAnim => "topbar-no-charge-animation.txt",
    PreviewDelay => "topbar-preview-delay.txt",
    DockSpace => "topbar-dock-space.txt",
    SideTitles => "topbar-side-titles.txt",
    NoLowBattery => "topbar-no-low-battery.txt",
    AltTabPointer => "topbar-alttab-pointer.txt",
    FlatBar => "topbar-flat.txt",
    SystemIcons => "topbar-system-icons.txt",
    HideStartPower => "topbar-hide-start-power.txt",
    NoVolKeys => "topbar-no-volume-keys.txt",
    WheelVolIcon => "topbar-wheel-volume-icon.txt",
    HideSlide => "topbar-hide-slide.txt",
    NoPowerConfirm => "topbar-no-power-confirm.txt",
    StartLogo => "topbar-start-icon.txt",
    ClassicFlyouts => "topbar-classic-flyouts.txt",
    CalNoNotifs => "topbar-cal-no-notifs.txt",
    OpenHere => "topbar-open-here.txt",
    JoinCopies => "topbar-join-copies.txt",
    NoWinNum => "topbar-no-win-num.txt",
    CalJump => "topbar-cal-jump.txt",
    WheelBright => "topbar-wheel-brightness.txt",
    PomoPill => "topbar-pomo-pill.txt",
    TodoPill => "topbar-todo-pill.txt",
    ShowLunar => "topbar-show-lunar.txt",
    NoGameSilent => "topbar-no-game-silent.txt",
    BatterySaver => "topbar-battery-saver.txt",
    PrivacyMode => "topbar-privacy-mode.txt",
}

/// Union of the options explicitly configured by at least one built-in workspace.
/// Switching between presets resets the others in this set to their defaults.
pub(super) fn preset_owned(o: Opt) -> bool {
    use Opt::*;
    matches!(o, CompactStats | CpuWidget | DimIdle | FitContent | FlatBar | GpuWidget
        | IndicatorStyle | MemWidget | NetWidget | NeverCombine | Spacing)
}

/// Before the coverage marker, captures omitted zeros in this smaller set only.
pub(super) fn legacy_covered(o: Opt) -> bool {
    use Opt::*;
    preset_owned(o) || matches!(o, AppIconPx | BatterySaver | NoGameSilent | PomoPill
        | PrivacyMode | ShowLunar | TodoPill)
}
