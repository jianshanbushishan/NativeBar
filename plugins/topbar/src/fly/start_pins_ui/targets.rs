//! A row id is valid only in the frame that displayed it. The catalog is immutable
//! for that frame, including while a background scan publishes a new ordering.
use super::*;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct LayoutVersion {
    catalog: u64,
    query: u64,
    composing: bool,
    pins: u64,
    hide_pins: bool,
    folder: u64,
    prefs: u64,
    history: u64,
    usage: u64,
    recent: crate::StartRecentLayout,
    width: i32,
    height: i32,
    top: i32,
    scale: u32,
    language: winrust_common::Lang,
}

impl LayoutVersion {
    pub(super) fn new(width: i32, catalog: u64) -> Self {
        Self {
            catalog, query: QUERY_GEN.get(), composing: ime::composing(),
            pins: PINNED_GEN.get(), hide_pins: opt(Opt::NoStartPins) != 0,
            folder: OPEN_GROUP_GEN.get(), prefs: crate::start_prefs::generation(),
            history: history_gen(), usage: crate::RECENT_GEN.load(Relaxed), recent: crate::start_recent_layout(),
            width, height: start_h(), top: list_y(), scale: SCALE.get().to_bits(),
            language: TARGETS.with_borrow_mut(|s| *s.language.get_or_insert_with(|| lang!())),
        }
    }
}

impl StartLayout {
    pub(in crate::fly) fn app(&self, row: usize) -> Option<&AppEntry> {
        self.apps.get(*self.filtered.get(row)?)
    }

    /// Rows are in vertical order. Keep the absolute node id used for letter header actions.
    pub(in crate::fly) fn visible_nodes(&self, scroll: i32) -> impl Iterator<Item = (usize, &StartNode)> {
        let end = scroll + layout::start_vp_h();
        let first = self.nodes.partition_point(|n| n.bounds().1 <= scroll);
        self.nodes[first..].iter().take_while(move |n| n.bounds().0 < end)
            .enumerate().map(move |(i, n)| (first + i, n))
    }

    pub(in crate::fly) fn rail_rect(&self, item: &StartRailItem) -> RECT {
        let offset = rail_scroll().clamp(0, rail_scroll_limit(layout::start_vp_h(), self.rail.len()));
        r(item.left, item.top - offset, item.right, item.bottom - offset)
    }
}

impl StartNode {
    fn bounds(&self) -> (i32, i32) {
        match *self {
            Self::SectionHeader { top, bottom, .. } | Self::LetterHeader { top, bottom, .. }
            | Self::PinTile { top, bottom, .. } | Self::AppRow { top, bottom, .. } => (top, bottom),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Page {
    version: LayoutVersion,
    scroll: i32,
    group: Option<(usize, usize)>,
}

impl Page {
    fn new(version: LayoutVersion) -> Self {
        Self { version, scroll: SCROLL_Y.get(), group: OPEN_PIN_GROUP.get().map(|g| (g.idx, g.scroll_row)) }
    }
}

#[derive(Clone, PartialEq)]
struct Press {
    page: Page,
    action: Act,
    right: bool,
    path: Option<String>,
}

#[derive(Default)]
struct Targets {
    language: Option<winrust_common::Lang>,
    document: Option<Rc<StartLayout>>,
    hits: Option<(Viewport, Rc<Vec<(RECT, Act)>>)>,
    painted: Option<(Page, Rc<StartLayout>)>,
    press: Option<Press>,
}

thread_local! {
    static TARGETS: RefCell<Targets> = RefCell::new(Targets::default());
}

pub(in crate::fly) fn clear_start_layout() {
    TARGETS.set(Targets::default());
}

pub(in crate::fly) fn start_language_changed() -> bool {
    let language = lang!();
    TARGETS.with_borrow_mut(|s| s.language.replace(language).is_some_and(|old| old != language))
}

fn cache_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("WINRUST_START_NO_CACHE").is_none())
}

pub(super) fn find_layout(version: LayoutVersion) -> Option<Rc<StartLayout>> {
    if !cache_enabled() { return None; }
    TARGETS.with_borrow(|s| s.document.as_ref().filter(|l| l.version == version).cloned())
}

pub(super) fn remember_layout(layout: StartLayout) -> Rc<StartLayout> {
    let layout = Rc::new(layout);
    TARGETS.with_borrow_mut(|s| {
        s.document = Some(layout.clone());
        s.hits = None;
        if s.painted.as_ref().is_some_and(|(page, _)| page.version != layout.version) {
            s.painted = None;
        }
    });
    layout
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Viewport {
    page: Page,
    rail: i32,
    letters: bool,
    confirm: i32,
    hidden_power: u32,
}

pub(in crate::fly) fn start_hits(w: i32, h: i32) -> Rc<Vec<(RECT, Act)>> {
    let layout = start_layout(w);
    let view = Viewport {
        page: Page::new(layout.version), rail: rail_scroll(), letters: start_letters_active(),
        confirm: CONFIRM.get(), hidden_power: opt(Opt::HideStartPower),
    };
    if let Some(hits) = TARGETS.with_borrow(|s| s.hits.as_ref().filter(|(key, _)| *key == view).map(|(_, hits)| hits.clone())) {
        return hits;
    }
    let hits = Rc::new(build_start_hits(&layout, w, h));
    TARGETS.with_borrow_mut(|s| s.hits = Some((view, hits.clone())));
    hits
}

pub(in crate::fly) fn note_start_paint(layout: Rc<StartLayout>) {
    TARGETS.with_borrow_mut(|state| state.painted = Some((Page::new(layout.version), layout)));
}

pub(in crate::fly) fn action_layout() -> Option<Rc<StartLayout>> {
    let page = Page::new(LayoutVersion::new(size(Kind::Start).0, APPS_GEN.load(Acquire)));
    let layout = TARGETS.with_borrow(|state| state.painted.as_ref()
        .filter(|(painted, _)| *painted == page && !start_letters_active())
        .map(|(_, layout)| Rc::clone(layout)));
    if layout.is_none() { unsafe { invalidate(); } }
    layout
}

fn resolve_press(action: Act, right: bool) -> Option<Press> {
    let layout = action_layout()?;
    let path = match action {
        Act::App(i) => Some(layout.app(i)?.path_str.clone()),
        Act::PinItem(i) => match lock_pins().items.get(i)? {
            crate::start_pins::StartItem::App(path) => Some(path.clone()),
            crate::start_pins::StartItem::Group { .. } => None,
        },
        Act::PinGroupMember(i) => match lock_pins().items.get(OPEN_PIN_GROUP.get()?.idx)? {
            crate::start_pins::StartItem::Group { apps, .. } => Some(apps.get(i)?.clone()),
            _ => return None,
        },
        _ => return None,
    };
    Some(Press { page: Page::new(layout.version), action, right, path })
}

pub(in crate::fly) fn begin_start_press(action: Act, right: bool) -> bool {
    let press = resolve_press(action, right);
    let valid = press.is_some();
    TARGETS.with_borrow_mut(|state| state.press = press);
    valid
}

pub(in crate::fly) fn cancel_start_press() {
    TARGETS.with_borrow_mut(|state| state.press = None);
}

/// A changed page cancels the gesture even if a row with the same number is still under the cursor.
pub(in crate::fly) fn finish_start_press(action: Option<Act>, right: bool) -> bool {
    let Some(down) = TARGETS.with_borrow_mut(|state| state.press.take()) else { return false };
    action.and_then(|a| resolve_press(a, right)).is_some_and(|up| up == down)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A separate process owns the app catalog and option table. It never runs a launcher.
    #[test]
    fn start_actions_match_the_painted_rows_and_leave_preferences_untouched() {
        const CHILD: &str = "WINRUST_START_TARGET_TEST";
        if std::env::var_os(CHILD).is_some() {
            exercise_targets();
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let dir = std::env::temp_dir().join(format!("winrust-start-targets-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir(dir.join("WinRust")).unwrap();
        let prefs = dir.join("WinRust/start-menu.txt");
        for text in [None, Some("layout=list\n"), Some("layout=grid\n"), Some("future=value\r\nlayout=grid\r\ngroup_by_initial=0\r\n")] {
            if let Some(s) = text { std::fs::write(&prefs, s).unwrap(); }
            let output = std::process::Command::new(&exe)
                .args(["--exact", "fly::start_pins_ui::targets::tests::start_actions_match_the_painted_rows_and_leave_preferences_untouched"])
                .env("APPDATA", &dir).env(CHILD, "1").env_remove("WINRUST_START_NO_CACHE").output().unwrap();
            let message = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && message.contains("1 passed"), "{message}\n{}", String::from_utf8_lossy(&output.stderr));
            assert_eq!(std::fs::read(&prefs).ok().as_deref(), text.map(str::as_bytes));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn exercise_targets() {
        SCALE.set(1.0);
        BAR_ROOM.set(640);
        crate::opt_vals()[Opt::StartRecent as usize].store(2, Relaxed);
        let w = size(Kind::Start).0;
        let app = |name: &str, path: &str| AppEntry::new(name.into(), wide(path), false);
        let recent = app("Zulu", r"C:\Recent.exe");
        unsafe { note_windows_recent_launch(&recent); }
        *lock_apps() = vec![
            app("Éclair", r"C:\One.exe"), recent, app("Zulu", r"C:\Other.exe"),
            app("微信", r"C:\WeChat.exe"), app("Tools", &format!("{GROUP}Tools")),
            app("Alpha", r"C:\Start Menu\Programs\Tools\A.exe"),
            app("Zoom", r"C:\Start Menu\Programs\Tools\Z.exe"),
        ];
        APPS_GEN.fetch_add(1, Release);
        *lock_open_group() = "Tools".into();
        OPEN_GROUP_GEN.set(1);
        for grid in [false, true] {
            assert!(crate::start_prefs::set_grid(grid));
            let layout = start_layout(w);
            assert_eq!(layout.all_grid, grid);
            let hits = start_hits(w, start_h());
            for i in 0..500 { let _ = act_at(Kind::Start, i, 120); }
            assert!(Rc::ptr_eq(&hits, &start_hits(w, start_h())), "hot moves must reuse their exact hit table");
            SCROLL_Y.set(1);
            assert!(!Rc::ptr_eq(&hits, &start_hits(w, start_h())));
            assert!(Rc::ptr_eq(&layout, &start_layout(w)), "scrolling must not reorder the document");
            SCROLL_Y.set(0);
            CONFIRM.set(3);
            assert!(start_hits(w, start_h()).iter().any(|(_, action)| *action == Act::PowerGo(3)));
            CONFIRM.set(-1);
            assert!(!start_hits(w, start_h()).iter().any(|(_, action)| *action == Act::PowerGo(3)));
            assert_eq!(layout.recent_count, 1);
            assert_eq!(layout.filtered[0], 1);
            assert!(layout.filtered.windows(3).any(|i| i == [4, 5, 6]));
            assert!(layout.filtered.iter().position(|&i| i == 2) < layout.filtered.iter().position(|&i| i == 0));
            let mut launches = Vec::new();
            for (i, &catalog_row) in layout.filtered.iter().enumerate() {
                let top = layout.nodes.iter().find_map(|n| match *n {
                    StartNode::AppRow { idx, top, .. } if idx == i => Some(top),
                    _ => None,
                }).unwrap();
                SCROLL_Y.set(top.min(max_scroll_y(layout.content_h)));
                note_start_paint(layout.clone());
                let (rc, act) = rects(Kind::Start).into_iter().find(|(_, a)| *a == Act::App(i)).unwrap();
                let hit = act_at(Kind::Start, (rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2).unwrap().1;
                assert_eq!(act, hit);
                let expected = &layout.apps[catalog_row].path_str;
                for right in [false, true] {
                    assert!(begin_start_press(hit, right));
                    assert!(finish_start_press(Some(hit), right));
                    let chosen = action_layout().unwrap();
                    let target = chosen.app(i).unwrap();
                    assert_eq!(target.path_str, *expected);
                    if !target.is_group {
                        assert_eq!(menus::safe_admin_target(&target.path_str).unwrap().1, *expected);
                        launches.push(target.path_str.clone());
                    }
                }
            }
            assert_eq!(launches.len(), 2 * (layout.app_count - 1));
            SCROLL_Y.set(0);
            note_start_paint(layout);
            assert!(begin_start_press(Act::App(1), false));
            QUERY_GEN.set(QUERY_GEN.get() + 1);
            assert!(!finish_start_press(Some(Act::App(1)), false));
        }
        for right in [false, true] {
            let before = start_layout(w);
            note_start_paint(before.clone());
            assert!(begin_start_press(Act::App(1), right));
            lock_apps().swap(1, 2);
            APPS_GEN.fetch_add(1, Release);
            assert!(action_layout().is_none(), "Enter on an obsolete frame must be ignored");
            let after = start_layout(w);
            assert_ne!(before.apps[1].path_str, after.apps[1].path_str);
            note_start_paint(after);
            assert!(!finish_start_press(Some(Act::App(1)), right));
        }
        let old = start_layout(w);
        QUERY.set("Zulu".into());
        QUERY_GEN.set(QUERY_GEN.get() + 1);
        let matches = start_layout(w);
        assert_eq!(matches.app_count, 2);
        assert!(!matches.all_grid);
        assert_ne!(matches.app(0).unwrap().path, matches.app(1).unwrap().path);
        assert!(!Rc::ptr_eq(&old, &matches));
        SCALE.set(1.5);
        assert!(!Rc::ptr_eq(&matches, &start_layout(w)));
        clear_start_layout();
        assert!(action_layout().is_none());
        TARGETS.with_borrow(|s| assert!(s.document.is_none() && s.hits.is_none()));
    }
}
