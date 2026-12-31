//! Semantic UI & keyboard focus tree shared by mouse hit-testing, keyboard navigation, and
//! headless layout/accessibility verification.

use crate::layout::{RectI, ScrollViewport};

/// WM_KEYDOWN / WM_SYSKEYDOWN bit 30 is set if the key was already down.
/// Only a fresh press may activate a button or advance a confirmation.
pub fn first_key_press(lparam: isize) -> bool {
    lparam & (1 << 30) == 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiRole {
    Tab,
    StageZone,
    SearchInput,
    Button,
    Switch,
    Segment,
    Slider,
    HotkeyRecorder,
    CardOption,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiNode {
    pub id: u32,
    pub role: UiRole,
    pub label: String,
    pub rect: RectI,
    pub enabled: bool,
    pub checked: Option<bool>,
}

#[derive(Default)]
pub struct FocusTree {
    nodes: Vec<UiNode>,
    // Keyboard order includes enabled off-screen controls. Hit testing and the
    // visual audit see only nodes clipped to the current viewport.
    order: Vec<(u32, RectI, RectI)>,
    frame_offset: Option<i32>,
    focused_id: Option<u32>,
    keyboard_mode: bool,
}

impl FocusTree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin_frame(&mut self) {
        self.nodes.clear();
        self.order.clear();
        self.frame_offset = None;
    }

    pub fn register(
        &mut self,
        id: u32,
        role: UiRole,
        label: impl Into<String>,
        rect: RectI,
        enabled: bool,
        checked: Option<bool>,
    ) -> bool {
        self.register_clipped(id, role, label, rect, enabled, checked, rect)
    }

    pub(crate) fn register_clipped(
        &mut self, id: u32, role: UiRole, label: impl Into<String>, rect: RectI,
        enabled: bool, checked: Option<bool>, clip: RectI,
    ) -> bool {
        if enabled && !rect.is_empty() {
            self.order.push((id, rect, clip));
        }
        let vis = rect.intersect(clip);
        if vis.is_empty() || (rect.w() >= 16 && rect.h() >= 16 && (vis.w() < 16 || vis.h() < 16)) {
            return false;
        }
        self.nodes.push(UiNode {
            id,
            role,
            label: label.into(),
            rect: vis,
            enabled,
            checked,
        });
        self.keyboard_mode && self.focused_id == Some(id)
    }

    pub fn nodes(&self) -> &[UiNode] {
        &self.nodes
    }

    pub fn focused_id(&self) -> Option<u32> {
        self.focused_id
    }

    pub fn focused_node(&self) -> Option<&UiNode> {
        let id = self.focused_id?;
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn keyboard_mode(&self) -> bool {
        self.keyboard_mode
    }

    pub fn set_pointer_mode(&mut self) {
        self.keyboard_mode = false;
    }

    pub fn set_focus(&mut self, id: Option<u32>, keyboard: bool) {
        self.focused_id = id;
        self.keyboard_mode = keyboard;
    }

    /// Hit-tests topmost registered interactive node at `(x, y)`.
    pub fn hit_test(&self, x: i32, y: i32) -> Option<&UiNode> {
        self.nodes.iter().rev().find(|n| n.enabled && n.rect.contains(x, y))
    }

    /// Moves focus forward (`Tab` / `Down`) or backward (`Shift+Tab` / `Up`) across enabled nodes.
    pub fn step_focus(&mut self, forward: bool) -> Option<u32> {
        self.keyboard_mode = true;
        let live = &self.order;
        if live.is_empty() {
            self.focused_id = None;
            return None;
        }
        let next = match self.focused_id.and_then(|cur| live.iter().position(|x| x.0 == cur)) {
            None => if forward { live[0] } else { *live.last().unwrap() },
            Some(idx) if forward => live[(idx + 1) % live.len()],
            Some(0) => *live.last().unwrap(),
            Some(idx) => live[idx - 1],
        };
        self.focused_id = Some(next.0);
        self.focused_id
    }

    /// Use the exact viewport of the drawn frame even if multiple keyboard
    /// messages arrive before the next paint.
    pub fn step_and_reveal(&mut self, forward: bool, scroll: &mut ScrollViewport) -> Option<u32> {
        let id = self.step_focus(forward)?;
        let (_, rect, clip) = *self.order.iter().find(|n| n.0 == id)?;
        if clip.h() == scroll.view_h && scroll.view_h > 0 {
            let offset = *self.frame_offset.get_or_insert(scroll.offset);
            let top = offset + rect.top - clip.top;
            let margin = ((scroll.view_h - rect.h()) / 2).clamp(0, 8);
            scroll.ensure_visible(top, top + rect.h(), margin);
            scroll.clamp();
        }
        self.focused_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_reaches_entire_list_while_hits_only_see_viewport() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let row = (40.0 * scale) as i32;
            let clip = RectI::from_xywh(5, (194.0 * scale) as i32, 150, row * 3);
            let mut scroll = ScrollViewport { offset: 0, content_h: 25 * row, view_h: clip.h() };
            let mut tree = FocusTree::new();
            let frame = |tree: &mut FocusTree, off| {
                tree.begin_frame();
                for i in 0..25 {
                    let rect = RectI::from_xywh(5, clip.top + i * row - off, 150, row);
                    tree.register_clipped(i as u32, UiRole::Button, "Item", rect, true, None, clip);
                }
            };
            frame(&mut tree, 0);
            assert_eq!(tree.nodes().len(), 3);
            assert!(tree.hit_test(10, clip.bottom).is_none());
            for (forward, expected) in (0..25).map(|i| (true, i)).chain((0..24).rev().map(|i| (false, i))) {
                assert_eq!(tree.step_and_reveal(forward, &mut scroll), Some(expected));
                frame(&mut tree, scroll.offset);
                assert_eq!(tree.focused_node().unwrap().rect.h(), row);
            }
            assert_eq!(scroll.offset, 0);
        }
    }

    #[test]
    fn focus_cycles_cleanly_and_hit_tests_topmost_node() {
        let mut tree = FocusTree::new();
        tree.begin_frame();
        tree.register(10, UiRole::Tab, "Appearance", RectI::from_xywh(0, 0, 120, 36), true, Some(true));
        tree.register(20, UiRole::Switch, "AutoDark", RectI::from_xywh(0, 44, 200, 36), true, Some(false));
        tree.register(30, UiRole::Button, "Disabled", RectI::from_xywh(0, 88, 120, 36), false, None);

        assert_eq!(tree.step_focus(true), Some(10));
        assert_eq!(tree.step_focus(true), Some(20));
        assert_eq!(tree.step_focus(true), Some(10), "wraps around skipping disabled");
        assert_eq!(tree.step_focus(false), Some(20));
        assert_eq!(tree.hit_test(40, 50).map(|n| n.id), Some(20));
        assert_eq!(tree.hit_test(40, 95), None);
    }
}
