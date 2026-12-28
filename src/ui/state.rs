//! Shared plugin selection helpers used by CLI commands.
use super::*;

pub(crate) fn ready() -> impl Iterator<Item = usize> {
    (0..PLUGINS.len()).filter(|&i| PLUGINS[i].actions.is_some() && PLUGINS[i].bulk)
}

pub(crate) fn reset_selection() {
    let fresh = !ready().any(|i| INSTALLED[i].load(Relaxed));
    for i in ready() {
        SELECTED[i].store(preselected(INSTALLED[i].load(Relaxed), fresh), Relaxed);
    }
}
