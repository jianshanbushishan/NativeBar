//! Ids, selection and the progress shared with the install thread.
use super::*;

pub(crate) const ID_MAIN: usize = 0;
pub(crate) const ID_ROLLBACK: usize = 1;
pub(crate) const ID_OK: usize = 2;
pub(crate) const ID_CANCEL: usize = 3;
pub(crate) const ID_LANG: usize = 6;
pub(crate) const ID_BACK: usize = 10;
pub(crate) const ID_UPD_PAGE: usize = 15;
pub(crate) const ID_CHECK: usize = 100;
pub(crate) const STARTING: usize = usize::MAX - 1;

pub(crate) const HEAD: u32 = rgb(13, 27, 42);

thread_local! {
    pub(crate) static PAGE: Cell<u8> = const { Cell::new(0) }; // 0 choosing, 2 working, 3 done
    pub(crate) static REMOVING_ALL: Cell<bool> = const { Cell::new(false) };
    pub(crate) static UPD_ONLY: Cell<bool> = const { Cell::new(false) };
}
pub(crate) static PICK: [std::sync::atomic::AtomicBool; PLUGINS.len()] = [const { std::sync::atomic::AtomicBool::new(false) }; PLUGINS.len()];

pub(crate) fn open_update_page() {
    UPD_ONLY.set(true);
    updatable().for_each(|i| PICK[i].store(STALE[i].load(Relaxed), Relaxed));
    MSG.lock().unwrap().0.clear();
    PAGE.set(0);
    HOVER.set(None);
}

pub(crate) fn updatable() -> impl Iterator<Item = usize> {
    rows().filter(|&i| INSTALLED[i].load(Relaxed))
}

pub(crate) fn any_stale() -> bool {
    updatable().any(|i| STALE[i].load(Relaxed))
}

pub(crate) fn picked() -> Vec<usize> {
    updatable().filter(|&i| STALE[i].load(Relaxed) && PICK[i].load(Relaxed)).collect()
}

pub(crate) static RESULTS: Mutex<Vec<(usize, bool, Option<String>)>> = Mutex::new(Vec::new());

pub(crate) fn ready() -> impl Iterator<Item = usize> {
    (0..PLUGINS.len()).filter(|&i| PLUGINS[i].actions.is_some() && PLUGINS[i].bulk)
}

pub(crate) fn rows() -> impl Iterator<Item = usize> {
    ready()
}

pub(crate) fn diff() -> (Vec<usize>, Vec<usize>) {
    let list: Vec<usize> = rows().collect();
    plan(&list, |i| INSTALLED[i].load(Relaxed), |i| SELECTED[i].load(Relaxed))
}

pub(crate) fn reset_selection() {
    UPD_ONLY.set(false);
    PICK.iter().for_each(|p| p.store(false, Relaxed));
    let fresh = !rows().any(|i| INSTALLED[i].load(Relaxed));
    for i in rows() {
        SELECTED[i].store(preselected(INSTALLED[i].load(Relaxed), fresh), Relaxed);
    }
}

pub(crate) static STEPS: Mutex<Vec<(usize, bool)>> = Mutex::new(Vec::new());
