//! Default component selection for the installer window and `install all`.

/// Resolve explicit names and "all" in installer table order, regardless of the argument order.
pub(crate) fn install_order<'a, I: Iterator<Item = usize>>(
    names: &[&'a str],
    defaults: impl Fn() -> I,
    find: impl Fn(&str) -> Option<usize>,
) -> Result<Vec<usize>, &'a str> {
    let mut indices = Vec::new();
    for &name in names {
        if name == "all" {
            indices.extend(defaults());
        } else {
            indices.push(find(name).ok_or(name)?);
        }
    }
    indices.sort_unstable();
    indices.dedup();
    Ok(indices)
}

/// Which installed plugins `update all` refreshes.
pub(crate) fn updatable_all(plugins: impl IntoIterator<Item = (usize, bool, bool)>) -> Vec<usize> {
    plugins.into_iter().filter(|&(_, has_actions, installed)| has_actions && installed).map(|(i, ..)| i).collect()
}

/// What the window has picked when it opens: installed, or preselected on a fresh install.
pub(crate) fn preselected(installed: bool, fresh: bool) -> bool {
    installed || fresh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_order_expands_defaults_and_deduplicates_in_table_order() {
        let plugins = ["nativebar"];
        let defaults = || [0].into_iter();
        let find = |name: &str| plugins.iter().position(|&plugin| plugin == name);
        assert_eq!(install_order(&["all", "nativebar"], defaults, find), Ok(vec![0]));
        assert_eq!(install_order(&["nativebar", "unknown"], defaults, find), Err("unknown"));
    }

    #[test]
    fn fresh_install_preselects_nativebar() {
        assert!(preselected(false, true));
        assert!(preselected(true, false));
        assert!(!preselected(false, false));
    }

    #[test]
    fn update_all_picks_installed_active_plugins() {
        let plugins = [(0, true, true), (1, true, false), (2, false, true)];
        assert_eq!(updatable_all(plugins), vec![0]);
    }
}
