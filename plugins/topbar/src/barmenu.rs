//! topbar: the right-click menu of an empty spot of the bar: which items it has, in what order, and where its
//! dividers stand (`%APPDATA%\topbar-barmenu.txt`).

use super::*;

pub(crate) use winrust_common::barmenu::{CATALOG, Entry, Item, default_order, parse, serialize, shown};
#[cfg(test)]
pub(crate) use winrust_common::barmenu::{divided, has_divider_above, shifted};

pub(crate) fn file() -> PathBuf {
    appdata_file("topbar-barmenu.txt")
}

pub(crate) fn order() -> Vec<Entry> {
    parse(&std::fs::read_to_string(file()).unwrap_or_default())
}

pub(crate) fn patch(entries: &[Entry]) -> winrust_common::profile::ConfigPatch {
    winrust_common::profile::ConfigPatch::default().user_file("topbar-barmenu.txt", Some(serialize(entries).into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use winrust_common::barmenu::OFF;
    use Item::*;

    fn items(v: &[Entry]) -> Vec<Item> {
        v.iter().filter_map(|e| match e { Entry::Item(i) => Some(*i), _ => None }).collect()
    }

    fn of(text: &str) -> Vec<Entry> {
        parse(text)
    }

    #[test]
    fn close_requires_opt_in_and_survives_an_explicit_save() {
        for text in ["", "  ", "bars\n", "# old profile\nbars\n", "-close\n"] {
            assert!(!items(&of(text)).contains(&CloseBar));
        }
        let opted = of("close\n---\nbars\n");
        assert_eq!(items(&opted)[0], CloseBar);
        assert_eq!(parse(&serialize(&opted)), opted);
        assert_ne!(default_order().last(), Some(&Entry::Divider));
    }

    #[test]
    fn default_order_has_section_breaks() {
        let s = shown(&default_order(), |_| true);
        assert_eq!(items(&default_order()), CATALOG.iter().copied().filter(|i| !OFF.contains(i)).collect::<Vec<_>>());
        assert_eq!(s.iter().filter(|(_, sep)| *sep).count(), 1);
        assert!(s.iter().find(|(x, _)| *x == BarSettings).unwrap().1);
        assert!(!s[0].1);
        assert_eq!(parse(""), default_order());
    }

    #[test]
    fn file_order_wins_and_minus_hides() {
        let v = of("bars\nshowdesk\n-close\nlock\n");
        assert_eq!(items(&v), vec![BarSettings, ShowDesktop, Lock, TaskMgr, QuickSettings, WinSettings, Personalization, Hardware]);
    }

    #[test]
    fn a_hidden_item_stays_hidden_and_unknown_lines_are_skipped() {
        let v = of("-close\n# a comment\n\n-winset\nnope\nlock\n");
        let shown_items = items(&v);
        assert!(!shown_items.contains(&CloseBar));
        assert!(!shown_items.contains(&WinSettings));
        assert_eq!(shown_items[0], Lock);
        assert_eq!(shown_items.len(), CATALOG.len() - OFF.len());
        assert!(of("-close\nclose\n").iter().any(|e| matches!(e, Entry::Item(x) if *x == CloseBar)));
        assert!(!of("close\n-close\n").iter().any(|e| matches!(e, Entry::Item(x) if *x == CloseBar)));
    }

    #[test]
    fn dividers_stand_where_the_file_puts_them() {
        let v = of("lock\n---\nbars\n");
        assert_eq!(v[0], Entry::Item(Lock));
        assert_eq!(v[1], Entry::Divider);
        assert_eq!(v[2], Entry::Item(BarSettings));
        assert_eq!(v[3], Entry::Item(TaskMgr));
        let s = shown(&v, |_| true);
        assert_eq!(s[0], (Lock, false));
        assert_eq!(s[1], (BarSettings, true));
        assert_eq!(s[2], (TaskMgr, false));
    }

    #[test]
    fn round_trip_keeps_the_dividers_and_the_hidden() {
        let v = of("-hardware\nlock\n---\nbars\n");
        assert!(!items(&v).contains(&Hardware));
        let text = serialize(&v);
        assert_eq!(parse(&text), v);
        assert!(text.starts_with("lock\n---\nbars\n"));
        assert!(text.contains("-hardware\n"));
        assert_eq!(text.lines().last(), Some("-close"));
        let mut v = of("lock\n");
        assert_eq!(v.pop(), Some(Entry::Item(Hardware)));
        assert_eq!(v[0], Entry::Item(Lock));
    }

    #[test]
    fn a_divider_that_cannot_show_drops_on_the_way_to_the_screen() {
        let s = shown(&of("---\nlock\n---\n---\nbars\n---\n"), |_| true);
        assert_eq!(s[0], (Lock, false));
        assert_eq!(s[1], (BarSettings, true));
        let s = shown(&of("lock\n---\nhardware\n---\nbars\n"), |i| i != Hardware);
        assert_eq!(s[0], (Lock, false));
        assert_eq!(s[1], (BarSettings, true));
        assert_eq!(s[2], (TaskMgr, false));
    }

    fn whole_menu() -> Vec<Entry> {
        let mut v = Vec::new();
        for i in CATALOG {
            if matches!(i, Lock | BarSettings | CloseBar) { v.push(Entry::Divider); }
            v.push(Entry::Item(i));
        }
        v
    }

    #[test]
    fn shift_moves_items_past_the_dividers_and_wraps() {
        let mut v = of("showdesk\n---\nlock\n");
        assert!(shifted(&mut v, ShowDesktop, false));
        assert_eq!(&v[..3], &[Entry::Item(Lock), Entry::Divider, Entry::Item(ShowDesktop)]);
        assert!(shifted(&mut v, ShowDesktop, true));
        assert_eq!(&v[..3], &[Entry::Item(ShowDesktop), Entry::Divider, Entry::Item(Lock)]);
        let mut w = whole_menu();
        assert!(shifted(&mut w, ShowDesktop, true));
        assert_eq!(w[0], Entry::Item(CloseBar));
        assert_eq!(w[1], Entry::Item(TaskMgr));
        let n = w.len();
        assert_eq!(w[n - 2], Entry::Divider);
        assert_eq!(w[n - 1], Entry::Item(ShowDesktop));
        let mut u = whole_menu();
        assert!(shifted(&mut u, CloseBar, false));
        assert_eq!(u[0], Entry::Item(CloseBar));
        assert_eq!(u[1], Entry::Item(TaskMgr));
        let mut h = of("-lock\n");
        assert!(!shifted(&mut h, Lock, true));
        assert!(!items(&h).contains(&Lock));
    }

    #[test]
    fn the_divider_toggle_puts_one_above_and_takes_it_back() {
        let mut v = of("lock\nbars\n");
        assert!(divided(&mut v, BarSettings));
        assert_eq!(&v[..3], &[Entry::Item(Lock), Entry::Divider, Entry::Item(BarSettings)]);
        assert!(has_divider_above(&v, BarSettings));
        assert!(!has_divider_above(&v, Lock));
        assert!(!divided(&mut v, BarSettings));
        assert!(!v.contains(&Entry::Divider));
        assert!(!divided(&mut v, Lock));
        assert_eq!(v, of("lock\nbars\n"));
        let mut w = of("lock\n---\nbars\n");
        assert!(has_divider_above(&w, BarSettings));
        assert!(!divided(&mut w, BarSettings));
        assert!(!w.contains(&Entry::Divider));
    }

    #[test]
    fn serialize_leaves_a_divider_out_where_it_would_never_show() {
        let text = serialize(&of("---\nlock\n---\n---\nbars\n---\n"));
        assert!(text.starts_with("lock\n---\nbars\n"));
        assert!(!text.contains("---\n---"));
        assert_eq!(text.matches("---").count(), 2);
        let mut whole = whole_menu();
        whole.push(Entry::Divider);
        assert_eq!(serialize(&whole).matches("---").count(), 3);
    }
}
