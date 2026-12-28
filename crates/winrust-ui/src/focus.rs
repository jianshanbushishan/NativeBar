//! Semantic UI & keyboard focus tree shared by mouse hit-testing, keyboard navigation, and
//! headless layout/accessibility verification.

use crate::layout::RectI;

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
    focused_id: Option<u32>,
    keyboard_mode: bool,
}

impl FocusTree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin_frame(&mut self) {
        self.nodes.clear();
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
        self.nodes.push(UiNode {
            id,
            role,
            label: label.into(),
            rect,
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
        let live: Vec<u32> = self.nodes.iter().filter(|n| n.enabled && !n.rect.is_empty()).map(|n| n.id).collect();
        if live.is_empty() {
            self.focused_id = None;
            return None;
        }
        let next = match self.focused_id.and_then(|cur| live.iter().position(|&x| x == cur)) {
            None => if forward { live[0] } else { *live.last().unwrap() },
            Some(idx) if forward => live[(idx + 1) % live.len()],
            Some(0) => *live.last().unwrap(),
            Some(idx) => live[idx - 1],
        };
        self.focused_id = Some(next);
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
