//! Where everything stands on the installer's desktop, logical px. Pure: tested on its own (`[[test]] installer-desktop`).

#[allow(dead_code)]
pub(crate) const DESK_W: f32 = 980.0;
/// The picture ends here and the footer with the buttons starts.
#[allow(dead_code)]
pub(crate) const DESK_H: f32 = 594.0;
/// The taskbar at the bottom of the picture: the topbar component.
#[allow(dead_code)]
pub(crate) const BAR_T: f32 = 548.0;
/// Below the windows: the headline and up to three lines under it.
#[allow(dead_code)]
pub(crate) const SAY_T: f32 = 456.0;
const _: () = assert!(SAY_T < BAR_T && BAR_T < DESK_H);

/// A component's window on the desktop: None = the taskbar (`topbar`).
#[allow(dead_code)]
pub(crate) fn place(_name: &str) -> Option<[f32; 4]> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin_names() -> Vec<&'static str> {
        let table = include_str!("../main.rs").split_once("const PLUGINS").unwrap().1;
        let names: Vec<&str> = table
            .lines()
            .filter_map(|l| l.trim().strip_prefix("name: "))
            .map(|n| n.split(',').next().unwrap().trim_matches('"'))
            .collect();
        assert_eq!(names, vec!["topbar"], "the PLUGINS table was not read: {names:?}");
        names
    }

    #[test]
    fn every_component_is_placed() {
        for n in plugin_names() {
            assert!(n == "topbar" || place(n).is_some(), "{n} has no place on the installer's desktop");
        }
    }
}
