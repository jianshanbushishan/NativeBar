//! Hover preview state, hold hysteresis, media detection, and card layout.

use super::*;
use super::icons::{CardIcon, Thumbnail};
use super::thumbbar::TbButton;

#[derive(Default)]
pub(super) struct PvState {
    pub(super) wins: Vec<HWND>,
    pub(super) rects: Vec<RECT>,
    pub(super) thumbs: Vec<Option<Thumbnail>>,
    pub(super) icons: Vec<CardIcon>,
    pub(super) sel: Option<usize>,
    pub(super) media: Vec<bool>,
    pub(super) media_hot: Option<(usize, u8)>,
    pub(super) tb: Vec<Vec<TbButton>>,
    pub(super) cx: i32, // the button's screen x or y, before the popup is clamped to its monitor
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PreviewHold {
    Hover, // hides 300 ms after the pointer leaves both the preview and its button
    WaitingRelease, // opened from a menu header: ignore releasing the click that opened it
    Pinned(isize), // stays up until hovered, Escape, another flyout, focus change, or an outside click
}

#[derive(Clone, Copy)]
pub(super) struct HoldInput {
    pub(super) inside: bool,
    pub(super) on_btn: bool,
    pub(super) down: bool,
    pub(super) esc: bool,
    pub(super) fly_open: bool,
    pub(super) fg: isize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum HoldStep {
    Keep(PreviewHold, u64),
    Hide,
}

pub(super) fn step_hold(hold: PreviewHold, away: u64, now: u64, i: HoldInput) -> HoldStep {
    if i.fly_open {
        return HoldStep::Hide; // never leave a preview sitting behind an open menu or flyout
    }
    match hold {
        PreviewHold::Hover => {
            if i.inside || i.on_btn {
                HoldStep::Keep(PreviewHold::Hover, 0)
            } else if away == 0 {
                HoldStep::Keep(PreviewHold::Hover, now)
            } else if now.saturating_sub(away) > 300 {
                HoldStep::Hide // a short grace period: the pointer crosses the gap between the button and the previews
            } else {
                HoldStep::Keep(PreviewHold::Hover, away)
            }
        }
        PreviewHold::WaitingRelease => {
            if i.esc {
                HoldStep::Hide
            } else if i.down {
                HoldStep::Keep(PreviewHold::WaitingRelease, 0)
            } else if i.inside || i.on_btn {
                HoldStep::Keep(PreviewHold::Hover, 0)
            } else {
                HoldStep::Keep(PreviewHold::Pinned(i.fg), 0)
            }
        }
        PreviewHold::Pinned(saved_fg) => {
            if i.esc || (!i.inside && (i.down || i.fg != saved_fg)) {
                HoldStep::Hide
            } else if i.inside || i.on_btn {
                HoldStep::Keep(PreviewHold::Hover, 0)
            } else {
                HoldStep::Keep(PreviewHold::Pinned(saved_fg), 0)
            }
        }
    }
}

pub(crate) unsafe fn mouse_down() -> bool {
    (GetAsyncKeyState(VK_LBUTTON as i32) | GetAsyncKeyState(VK_RBUTTON as i32) | GetAsyncKeyState(VK_MBUTTON as i32)) < 0
}

thread_local! {
    pub(crate) static PVWND: Cell<HWND> = const { Cell::new(null_mut()) };
    pub(super) static PV: RefCell<PvState> = RefCell::new(PvState::default());
    pub(super) static PV_GEN: Cell<u64> = const { Cell::new(0) }; // bumped on every layout/hide so WM_PAINT never overwrites newer state
    pub(super) static PV_BAR: Cell<HWND> = const { Cell::new(null_mut()) }; // the other monitor's bar the previews are over, null: the main one
    pub(super) static PV_BTN: Cell<i32> = const { Cell::new(NONE) };
    pub(super) static PV_AWAY: Cell<u64> = const { Cell::new(0) };
    pub(super) static PV_HOLD: Cell<PreviewHold> = const { Cell::new(PreviewHold::Hover) };
}

/// Executable and AppUserModelID are alternative matches. Only open the shell property store on a miss.
pub(super) fn matches_media_window(app_id: &str, exe: &str, aumid: impl FnOnce() -> String) -> bool {
    crate::quick::media_matches_app(app_id, exe, "") || crate::quick::media_matches_app(app_id, "", &aumid())
}

/// Which of `wins` belong to the active SMTC media session: only these cards carry the transport strip, so the
/// controls never sit on a window the media does not belong to. The session names its app (an AppUserModelID or exe);
/// when several windows of that app could be the player and the track title is distinctive, only the windows whose own
/// title carries the track count.
unsafe fn media_for(wins: &[HWND]) -> Vec<bool> {
    let Some((app_id, title)) = crate::quick::MEDIA.lock().ok().and_then(|g| {
        g.as_ref().filter(|m| !m.app_id.trim().is_empty()).map(|m| (m.app_id.clone(), m.title.clone()))
    }) else {
        return vec![false; wins.len()];
    };
    let matched: Vec<bool> = wins.iter().map(|&w| matches_media_window(&app_id, &exe_of(w), || win_meta(w))).collect();
    if matched.iter().filter(|&&on| on).count() > 1 && title.trim().len() >= 4 {
        let titles: Vec<String> = wins.iter().map(|&w| win_title(w)).collect();
        narrow_by_title(&matched, &titles, &title)
    } else {
        matched
    }
}

/// Narrows `matched` to the windows whose title carries the track, when that leaves some but not all of them out
/// (none: the player names the track differently than the window does; all: it is no distinction). `matched` and
/// `titles` run parallel.
pub(super) fn narrow_by_title(matched: &[bool], titles: &[String], track: &str) -> Vec<bool> {
    let needle = track.trim().to_lowercase();
    let narrowed: Vec<bool> = matched.iter().zip(titles).map(|(&on, t)| on && t.to_lowercase().contains(&needle)).collect();
    let of = matched.iter().filter(|&&on| on).count();
    let with = narrowed.iter().filter(|&&on| on).count();
    if with > 0 && with < of { narrowed } else { matched.to_vec() }
}

/// The bottom-strip flag per card: a card carries the strip when it belongs to the media session or its window
/// registered thumbnail-toolbar buttons (#1813). Runs parallel to `wins`.
pub(super) fn strip_flags(wins: &[HWND], tb: &[Vec<TbButton>]) -> Vec<bool> {
    let media = unsafe { media_for(wins) };
    media.iter().zip(tb).map(|(&m, t)| m || !t.is_empty()).collect()
}

/// Pure layout for preview popup cards with `pad` included on all four sides.
pub(super) fn layout_pv_rects(win_n: usize, aw: i32, ah: i32, cw: i32, win_ch: i32, gap: i32, pad: i32) -> (Vec<RECT>, i32, i32) {
    let (mut rects, tw, th) = grid(win_n, aw, ah, cw, win_ch, gap);
    for r in &mut rects {
        *r = RECT { left: r.left + pad, top: r.top + pad, right: r.right + pad, bottom: r.bottom + pad };
    }
    (rects, tw + 2 * pad, th + 2 * pad)
}
