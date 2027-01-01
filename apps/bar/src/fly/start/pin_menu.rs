//! Keep pending Start checks scoped to one live menu and one path.
//! The menu callback owns the only strong reference after the popup opens.
use super::*;
use std::rc::{Rc, Weak};
use std::sync::atomic::AtomicUsize;
use windows_sys::Win32::UI::WindowsAndMessaging::{HMENU, ModifyMenuW, MF_BYCOMMAND};

pub(in crate::fly) const PIN_READY: u32 = WM_APP + 23;
pub(in crate::fly) const VERB_READY: u32 = WM_APP + 25;
static SESSION: AtomicUsize = AtomicUsize::new(1);

pub(crate) struct PinMenu {
    token: usize,
    path: String,
    pinned: Cell<Option<bool>>,
    checking_verb: Cell<bool>,
}

#[derive(Clone, Copy)]
enum Target {
    Bar(usize),
    Popup(HMENU),
}

struct Watch {
    owner: HWND,
    menu: Weak<PinMenu>,
    target: Target,
}

impl Watch {
    fn current(&self, hw: HWND, token: usize) -> Option<Rc<PinMenu>> {
        self.menu.upgrade().filter(|m| self.owner == hw && m.token == token)
    }
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

impl PinMenu {
    pub(crate) fn new(path: &str) -> Rc<Self> {
        Rc::new(Self {
            token: SESSION.fetch_add(1, Relaxed),
            path: path.to_string(),
            pinned: Cell::new(start_pinned(path)),
            checking_verb: Cell::new(false),
        })
    }

    pub(in crate::fly) fn pending(&self) -> bool { self.pinned.get().is_none() }

    pub(in crate::fly) fn label(&self) -> &'static str {
        let Some(pinned) = self.pinned.get() else {
            return t!("Checking Start pins…", "正在检查固定状态…");
        };
        if pinned { t!("Remove from Start", "从开始菜单移除") } else { t!("Add to Start", "添加到开始菜单") }
    }

    pub(crate) fn row(&self) -> MItem {
        MItem { head: self.pending(), disabled: self.pending(), ..MItem::new(self.label()) }
    }

    pub(crate) fn watch_row(self: &Rc<Self>, row: usize) {
        if is_open(Kind::Menu) { self.watch(Target::Bar(row)); }
    }

    pub(in crate::fly) fn watch_popup(self: &Rc<Self>, menu: HMENU) {
        self.watch(Target::Popup(menu));
    }

    fn watch(self: &Rc<Self>, target: Target) {
        let owner = FH.get();
        if owner.is_null() { return; }
        WATCH.set(Some(Watch { owner, menu: Rc::downgrade(self), target }));
        // Recheck hot answers too: a link can be replaced without moving its menu row.
        pin_index::check(&self.path, owner, self.token);
    }

    pub(in crate::fly) fn stop(&self) {
        WATCH.with_borrow_mut(|slot| {
            if slot.as_ref().is_some_and(|w| w.menu.as_ptr() == self) { *slot = None; }
        });
    }

    pub(crate) fn pick(&self) {
        self.stop();
        if let Some(expected) = self.pinned.get() {
            pin_index::toggle(self.path.clone(), expected);
        }
    }
}

pub(in crate::fly) unsafe fn catalog_ready(hw: HWND, verb_token: Option<usize>) {
    let live = WATCH.with_borrow(|slot| {
        let watch = slot.as_ref()?;
        let Target::Popup(menu) = watch.target else { return None };
        if watch.owner != hw { return None; }
        let check = watch.menu.upgrade()?;
        if verb_token.is_some_and(|token| token != check.token) { return None; }
        Some((check, menu))
    });
    if let Some((check, menu)) = live && is_open(Kind::Start) && IsMenu(menu) != 0 {
        refresh_app_menu(menu, &check.path, verb_token.is_some(), || {
            // Probe the Shell verb on its own STA. Only the matching, still
            // open popup may pick up the result, never a reused menu handle.
            static PROBE: crate::shared::StaWorker<(isize, usize, String), ()> = crate::shared::StaWorker::new(
                std::time::Duration::from_secs(2), || (), |_, (owner, token, path), _| {
                    if admin::Launcher::for_app(wide(&path), &path).is_some() {
                        unsafe { PostMessageW(owner as HWND, VERB_READY, token, 0); }
                    }
                });
            if !check.checking_verb.replace(true) {
                PROBE.submit((hw as isize, check.token, check.path.clone()));
            }
        });
    }
}

pub(in crate::fly) unsafe fn pin_ready(hw: HWND, token: usize) {
    if token == 0 {
        pins_io::show_drop_result(hw);
        return;
    }
    let live = WATCH.with_borrow(|watch| {
        let w = watch.as_ref()?;
        Some((w.current(hw, token)?, w.target))
    });
    let Some((check, target)) = live else { return };
    let state = start_pinned(&check.path);
    if check.pinned.replace(state) == state { return; }
    match target {
        Target::Bar(row) if is_open(Kind::Menu) => {
            MITEMS.with_borrow_mut(|items| {
                if let Some(item) = items.get_mut(row) { *item = check.row(); }
            });
            InvalidateRect(hw, null(), 0);
        }
        Target::Popup(menu) if is_open(Kind::Start) => {
            let flags = MF_BYCOMMAND | if state.is_some() { MF_STRING } else { MF_GRAYED };
            ModifyMenuW(menu, 4, flags, 4, wide(check.label()).as_ptr());
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_answer_cannot_update_another_target_or_closed_menu() {
        let menu = PinMenu::new("one.lnk");
        let next = PinMenu::new("two.lnk");
        let owner = std::ptr::dangling_mut();
        let watch = Watch { owner, target: Target::Bar(0), menu: Rc::downgrade(&menu) };
        let token = menu.token;
        assert!(watch.current(owner, token).is_some());
        assert!(watch.current(owner, next.token).is_none());
        assert!(watch.current(null_mut(), token).is_none());
        drop(menu);
        assert!(watch.current(owner, token).is_none());
    }

    #[test]
    fn pending_check_is_not_a_command_and_keeps_the_same_height() {
        let check = PinMenu::new("x");
        check.pinned.set(None);
        MITEMS.set(vec![check.row(), MItem::new("Open")]);
        let (before, h) = menu_rows();
        assert!(!rects(Kind::Menu).iter().any(|(_, a)| *a == Act::Menu(0)));
        check.pinned.set(Some(false));
        MITEMS.with_borrow_mut(|items| items[0] = check.row());
        assert_eq!(menu_rows(), (before, h));
        assert!(rects(Kind::Menu).iter().any(|(_, a)| *a == Act::Menu(0)));
        MITEMS.set(Vec::new());
    }
}
