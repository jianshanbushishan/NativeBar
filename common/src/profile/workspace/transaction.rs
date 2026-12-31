//! Sparse settings edits for Studio, profile import and Setup. Build on the UI
//! thread, then commit on a worker. Only the worker reads/merges existing files.
use super::{Area::{self, Shared, User}, Change, KEYS, Setting, SettingsStore, USER_FILES, WorkspacePreset, transact};
use crate::{
    autodark::AutoDarkConfig,
    profile::{self, ProfileSnapshot, SnapshotScope, TrayRule, bar_options::{OPTS, Opt, legacy_covered, opt_name, preset_owned}},
    shortcuts::{self, Action, Shortcut},
    startmenu::{self, StartPrefs},
    style::{self, AutoHide, ColorPreset, Corners, Side, Style},
};
use std::{collections::HashMap, io};

const TRAY: &str = r"WinRust\tray-rules.txt";
const LEGACY_TRAY: &str = "topbar-hide-tray-icons.txt";
const START: &str = r"WinRust\start-menu.txt";
const COLORS: &str = "colors.txt";
const LOOKS: &str = "windows-looks.txt";
const DARK: &str = "autodark.txt";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StartEdit {
    pin_cols: Option<u8>,
    pin_rows: Option<u8>,
    show_weather: Option<bool>,
    show_poetry: Option<bool>,
    show_pomo: Option<bool>,
    show_todo: Option<bool>,
    show_media: Option<bool>,
    weather_city: Option<u8>,
    weather_city_name: Option<String>,
    weather_lat_x100: Option<i32>,
    weather_lon_x100: Option<i32>,
}

impl StartEdit {
    fn is_empty(&self) -> bool { *self == Self::default() }
    fn apply(&self, p: &mut StartPrefs) {
        if let Some(v) = self.pin_cols { p.pin_cols = v.clamp(startmenu::MIN_PIN_COLS, startmenu::MAX_PIN_COLS); }
        if let Some(v) = self.pin_rows { p.pin_rows = v.clamp(startmenu::MIN_PIN_ROWS, startmenu::MAX_PIN_ROWS); }
        if let Some(v) = self.show_weather { p.show_weather = v; }
        if let Some(v) = self.show_poetry { p.show_poetry = v; }
        if let Some(v) = self.show_pomo { p.show_pomo = v; }
        if let Some(v) = self.show_todo { p.show_todo = v; }
        if let Some(v) = self.show_media { p.show_media = v; }
        if let Some(v) = self.weather_city { p.weather_city = v.min(15); }
        if let Some(v) = &self.weather_city_name { p.weather_city_name = startmenu::sanitize_city_name(v); }
        if let Some(v) = self.weather_lat_x100 { p.weather_lat_x100 = v.clamp(-9000, 9000); }
        if let Some(v) = self.weather_lon_x100 { p.weather_lon_x100 = v.clamp(-18000, 18000); }
        if p.weather_city_name.is_empty() {
            p.weather_lat_x100 = 0;
            p.weather_lon_x100 = 0;
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ConfigPatch {
    pub(super) values: Vec<Setting>,
    colors: Vec<(usize, u32)>,
    start: StartEdit,
    keys: Vec<(Action, Shortcut)>,
    tray: Vec<(String, Option<TrayRule>)>,
    invalid: Option<&'static str>,
    // For undo, exact old bytes are preferred. If another writer has since
    // edited a different entry in the same file, merge only the changed keys.
    expected: Vec<Setting>,
}

#[derive(Debug, Default)]
pub struct Applied {
    pub undo: ConfigPatch,
    pub options: Vec<(Opt, u32)>,
    pub shared_files: Vec<&'static str>,
    pub user_files: Vec<&'static str>,
}

impl ConfigPatch {
    pub fn is_empty(&self) -> bool {
        self.values.is_empty() && self.colors.is_empty() && self.start.is_empty()
            && self.keys.is_empty() && self.tray.is_empty() && self.invalid.is_none()
    }

    fn set(mut self, area: Area, name: &'static str, value: Option<Vec<u8>>) -> Self {
        if let Some(v) = self.values.iter_mut().find(|s| s.name == name) {
            v.value = value;
        } else {
            self.values.push(Setting { area, name, value });
        }
        self
    }

    fn text(self, name: &'static str, value: impl ToString) -> Self {
        self.set(Shared, name, Some(value.to_string().into_bytes()))
    }

    pub fn user_file(mut self, name: &'static str, value: Option<Vec<u8>>) -> Self {
        if !USER_FILES.contains(&name) {
            self.invalid = Some(name);
            return self;
        }
        self.set(User, name, value)
    }

    pub fn opt(self, o: Opt, value: u32) -> Self {
        self.set(User, OPTS[o as usize].1, (value != 0).then(|| value.to_string().into_bytes()))
    }

    pub fn color_preset(self, preset: ColorPreset) -> Self {
        self.style(preset.style()).colors(preset.colors())
    }

    pub fn start_pin_cols(mut self, cols: u8) -> Self { self.start.pin_cols = Some(cols); self }
    pub fn start_pin_rows(mut self, rows: u8) -> Self { self.start.pin_rows = Some(rows); self }
    pub fn start_weather(mut self, on: bool) -> Self { self.start.show_weather = Some(on); self }
    pub fn start_poetry(mut self, on: bool) -> Self { self.start.show_poetry = Some(on); self }
    pub fn start_pomo(mut self, on: bool) -> Self { self.start.show_pomo = Some(on); self }
    pub fn start_todo(mut self, on: bool) -> Self { self.start.show_todo = Some(on); self }
    pub fn start_media(mut self, on: bool) -> Self { self.start.show_media = Some(on); self }
    pub fn start_weather_city(mut self, city: u8) -> Self {
        self.start.weather_city = Some(city);
        self.start.weather_city_name = Some(String::new());
        self.start.weather_lat_x100 = Some(0);
        self.start.weather_lon_x100 = Some(0);
        self
    }

    pub fn start_custom_city(mut self, name: impl Into<String>, lat_x100: i32, lon_x100: i32) -> Self {
        self.start.weather_city_name = Some(startmenu::sanitize_city_name(&name.into()));
        self.start.weather_lat_x100 = Some(lat_x100.clamp(-9000, 9000));
        self.start.weather_lon_x100 = Some(lon_x100.clamp(-18000, 18000));
        self
    }

    pub fn style(self, v: Style) -> Self { self.text("style.txt", v.name()).text(LOOKS, "") }
    pub fn opacity(self, v: u8) -> Self { self.text("bar-opacity.txt", v.min(100)).text(LOOKS, "") }
    pub fn corners(self, v: Corners) -> Self { self.text("corners.txt", v.name()) }
    pub fn autodark(self, v: AutoDarkConfig) -> Self { self.text(DARK, v.encode()) }
    pub fn side(self, v: Side) -> Self { self.text("side.txt", v.name()) }
    pub fn reset_side(self) -> Self { self.text("side.txt", "") }
    pub fn autohide(self, v: AutoHide) -> Self { self.text("autohide.txt", v as u8) }
    pub fn floating(self, v: bool) -> Self { self.text("floating.txt", v as u8) }
    pub fn bar_size(self, v: u8) -> Self { self.text("bar-size.txt", v.min(3)) }
    pub fn icon_size(self, v: u8) -> Self { self.text("icon-size.txt", if style::ICON_SIZES.contains(&v) { v } else { 60 }) }
    pub fn align_left(self, v: bool) -> Self { self.text("align-left.txt", v as u8) }
    pub fn start_left(self, v: bool) -> Self { self.text("start-left.txt", v as u8) }
    pub fn tray_all(self, v: bool) -> Self { self.text("tray-all.txt", v as u8) }

    pub fn language(self, v: crate::Lang) -> Self { self.text("lang.txt", v.code()) }

    pub fn font(mut self, face: &str) -> Self {
        if face.contains(['\r', '\n', '\0']) { self.invalid = Some("ui-font.txt"); }
        self.text("ui-font.txt", style::parse_font_substitute(face).unwrap_or_default())
    }

    pub fn reset_style(self) -> Self {
        self.style(Style::Normal).opacity(100).colors([u32::MAX; 8]).corners(Corners::Style)
            .autodark(AutoDarkConfig::default()).reset_side().bar_size(1).icon_size(60)
            .autohide(AutoHide::Off).floating(false).align_left(!crate::win11())
            .start_left(false).set(Shared, "tray-all.txt", None)
    }

    pub fn colors(mut self, values: [u32; 8]) -> Self {
        self.colors.clear();
        self.text(COLORS, style::colors_text(&values, "\n")).text(LOOKS, "")
    }

    /// COLORREF, or u32::MAX to restore this slot's default.
    pub fn color(mut self, index: usize, value: u32) -> Self {
        if index >= style::COLOR_NAMES.len() || (value > 0xFFFFFF && value != u32::MAX) {
            self.invalid = Some(COLORS);
        }
        self.colors.push((index, value));
        self.text(LOOKS, "")
    }

    pub fn shortcut(mut self, action: Action, key: Shortcut) -> Self {
        self.keys.push((action, key));
        self
    }

    pub fn reset_shortcuts(mut self) -> Self {
        self.keys.clear();
        self.set(User, KEYS, None)
    }

    pub fn tray_rule(mut self, key: &str, rule: Option<TrayRule>) -> Self {
        let key = profile::normalize_tray_key(key);
        if key.contains(['=', '\r', '\n']) || key.starts_with('#') {
            self.invalid = Some(TRAY);
        } else if !key.is_empty() {
            self.tray.push((key, rule));
        }
        self
    }

    pub fn reset_tray_rules(mut self) -> Self {
        self.tray.clear();
        // Empty explicitly suppresses fallback to the legacy hidden-icons list.
        self.set(User, TRAY, Some(Vec::new()))
    }

    pub(in crate::profile) fn shared(s: &ProfileSnapshot, curated: bool) -> Self {
        let mut p = Self::default().bar_size(s.bar_size).icon_size(s.icon_size).side(s.side).autohide(s.autohide);
        if s.scope == SnapshotScope::Wr1 {
            return p.text("bar-opacity.txt", s.opacity);
        }
        p = p.style(s.style).opacity(s.opacity).floating(s.floating).align_left(s.align_left)
            .start_left(s.start_left).tray_all(s.tray_all).autodark(s.autodark.clone());
        if curated { return p; }
        if let Some(c) = s.colors { p = p.colors(c); }
        if let Some(c) = s.corners { p = p.corners(c); }
        if s.scope == SnapshotScope::Full { p = p.reset_shortcuts().reset_tray_rules(); }
        for (id, binding) in &s.shortcuts {
            let Some(action) = shortcuts::ALL.into_iter().find(|a| a.id() == id) else { continue };
            if let Some(key) = Shortcut::parse(binding, action.global()) {
                p = p.shortcut(action, key);
            } else {
                p.invalid = Some(KEYS);
            }
        }
        for (k, r) in &s.tray_rules { p = p.tray_rule(k, Some(*r)); }
        p
    }

    fn snapshot(s: &ProfileSnapshot, curated: bool) -> Self {
        let mut p = Self::shared(s, curated);
        if s.scope == SnapshotScope::Wr1 { return p; }
        for (o, _) in OPTS {
            if curated && !preset_owned(o) { continue; }
            let value = s.bar_opts.iter().rev().find(|(key, _)| key == opt_name(o));
            if s.scope == SnapshotScope::LegacyWrp2 && !legacy_covered(o) && value.is_none() { continue; }
            p = p.opt(o, value.map_or(0, |(_, n)| *n));
        }
        p
    }

    pub fn profile(s: &ProfileSnapshot) -> Self { Self::snapshot(s, false) }

    pub fn preset(preset: WorkspacePreset) -> Self {
        Self::snapshot(&ProfileSnapshot::for_preset(preset), true)
    }

    /// Resolve every read and every read-modify-write before the first mutation.
    pub(super) fn plan(&self, store: &SettingsStore) -> io::Result<Vec<Change>> {
        if let Some(name) = self.invalid {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, name));
        }
        let mut changes = Vec::new();
        for value in &self.values {
            let before = store.get(value.area, value.name)?;
            let mut after = value.clone();
            if let Some(expected) = self.expected.iter().find(|s| s.name == value.name)
                && expected.value != before.value {
                merge_undo(store, &before, expected, &mut after)?;
            }
            changes.push(Change { before, after });
        }
        let mut edit = |area, name, f: &dyn Fn(&Setting) -> io::Result<Option<Vec<u8>>>| -> io::Result<()> {
            let change = if let Some(c) = changes.iter_mut().find(|c| c.after.name == name) { c } else {
                let before = store.get(area, name)?;
                changes.push(Change { after: before.clone(), before });
                changes.last_mut().unwrap()
            };
            change.after.value = f(&change.after)?;
            Ok(())
        };
        if !self.start.is_empty() {
            edit(User, START, &|s| {
                let mut prefs = startmenu::parse(s.text()?);
                self.start.apply(&mut prefs);
                Ok(Some(startmenu::encode(&prefs).into_bytes()))
            })?;
        }
        if !self.colors.is_empty() {
            edit(Shared, COLORS, &|s| {
                let mut colors = style::parse_colors(s.text()?);
                for &(i, v) in &self.colors { colors[i] = v; }
                Ok(Some(style::colors_text(&colors, "\n").into_bytes()))
            })?;
        }
        if !self.tray.is_empty() {
            edit(User, TRAY, &|s| {
                let mut rules = s.tray_rules(store)?;
                profile::apply_tray_rules_batch(&mut rules, self.tray.iter().map(|(k, v)| (k.as_str(), *v)));
                Ok(Some(profile::format_tray_rules(&rules).into_bytes()))
            })?;
        }
        if !self.keys.is_empty() {
            edit(User, KEYS, &|s| {
                let mut table = shortcuts::parse_table(s.text()?);
                for &(a, v) in &self.keys { table[a as usize] = v; }
                Ok(key_bytes(&table))
            })?;
        }
        changes.retain(|c| {
            // No need to create a missing file just to clear a legacy look.
            !(c.before.value == c.after.value || (c.before.value.is_none() && c.after.area == Shared
                && c.after.value.as_ref().is_some_and(Vec::is_empty)))
        });
        Ok(changes)
    }

    /// Serializes through the same named mutex as standalone shortcut editors.
    /// No cache stores or broadcasts are made before the entire batch succeeds.
    pub fn commit(&self) -> io::Result<Applied> {
        self.commit_with(publish)
    }

    /// Legacy standalone tray edits update local state without waking windows.
    pub(in crate::profile) fn commit_tray(&self) -> io::Result<()> {
        self.commit_with(|_| profile::reload_tray_rules()).map(|_| ())
    }

    fn commit_with(&self, notify: impl FnOnce(&[Change])) -> io::Result<Applied> {
        if self.is_empty() { return Ok(Applied::default()); }
        let _guard = shortcuts::lock_save().map_err(io::Error::other)?;
        let store = SettingsStore::current()?;
        self.commit_in(&store, |s| store.put(s), notify)
    }

    fn commit_in(&self, store: &SettingsStore, put: impl FnMut(&Setting) -> io::Result<()>, notify: impl FnOnce(&[Change])) -> io::Result<Applied> {
        let changes = self.plan(store)?;
        let mut applied = Applied::default();
        for c in &changes {
            applied.undo.values.push(c.before.clone());
            let v = &c.after;
            applied.undo.expected.push(v.clone());
            if v.area == Shared {
                applied.shared_files.push(v.name);
                continue;
            }
            if let Some((o, _)) = OPTS.iter().find(|(_, name)| *name == v.name) {
                applied.options.push((*o, v.text().ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)));
            }
            if USER_FILES.contains(&v.name) { applied.user_files.push(v.name); }
        }
        transact(&changes, put, || Ok(())).map_err(io::Error::other)?;
        if !changes.is_empty() { notify(&changes); }
        Ok(applied)
    }
}

fn key_bytes(table: &shortcuts::Table) -> Option<Vec<u8>> {
    let text = shortcuts::format_table(table);
    (!text.is_empty()).then(|| text.into_bytes())
}

impl Setting {
    fn text(&self) -> io::Result<&str> {
        std::str::from_utf8(self.value.as_deref().unwrap_or_default())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, self.name))
    }

    fn tray_rules(&self, store: &SettingsStore) -> io::Result<HashMap<String, TrayRule>> {
        if self.value.is_some() { return Ok(profile::parse_tray_rules(self.text()?)); }
        Ok(profile::legacy_tray_rules(store.get(User, LEGACY_TRAY)?.text()?))
    }
}

fn conflict(name: &str) -> io::Error {
    io::Error::other(crate::tf!("Параметр уже изменён: {name}", "Setting changed since this edit: {name}", zh: "设置已被再次修改，无法撤销：{name}"))
}

fn restore_slot<T: Copy + Eq>(name: &str, current: &mut T, saved: T, expected: T) -> io::Result<()> {
    if saved != expected {
        if *current != expected && *current != saved { return Err(conflict(name)); }
        *current = saved;
    }
    Ok(())
}

fn restore_eq<T: Clone + Eq>(name: &str, current: &mut T, saved: &T, expected: &T) -> io::Result<()> {
    if saved != expected {
        if current != expected && current != saved { return Err(conflict(name)); }
        *current = saved.clone();
    }
    Ok(())
}

fn revert_map<V: Copy + Eq>(name: &str,
    mut current: HashMap<String, V>, old: HashMap<String, V>, expected: HashMap<String, V>,
) -> io::Result<HashMap<String, V>> {
    for k in old.keys().chain(expected.keys()) {
        if old.get(k) == expected.get(k) { continue; }
        if current.get(k) != expected.get(k) && current.get(k) != old.get(k) { return Err(conflict(name)); }
        if let Some(v) = old.get(k) {
            current.insert(k.clone(), *v);
        } else {
            current.remove(k);
        }
    }
    Ok(current)
}

fn merge_undo(store: &SettingsStore, current: &Setting, expected: &Setting, old: &mut Setting) -> io::Result<()> {
    if current.value == old.value { return Ok(()); }
    old.value = match old.name {
        COLORS => {
            let mut colors = style::parse_colors(current.text()?);
            let saved = style::parse_colors(old.text()?);
            let applied = style::parse_colors(expected.text()?);
            for i in 0..colors.len() {
                restore_slot(old.name, &mut colors[i], saved[i], applied[i])?;
            }
            Some(style::colors_text(&colors, "\n").into_bytes())
        }
        KEYS => {
            let mut table = shortcuts::parse_table(current.text()?);
            let saved = shortcuts::parse_table(old.text()?);
            let applied = shortcuts::parse_table(expected.text()?);
            for i in 0..table.len() {
                restore_slot(old.name, &mut table[i], saved[i], applied[i])?;
            }
            key_bytes(&table)
        }
        TRAY => {
            let map = revert_map(TRAY, current.tray_rules(store)?, old.tray_rules(store)?, expected.tray_rules(store)?)?;
            Some(profile::format_tray_rules(&map).into_bytes())
        }
        START => {
            let mut cur = startmenu::parse(current.text()?);
            let saved = if old.value.is_some() { startmenu::parse(old.text()?) } else { StartPrefs::default() };
            let applied = startmenu::parse(expected.text()?);
            restore_slot(START, &mut cur.layout, saved.layout, applied.layout)?;
            restore_slot(START, &mut cur.group_by_initial, saved.group_by_initial, applied.group_by_initial)?;
            restore_slot(START, &mut cur.pin_cols, saved.pin_cols, applied.pin_cols)?;
            restore_slot(START, &mut cur.pin_rows, saved.pin_rows, applied.pin_rows)?;
            restore_slot(START, &mut cur.show_weather, saved.show_weather, applied.show_weather)?;
            restore_slot(START, &mut cur.show_poetry, saved.show_poetry, applied.show_poetry)?;
            restore_slot(START, &mut cur.show_pomo, saved.show_pomo, applied.show_pomo)?;
            restore_slot(START, &mut cur.show_todo, saved.show_todo, applied.show_todo)?;
            restore_slot(START, &mut cur.show_media, saved.show_media, applied.show_media)?;
            restore_slot(START, &mut cur.weather_city, saved.weather_city, applied.weather_city)?;
            restore_eq(START, &mut cur.weather_city_name, &saved.weather_city_name, &applied.weather_city_name)?;
            restore_slot(START, &mut cur.weather_lat_x100, saved.weather_lat_x100, applied.weather_lat_x100)?;
            restore_slot(START, &mut cur.weather_lon_x100, saved.weather_lon_x100, applied.weather_lon_x100)?;
            Some(startmenu::encode(&cur).into_bytes())
        }
        _ => return Err(conflict(old.name)),
    };
    Ok(())
}

fn publish(changes: &[Change]) {
    let has = |name| changes.iter().any(|c| c.after.name == name);
    let style_changed = changes.iter().any(|c| c.after.area == Shared);
    if let [c] = changes && c.after.name == COLORS {
        style::publish_colors(c.after.text().unwrap_or_default());
    } else if style_changed {
        style::reload();
    } else if has(TRAY) || has(LEGACY_TRAY) {
        profile::reload_tray_rules();
    }
    if let Some(keys) = changes.iter().find(|c| c.after.name == KEYS) {
        shortcuts::publish(&shortcuts::parse_table(keys.after.text().unwrap_or_default()));
    }
    if has(START) { startmenu::broadcast(); }
    if style_changed || has(TRAY) { style::broadcast_committed(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, fs};

    struct Fixture(SettingsStore);

    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("wr-patch-{}-{:?}", std::process::id(), std::thread::current().id()));
            Self(SettingsStore { shared: dir.join("shared"), user: dir.join("user"), impersonate: false, keys: None })
        }
        fn commit(&self, patch: &ConfigPatch) -> Applied {
            patch.commit_in(&self.0, |s| self.0.put(s), |_| {}).unwrap()
        }
        fn bytes(&self, name: &'static str) -> Option<Vec<u8>> {
            let area = if style::SHARED_FILES.contains(&name) { Shared } else { User };
            self.0.get(area, name).unwrap().value
        }
        fn text(&self, name: &'static str) -> String {
            String::from_utf8(self.bytes(name).unwrap_or_default()).unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let root = self.0.shared.parent().unwrap();
            if root.exists() { fs::remove_dir_all(root).unwrap(); }
        }
    }

    #[test]
    fn notes_opacities_round_trip_and_undo_independently() {
        let f = Fixture::new();
        let panel = Opt::NotesOpacity;
        let desktop = Opt::DesktopNotesOpacity;
        let mut snapshot = ProfileSnapshot::default();
        snapshot.bar_opts.extend([(opt_name(panel).into(), 65), (opt_name(desktop).into(), 90)]);
        let imported = ProfileSnapshot::from_share_code(&snapshot.to_share_code()).unwrap();
        f.commit(&ConfigPatch::profile(&imported));
        let read = |o: Opt| f.text(OPTS[o as usize].1);
        assert_eq!(read(panel), "65");
        assert_eq!(read(desktop), "90");
        let changed = f.commit(&ConfigPatch::default().opt(desktop, 55));
        assert_eq!(changed.options, [(desktop, 55)]);
        assert_eq!(read(panel), "65");
        let reset = f.commit(&ConfigPatch::default().opt(panel, 0));
        assert!(f.bytes(OPTS[panel as usize].1).is_none());
        assert_eq!(read(desktop), "55");
        f.commit(&changed.undo);
        f.commit(&reset.undo);
        assert_eq!(read(panel), "65");
        assert_eq!(read(desktop), "90");
    }

    #[test]
    fn hide_pomodoro_publishes_only_on_success_and_undo_restores_visibility() {
        let f = Fixture::new();
        let opt = Opt::HideBarPomo;
        let file = OPTS[opt as usize].1;
        let hide = ConfigPatch::default().opt(opt, 1);
        let failed = hide.commit_in(&f.0, |s| {
            if s.value.is_some() { return Err(io::Error::other("write failed")); }
            f.0.put(s)
        }, |_| panic!("published failed edit"));
        assert!(failed.is_err());
        assert!(f.bytes(file).is_none());
        let applied = f.commit(&hide);
        assert_eq!(applied.options, [(opt, 1)]);
        assert_eq!(f.text(file), "1");
        assert_eq!(f.commit(&applied.undo).options, [(opt, 0)]);
        assert!(f.bytes(file).is_none());
    }

    #[test]
    fn undo_conflicts_are_detected_before_any_writes() {
        let f = Fixture::new();
        let first = f.commit(&ConfigPatch::default().opacity(60).color(1, 2).tray_rule("a.exe", Some(TrayRule::Bar)));
        let conflict = |other| {
            let later = f.commit(&other);
            assert!(first.undo.commit_in(&f.0, |_| panic!("premature write"), |_| panic!()).is_err());
            f.commit(&later.undo);
        };
        conflict(ConfigPatch::default().color(1, 3));
        conflict(ConfigPatch::default().opacity(40));
        conflict(ConfigPatch::default().tray_rule("a.exe", Some(TrayRule::Hidden)));
        f.commit(&first.undo);
        assert!(f.bytes(COLORS).is_none());
    }

    #[test]
    fn failure_at_each_write_rolls_back_in_reverse_including_a_truncated_target() {
        let f = Fixture::new();
        let store = &f.0;
        let patch = ConfigPatch::default().style(Style::Dock).opt(Opt::NoClock, 1)
            .autodark(AutoDarkConfig::default()).tray_rule("Chat.exe", Some(TrayRule::Hidden))
            .shortcut(Action::BarHdr, shortcuts::NONE).color(3, 0x123456)
            .user_file("bar-clock.txt", Some(vec![1, 12, 1, 7]));
        super::super::write(&store.shared.join("style.txt"), Some(b"")).unwrap();
        super::super::write(&store.user.join("bar-clock.txt"), Some(&[0xff, 0x00])).unwrap();
        let plan = patch.plan(store).unwrap();
        assert!(plan.len() >= 6);
        for fail_at in 0..plan.len() {
            let mut attempts = Vec::new();
            let error = patch.commit_in(store, |s| {
                attempts.push(s.name);
                store.put(s)?;
                if attempts.len() == fail_at + 1 { return Err(io::Error::other("injected")); }
                Ok(())
            }, |_| panic!("published a failure")).unwrap_err();
            assert!(error.to_string().contains(plan[fail_at].after.name));
            assert!(attempts[..=fail_at].iter().eq(attempts[fail_at + 1..].iter().rev()));
            for c in &plan { assert_eq!(f.bytes(c.before.name), c.before.value); }
        }
        let published = Cell::new(0);
        let applied = patch.commit_in(store, |s| store.put(s), |committed| {
            for c in committed { assert_eq!(f.bytes(c.after.name), c.after.value); }
            published.set(published.get() + 1);
        }).unwrap();
        assert_eq!(published.get(), 1);
        assert!(f.commit(&patch).undo.is_empty());
        f.commit(&applied.undo);
        for c in &plan { assert_eq!(f.bytes(c.before.name), c.before.value); }
    }

    #[test]
    fn read_failure_aborts_before_writes_and_rollback_reports_every_error() {
        let f = Fixture::new();
        let p = ConfigPatch::default().side(Side::Left).opt(Opt::NoClock, 1);
        let path = f.0.user.join(OPTS[Opt::NoClock as usize].1);
        fs::create_dir_all(&path).unwrap();
        assert!(p.commit_in(&f.0, |_| panic!("premature write"), |_| panic!()).is_err());
        fs::remove_dir(path).unwrap();
        let mut i = 0;
        let error = p.commit_in(&f.0, |_| {
            i += 1;
            if i == 1 { Ok(()) } else { Err(io::Error::other(format!("write {i}"))) }
        }, |_| panic!()).unwrap_err().to_string();
        for n in [2, 3, 4] { assert!(error.contains(&format!("write {n}"))); }
        assert!(ConfigPatch::default().user_file("..\\unknown.txt", None).plan(&f.0).is_err());
        assert!(ConfigPatch::default().color(8, 0).plan(&f.0).is_err());
    }

    #[test]
    fn undo_merges_changed_slots_after_independent_edits_and_shortcut_swap() {
        let f = Fixture::new();
        let [a, b, c] = [shortcuts::ALL[0], shortcuts::ALL[1], shortcuts::ALL[2]];
        let first = f.commit(&ConfigPatch::default().shortcut(a, b.default()).shortcut(b, a.default())
            .color(0, 0x112233).tray_rule("a.exe", Some(TrayRule::Bar)));
        let swapped = shortcuts::parse_table(&f.text(KEYS));
        assert_eq!((swapped[a as usize], swapped[b as usize]), (b.default(), a.default()));
        f.commit(&ConfigPatch::default().shortcut(c, shortcuts::NONE)
            .color(3, 0x445566).tray_rule("b.exe", Some(TrayRule::Hidden)));
        f.commit(&first.undo);
        let keys = shortcuts::parse_table(&f.text(KEYS));
        assert_eq!((keys[a as usize], keys[b as usize], keys[c as usize]), (a.default(), b.default(), shortcuts::NONE));
        let colors = style::parse_colors(&f.text(COLORS));
        assert_eq!((colors[0], colors[3]), (u32::MAX, 0x445566));
        assert_eq!(f.text(TRAY), "b.exe=hidden\n");
    }

    #[test]
    fn preset_ownership_matches_curated_options_and_preserves_personal_data() {
        let f = Fixture::new();
        let personal = ConfigPatch::default().opt(Opt::StartOpacity, 75).opt(Opt::CalOpacity, 80)
            .opt(Opt::NotesOpacity, 65).opt(Opt::DesktopNotesOpacity, 90)
            .opt(Opt::ShowLunar, 1).color(2, 0x234567).corners(Corners::Square)
            .shortcut(Action::BarHdr, shortcuts::NONE).tray_rule("a.exe", Some(TrayRule::Hidden));
        f.commit(&personal);
        let mut names = std::collections::HashSet::new();
        let mut paths = std::collections::HashSet::new();
        for (i, (o, file)) in OPTS.into_iter().enumerate() {
            assert_eq!(i, o as usize);
            assert!(names.insert(opt_name(o)) && paths.insert(file));
            let used = profile::PRESETS.iter().any(|p| {
                ProfileSnapshot::for_preset(*p).bar_opts.iter().any(|(k, _)| k == opt_name(o))
            });
            assert_eq!(used, preset_owned(o));
        }
        f.commit(&ConfigPatch::preset(WorkspacePreset::DevTopbar));
        assert_eq!(f.text(OPTS[Opt::IndicatorStyle as usize].1), "2");
        f.commit(&ConfigPatch::preset(WorkspacePreset::Win11Pro));
        assert!(f.bytes(OPTS[Opt::IndicatorStyle as usize].1).is_none());
        assert!(f.commit(&personal).undo.is_empty());
    }

    #[test]
    fn new_snapshot_clears_empty_sections_legacy_formats_do_not_expand_their_coverage() {
        let f = Fixture::new();
        let original = ConfigPatch::default().opt(Opt::NoClock, 1).corners(Corners::Square)
            .color(2, 0xabcdef).tray_rule("app", Some(TrayRule::Hidden)).shortcut(Action::BarHdr, shortcuts::NONE);
        f.commit(&original);
        let header = "WR1 0 80 70 1 1";
        let wr1 = ProfileSnapshot::decode(&format!("{header}\n{}\n", crate::install::sha256_hex(header.as_bytes()))).unwrap();
        assert_eq!(ConfigPatch::profile(&wr1).values.len(), 5);
        f.commit(&ConfigPatch::profile(&wr1));
        let body = "WRP2\nstyle=normal\nopt.IndicatorStyle=2\n";
        let old = ProfileSnapshot::decode(&format!("{body}sha256={}\n", crate::install::sha256_hex(body.as_bytes()))).unwrap();
        f.commit(&ConfigPatch::profile(&old));
        assert!(f.commit(&original).undo.is_empty());
        assert_eq!(f.text(OPTS[Opt::IndicatorStyle as usize].1), "2");
        let new = ProfileSnapshot::from_share_code(&ProfileSnapshot::default().to_share_code()).unwrap();
        f.commit(&ConfigPatch::profile(&new));
        for name in [KEYS, OPTS[Opt::NoClock as usize].1, OPTS[Opt::IndicatorStyle as usize].1] {
            assert!(f.bytes(name).is_none());
        }
        for name in [TRAY, COLORS, "corners.txt"] { assert_eq!(f.bytes(name), Some(vec![])); }
    }

    #[test]
    fn start_bento_edits_merge_and_undo_cleanly() {
        let f = Fixture::new();
        let grid_edit = f.commit(&ConfigPatch::default().start_pin_cols(5).start_pin_rows(3).start_media(true));
        let prefs2 = startmenu::parse(&f.text(START));
        assert_eq!((prefs2.pin_cols, prefs2.pin_rows, prefs2.show_media, prefs2.show_weather), (5, 3, true, true));
        f.commit(&ConfigPatch::default().start_weather(false));
        f.commit(&grid_edit.undo);
        let prefs3 = startmenu::parse(&f.text(START));
        assert_eq!((prefs3.pin_cols, prefs3.pin_rows, prefs3.show_media, prefs3.show_weather), (4, 2, false, false));
    }

    #[test]
    fn start_custom_city_edits_merge_and_undo_cleanly() {
        let f = Fixture::new();
        let custom_edit = f.commit(&ConfigPatch::default().start_custom_city("苏州", 3130, 12059));
        let p1 = startmenu::parse(&f.text(START));
        assert_eq!((p1.weather_city_name.as_str(), p1.weather_lat_x100, p1.weather_lon_x100), ("苏州", 3130, 12059));

        f.commit(&ConfigPatch::default().start_poetry(false));
        let preset_edit = f.commit(&ConfigPatch::default().start_weather_city(2));
        let p2 = startmenu::parse(&f.text(START));
        assert_eq!((p2.weather_city, p2.weather_city_name.as_str(), p2.weather_lat_x100, p2.weather_lon_x100), (2, "", 0, 0));

        f.commit(&preset_edit.undo);
        let p3 = startmenu::parse(&f.text(START));
        assert_eq!((p3.weather_city, p3.weather_city_name.as_str(), p3.weather_lat_x100, p3.show_poetry), (0, "苏州", 3130, false));

        f.commit(&custom_edit.undo);
        let p4 = startmenu::parse(&f.text(START));
        assert_eq!((p4.weather_city_name.as_str(), p4.weather_lat_x100, p4.weather_lon_x100, p4.show_poetry), ("", 0, 0, false));
    }

    #[test]
    fn language_and_font_apply_and_undo_without_touching_live_caches() {
        let f = Fixture::new();
        let applied = f.commit(&ConfigPatch::default().language(crate::Lang::Zh).font("  Noto Serif,0"));
        assert_eq!(applied.shared_files, ["lang.txt", "ui-font.txt"]);
        assert_eq!(f.text("lang.txt"), "zh");
        assert_eq!(f.text("ui-font.txt"), "Noto Serif");
        f.commit(&applied.undo);
        assert!(f.bytes("lang.txt").is_none());
        assert!(f.bytes("ui-font.txt").is_none());
        assert!(ConfigPatch::default().font("bad\nface").plan(&f.0).is_err());
    }
}
