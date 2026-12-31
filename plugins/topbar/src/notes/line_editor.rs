//! Single-line input editing state (`LineEditor`) for note Title and Search bar.
//! Supports mouse click/drag/double-click/triple-click selection, word navigation,
//! selection-aware clipboard, and inline IME preedit splicing.

use super::doc::char_byte_idx;

/// Single-line input editing state (used for note Title and Search bar).
#[derive(Clone, Debug, Default)]
pub(crate) struct LineEditor {
    pub(crate) cursor: usize,
    pub(crate) anchor: usize,
    pub(crate) dragging: bool,
    pub(crate) preedit: String,
    last_click_ms: u64,
    click_count: u8,
    last_click_pt: (i32, i32),
}

impl LineEditor {
    pub(crate) fn clear(&mut self) {
        self.cursor = 0;
        self.anchor = 0;
        self.dragging = false;
        self.preedit.clear();
        self.click_count = 0;
    }

    pub(crate) fn clamp(&mut self, text: &str) {
        let len = text.chars().count();
        self.cursor = self.cursor.min(len);
        self.anchor = self.anchor.min(len);
    }

    pub(crate) fn sel_range(&self, text: &str) -> (usize, usize) {
        let len = text.chars().count();
        let a = self.anchor.min(len);
        let b = self.cursor.min(len);
        if a <= b { (a, b) } else { (b, a) }
    }

    pub(crate) fn has_sel(&self, text: &str) -> bool {
        let (lo, hi) = self.sel_range(text);
        lo < hi
    }

    pub(crate) fn select_all(&mut self, text: &str) {
        self.anchor = 0;
        self.cursor = text.chars().count();
    }

    pub(crate) fn on_click(&mut self, text: &str, char_idx: usize, now_ms: u64, pt: (i32, i32), dbl_ms: u32) {
        let len = text.chars().count();
        let idx = char_idx.min(len);
        let near = (pt.0 - self.last_click_pt.0).abs() <= 4 && (pt.1 - self.last_click_pt.1).abs() <= 4;
        if near && now_ms.saturating_sub(self.last_click_ms) <= dbl_ms as u64 {
            self.click_count = (self.click_count + 1).min(3);
        } else {
            self.click_count = 1;
        }
        self.last_click_ms = now_ms;
        self.last_click_pt = pt;
        match self.click_count {
            2 => {
                let (lo, hi) = line_word_bounds(text, idx);
                self.anchor = lo;
                self.cursor = hi;
                self.dragging = false;
            }
            3 => {
                self.select_all(text);
                self.dragging = false;
            }
            _ => {
                self.anchor = idx;
                self.cursor = idx;
                self.dragging = true;
            }
        }
    }

    pub(crate) fn drag_to(&mut self, text: &str, char_idx: usize) {
        if self.dragging {
            self.cursor = char_idx.min(text.chars().count());
        }
    }

    pub(crate) fn end_drag(&mut self) {
        self.dragging = false;
    }

    pub(crate) fn move_cursor(&mut self, text: &str, delta: isize, word: bool, shift: bool) {
        self.clamp(text);
        let len = text.chars().count();
        if !shift && self.has_sel(text) {
            let (lo, hi) = self.sel_range(text);
            self.cursor = if delta < 0 { lo } else { hi };
            self.anchor = self.cursor;
            return;
        }
        let next = if word {
            step_word(text, self.cursor, delta)
        } else if delta < 0 {
            self.cursor.saturating_sub(1)
        } else {
            (self.cursor + 1).min(len)
        };
        self.cursor = next;
        if !shift {
            self.anchor = next;
        }
    }

    pub(crate) fn move_edge(&mut self, text: &str, to_end: bool, shift: bool) {
        let len = text.chars().count();
        self.cursor = if to_end { len } else { 0 };
        if !shift {
            self.anchor = self.cursor;
        }
    }

    fn delete_sel(&mut self, text: &mut String) -> bool {
        let (lo, hi) = self.sel_range(text);
        if lo >= hi {
            return false;
        }
        let (lb, hb) = (char_byte_idx(text, lo), char_byte_idx(text, hi));
        text.drain(lb..hb);
        self.cursor = lo;
        self.anchor = lo;
        true
    }

    pub(crate) fn insert(&mut self, text: &mut String, s: &str, max_chars: usize) -> bool {
        let clean: String = s.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() && !self.has_sel(text) {
            return false;
        }
        let mut next = text.clone();
        self.delete_sel(&mut next);
        let cur_len = next.chars().count();
        let room = max_chars.saturating_sub(cur_len);
        let piece: String = clean.chars().take(room).collect();
        if piece.is_empty() && next == *text {
            return false;
        }
        let at = self.cursor.min(cur_len);
        let b = char_byte_idx(&next, at);
        next.insert_str(b, &piece);
        self.cursor = at + piece.chars().count();
        self.anchor = self.cursor;
        *text = next;
        true
    }

    pub(crate) fn backspace(&mut self, text: &mut String, word: bool) -> bool {
        self.clamp(text);
        if self.delete_sel(text) {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let target = if word { step_word(text, self.cursor, -1) } else { self.cursor - 1 };
        let (lb, hb) = (char_byte_idx(text, target), char_byte_idx(text, self.cursor));
        text.drain(lb..hb);
        self.cursor = target;
        self.anchor = target;
        true
    }

    pub(crate) fn delete_forward(&mut self, text: &mut String, word: bool) -> bool {
        self.clamp(text);
        if self.delete_sel(text) {
            return true;
        }
        let len = text.chars().count();
        if self.cursor >= len {
            return false;
        }
        let target = if word { step_word(text, self.cursor, 1) } else { self.cursor + 1 };
        let (lb, hb) = (char_byte_idx(text, self.cursor), char_byte_idx(text, target));
        text.drain(lb..hb);
        true
    }

    pub(crate) fn copy_selected(&self, text: &str) -> Option<String> {
        let (lo, hi) = self.sel_range(text);
        if lo >= hi {
            return None;
        }
        Some(text[char_byte_idx(text, lo)..char_byte_idx(text, hi)].to_string())
    }

    pub(crate) fn cut_selected(&mut self, text: &mut String) -> Option<String> {
        let out = self.copy_selected(text)?;
        self.delete_sel(text);
        Some(out)
    }

    /// Returns `(display_text, caret_char_idx)` with inline IME `preedit` spliced at `cursor`.
    pub(crate) fn display_with_preedit(&self, text: &str) -> (String, usize) {
        let len = text.chars().count();
        let cur = self.cursor.min(len);
        if self.preedit.is_empty() {
            return (text.to_string(), cur);
        }
        let b = char_byte_idx(text, cur);
        let mut disp = String::with_capacity(text.len() + self.preedit.len());
        disp.push_str(&text[..b]);
        disp.push_str(&self.preedit);
        disp.push_str(&text[b..]);
        (disp, cur + self.preedit.chars().count())
    }
}

fn line_word_bounds(text: &str, idx: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return (0, 0);
    }
    let i = idx.min(chars.len() - 1);
    let kind = |c: char| -> u8 {
        if c.is_whitespace() { 0 } else if c.is_ascii_alphanumeric() || c == '_' { 1 } else { 2 }
    };
    let k = kind(chars[i]);
    let mut lo = i;
    while lo > 0 && kind(chars[lo - 1]) == k { lo -= 1; }
    let mut hi = i + 1;
    while hi < chars.len() && kind(chars[hi]) == k { hi += 1; }
    (lo, hi)
}

pub(super) fn step_word(text: &str, pos: usize, delta: isize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut i = pos.min(len);
    if delta < 0 {
        while i > 0 && chars[i - 1].is_whitespace() { i -= 1; }
        if i > 0 {
            let is_w = chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_';
            while i > 0 && !chars[i - 1].is_whitespace()
                && (chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_') == is_w
            {
                i -= 1;
            }
        }
    } else {
        while i < len && chars[i].is_whitespace() { i += 1; }
        if i < len {
            let is_w = chars[i].is_ascii_alphanumeric() || chars[i] == '_';
            while i < len && !chars[i].is_whitespace()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') == is_w
            {
                i += 1;
            }
        }
    }
    i
}
