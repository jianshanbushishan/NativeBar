//! Pure editing state machines for Sticky Notes:
//! - `LineEditor`: single-line caret, drag/double/triple-click, word nav, clipboard & IME preedit (Title & Search).
//! - `RichEditor`: multi-block rich document editor with live Markdown block & inline-code triggers,
//!   selection-aware clipboard, per-note Undo/Redo, and inline formatting marks.

use super::doc::{Block, BlockKind, RichDoc, mark, parse_block_prefix};
pub(crate) use super::line_editor::LineEditor;
use super::line_editor::step_word;

const MAX_UNDO: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
struct UndoSnap {
    doc: RichDoc,
    cursor: usize,
    anchor: usize,
}

/// Multi-block rich document editor state with live Markdown triggers and Undo/Redo.
#[derive(Clone, Debug)]
pub(crate) struct RichEditor {
    pub(crate) note_id: u64,
    pub(crate) rev: u64,
    pub(crate) doc: RichDoc,
    pub(crate) source: String,
    pub(crate) cursor: usize,
    pub(crate) anchor: usize,
    pub(crate) pending_marks: Option<u8>,
    pub(crate) dragging: bool,
    pub(crate) preedit: String,
    pub(crate) preferred_x: Option<i32>,
    last_click_ms: u64,
    click_count: u8,
    last_click_pt: (i32, i32),
    undo_stack: Vec<UndoSnap>,
    undo_idx: usize,
}

impl Default for RichEditor {
    fn default() -> Self {
        Self::new()
    }
}

impl RichEditor {
    pub(crate) fn new() -> Self {
        let doc = RichDoc::empty();
        Self {
            note_id: 0,
            rev: 0,
            source: String::new(),
            cursor: 0,
            anchor: 0,
            pending_marks: None,
            dragging: false,
            preedit: String::new(),
            preferred_x: None,
            last_click_ms: 0,
            click_count: 0,
            last_click_pt: (0, 0),
            undo_stack: vec![UndoSnap { doc: doc.clone(), cursor: 0, anchor: 0 }],
            undo_idx: 0,
            doc,
        }
    }

    fn bump_rev(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// Synchronizes editor state from the persistent store when switching notes or after external edits.
    pub(crate) fn sync_from_note(&mut self, id: u64, content: &str) {
        if self.note_id == id && self.source == content {
            return;
        }
        let doc = RichDoc::parse(content);
        let switching = self.note_id != id;
        self.note_id = id;
        self.source = content.to_string();
        self.doc = doc.clone();
        self.bump_rev();
        if switching {
            let end = self.doc.total_chars();
            self.cursor = end;
            self.anchor = end;
            self.pending_marks = None;
            self.dragging = false;
            self.preedit.clear();
            self.preferred_x = None;
            self.click_count = 0;
            self.undo_stack = vec![UndoSnap { doc, cursor: end, anchor: end }];
            self.undo_idx = 0;
        } else {
            let end = self.doc.total_chars();
            self.cursor = self.cursor.min(end);
            self.anchor = self.anchor.min(end);
            self.preferred_x = None;
        }
    }

    pub(crate) fn sel_range(&self) -> (usize, usize) {
        let total = self.doc.total_chars();
        let a = self.anchor.min(total);
        let b = self.cursor.min(total);
        if a <= b { (a, b) } else { (b, a) }
    }

    pub(crate) fn has_sel(&self) -> bool {
        let (lo, hi) = self.sel_range();
        lo < hi
    }

    pub(crate) fn selected_len(&self) -> usize {
        let (lo, hi) = self.sel_range();
        hi - lo
    }

    pub(crate) fn active_marks(&self) -> u8 {
        if let Some(m) = self.pending_marks {
            return m;
        }
        let (lo, hi) = self.sel_range();
        if lo < hi {
            let (sb, sc) = self.doc.flat_to_pos(lo);
            let (eb, ec) = self.doc.flat_to_pos(hi);
            let mut acc = 0xFFu8;
            let mut saw = false;
            for bi in sb..=eb {
                let b = &self.doc.blocks[bi];
                let from = if bi == sb { sc } else { 0 };
                let to = if bi == eb { ec } else { b.char_len() };
                for &m in &b.marks[from.min(b.char_len())..to.min(b.char_len())] {
                    acc &= m;
                    saw = true;
                }
            }
            return if saw { acc } else { 0 };
        }
        let (bi, ci) = self.doc.flat_to_pos(self.cursor);
        let b = &self.doc.blocks[bi];
        if ci > 0 { b.marks.get(ci - 1).copied().unwrap_or(0) & !mark::CODE } else { 0 }
    }

    pub(crate) fn set_caret(&mut self, flat: usize, extend: bool) {
        let total = self.doc.total_chars();
        self.cursor = flat.min(total);
        if !extend {
            self.anchor = self.cursor;
        }
        self.pending_marks = None;
        self.preferred_x = None;
    }

    pub(crate) fn on_click(&mut self, flat: usize, now_ms: u64, pt: (i32, i32), dbl_ms: u32) {
        let total = self.doc.total_chars();
        let idx = flat.min(total);
        let near = (pt.0 - self.last_click_pt.0).abs() <= 5 && (pt.1 - self.last_click_pt.1).abs() <= 5;
        if near && now_ms.saturating_sub(self.last_click_ms) <= dbl_ms as u64 {
            self.click_count = (self.click_count + 1).min(3);
        } else {
            self.click_count = 1;
        }
        self.last_click_ms = now_ms;
        self.last_click_pt = pt;
        self.pending_marks = None;
        self.preferred_x = None;
        match self.click_count {
            2 => {
                let (lo, hi) = self.doc.word_bounds(idx);
                self.anchor = lo;
                self.cursor = hi;
                self.dragging = false;
            }
            3 => {
                let (lo, hi) = self.doc.block_bounds(idx);
                self.anchor = lo;
                self.cursor = hi;
                self.dragging = false;
            }
            _ => {
                self.anchor = idx;
                self.cursor = idx;
                self.dragging = true;
            }
        }
    }

    pub(crate) fn drag_to(&mut self, flat: usize) {
        if self.dragging {
            self.cursor = flat.min(self.doc.total_chars());
            self.pending_marks = None;
            self.preferred_x = None;
        }
    }

    pub(crate) fn end_drag(&mut self) {
        self.dragging = false;
    }

    pub(crate) fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.doc.total_chars();
        self.pending_marks = None;
        self.preferred_x = None;
    }

    pub(crate) fn move_horizontal(&mut self, delta: isize, word: bool, shift: bool) {
        if !shift && self.has_sel() {
            let (lo, hi) = self.sel_range();
            self.set_caret(if delta < 0 { lo } else { hi }, false);
            return;
        }
        let next = if word {
            let plain = self.doc.plain_text();
            step_word(&plain, self.cursor, delta)
        } else if delta < 0 {
            self.cursor.saturating_sub(1)
        } else {
            (self.cursor + 1).min(self.doc.total_chars())
        };
        self.set_caret(next, shift);
    }

    pub(crate) fn move_line_edge(&mut self, to_end: bool, shift: bool) {
        let (lo, hi) = self.doc.block_bounds(self.cursor);
        self.set_caret(if to_end { hi } else { lo }, shift);
    }

    fn delete_selection_inner(&mut self) -> bool {
        let (lo, hi) = self.sel_range();
        if lo >= hi {
            return false;
        }
        let (sb, sc) = self.doc.flat_to_pos(lo);
        let (eb, ec) = self.doc.flat_to_pos(hi);
        if sb == eb {
            self.doc.blocks[sb].drain_chars(sc, ec);
        } else {
            let tail_text = self.doc.blocks[eb].slice_text(ec, self.doc.blocks[eb].char_len()).to_string();
            let tail_marks = self.doc.blocks[eb].marks[ec..].to_vec();
            let sb_len = self.doc.blocks[sb].char_len();
            self.doc.blocks[sb].drain_chars(sc, sb_len);
            self.doc.blocks[sb].text.push_str(&tail_text);
            self.doc.blocks[sb].marks.extend(tail_marks);
            self.doc.blocks.drain((sb + 1)..=eb);
        }
        self.cursor = lo;
        self.anchor = lo;
        true
    }

    fn typing_marks(&self) -> u8 {
        self.active_marks()
    }

    pub(crate) fn insert_text(&mut self, raw: &str) {
        let m = self.typing_marks();
        self.delete_selection_inner();
        let norm = raw.replace("\r\n", "\n").replace('\r', "\n");
        for ch in norm.chars() {
            if ch == '\n' {
                self.enter_inner();
                continue;
            }
            if ch.is_control() {
                continue;
            }
            let (bi, ci) = self.doc.flat_to_pos(self.cursor);
            self.doc.blocks[bi].insert_str(ci, &ch.to_string(), m);
            self.cursor += 1;
            self.anchor = self.cursor;
            if ch == ' ' {
                self.try_markdown_block_trigger(bi);
            } else if ch == '`' {
                self.try_inline_code_trigger(bi);
            }
        }
        self.pending_marks = None;
        self.preferred_x = None;
        self.bump_rev();
    }

    fn try_markdown_block_trigger(&mut self, bi: usize) {
        let (kind, rest) = {
            let b = &self.doc.blocks[bi];
            if b.kind != BlockKind::Paragraph {
                return;
            }
            let (_, ci) = self.doc.flat_to_pos(self.cursor);
            let prefix_slice = b.slice_text(0, ci);
            let (k, r) = parse_block_prefix(prefix_slice);
            if k == BlockKind::Paragraph || !r.is_empty() {
                return;
            }
            (k, ci)
        };
        let b = &mut self.doc.blocks[bi];
        b.kind = kind;
        b.drain_chars(0, rest);
        let new_flat = self.doc.pos_to_flat(bi, 0);
        self.cursor = new_flat;
        self.anchor = new_flat;
    }

    fn try_inline_code_trigger(&mut self, bi: usize) {
        let (bi_cur, ci) = self.doc.flat_to_pos(self.cursor);
        if bi_cur != bi || ci < 3 {
            return;
        }
        let b = &mut self.doc.blocks[bi];
        let chars: Vec<char> = b.text.chars().collect();
        if chars.get(ci - 1) != Some(&'`') {
            return;
        }
        // Scan backward for matching opening backtick not already styled as CODE.
        let mut open = None;
        for idx in (0..ci - 1).rev() {
            if b.marks.get(idx).copied().unwrap_or(0) & mark::CODE != 0 {
                break;
            }
            if chars[idx] == '`' {
                open = Some(idx);
                break;
            }
        }
        let Some(open_idx) = open else { return };
        if open_idx + 1 >= ci - 1 {
            return; // empty `` ``
        }
        // Remove closing backtick, style interior as CODE, remove opening backtick.
        b.drain_chars(ci - 1, ci);
        for m in &mut b.marks[(open_idx + 1)..(ci - 1)] {
            *m |= mark::CODE;
        }
        b.drain_chars(open_idx, open_idx + 1);
        let next = self.doc.pos_to_flat(bi, ci - 2);
        self.cursor = next;
        self.anchor = next;
    }

    pub(crate) fn paste_text(&mut self, raw: &str) {
        let norm = raw.replace("\r\n", "\n").replace('\r', "\n");
        if !RichDoc::has_simple_markdown(&norm) {
            self.insert_text(&norm);
            return;
        }
        self.delete_selection_inner();
        let parsed = RichDoc::parse(&norm);
        let (bi, ci) = self.doc.flat_to_pos(self.cursor);
        if parsed.blocks.len() == 1 {
            let src = &parsed.blocks[0];
            let b = &mut self.doc.blocks[bi];
            if b.kind == BlockKind::Paragraph && b.char_len() == 0 {
                b.kind = src.kind;
            }
            let byte = b.byte_idx(ci);
            b.text.insert_str(byte, &src.text);
            b.marks.splice(ci..ci, src.marks.iter().copied());
            let next = self.doc.pos_to_flat(bi, ci + src.char_len());
            self.cursor = next;
            self.anchor = next;
        } else {
            let tail_text = self.doc.blocks[bi].slice_text(ci, self.doc.blocks[bi].char_len()).to_string();
            let tail_marks = self.doc.blocks[bi].marks[ci..].to_vec();
            let bi_len = self.doc.blocks[bi].char_len();
            self.doc.blocks[bi].drain_chars(ci, bi_len);
            let first = &parsed.blocks[0];
            if self.doc.blocks[bi].char_len() == 0 && self.doc.blocks[bi].kind == BlockKind::Paragraph {
                self.doc.blocks[bi].kind = first.kind;
            }
            self.doc.blocks[bi].text.push_str(&first.text);
            self.doc.blocks[bi].marks.extend(first.marks.iter().copied());

            let insert_at = bi + 1;
            let mut mid: Vec<Block> = parsed.blocks[1..].to_vec();
            let last_idx = mid.len() - 1;
            let last_len = mid[last_idx].char_len();
            mid[last_idx].text.push_str(&tail_text);
            mid[last_idx].marks.extend(tail_marks);
            self.doc.blocks.splice(insert_at..insert_at, mid);
            let next = self.doc.pos_to_flat(insert_at + last_idx, last_len);
            self.cursor = next;
            self.anchor = next;
        }
        self.pending_marks = None;
        self.preferred_x = None;
        self.bump_rev();
    }

    fn enter_inner(&mut self) {
        self.delete_selection_inner();
        let (bi, ci) = self.doc.flat_to_pos(self.cursor);
        let cur_kind = self.doc.blocks[bi].kind;
        // Pressing Enter on an empty formatted block exits back to a plain paragraph.
        if cur_kind != BlockKind::Paragraph && self.doc.blocks[bi].char_len() == 0 {
            self.doc.blocks[bi].kind = BlockKind::Paragraph;
            self.pending_marks = None;
            self.preferred_x = None;
            self.bump_rev();
            return;
        }
        let next_kind = match cur_kind {
            BlockKind::Check { .. } => BlockKind::Check { done: false },
            BlockKind::Bullet => BlockKind::Bullet,
            BlockKind::Numbered => BlockKind::Numbered,
            BlockKind::Quote => BlockKind::Quote,
            BlockKind::Heading(_) | BlockKind::Paragraph => BlockKind::Paragraph,
        };
        let tail_text = self.doc.blocks[bi].slice_text(ci, self.doc.blocks[bi].char_len()).to_string();
        let tail_marks = self.doc.blocks[bi].marks[ci..].to_vec();
        let bi_len = self.doc.blocks[bi].char_len();
        self.doc.blocks[bi].drain_chars(ci, bi_len);
        self.doc.blocks.insert(bi + 1, Block::new(next_kind, tail_text, tail_marks));
        let next = self.doc.pos_to_flat(bi + 1, 0);
        self.cursor = next;
        self.anchor = next;
        self.pending_marks = None;
        self.preferred_x = None;
        self.bump_rev();
    }

    pub(crate) fn enter(&mut self) {
        self.enter_inner();
    }

    pub(crate) fn backspace(&mut self, word: bool) {
        if self.delete_selection_inner() {
            self.pending_marks = None;
            self.preferred_x = None;
            self.bump_rev();
            return;
        }
        let (bi, ci) = self.doc.flat_to_pos(self.cursor);
        if ci == 0 {
            if self.doc.blocks[bi].kind != BlockKind::Paragraph {
                self.doc.blocks[bi].kind = BlockKind::Paragraph;
                self.bump_rev();
                return;
            }
            if bi > 0 {
                let prev_len = self.doc.blocks[bi - 1].char_len();
                let removed = self.doc.blocks.remove(bi);
                self.doc.blocks[bi - 1].text.push_str(&removed.text);
                self.doc.blocks[bi - 1].marks.extend(removed.marks);
                let next = self.doc.pos_to_flat(bi - 1, prev_len);
                self.cursor = next;
                self.anchor = next;
                self.preferred_x = None;
                self.bump_rev();
            }
            return;
        }
        if word {
            let start = step_word(&self.doc.blocks[bi].text, ci, -1);
            self.doc.blocks[bi].drain_chars(start, ci);
            let next = self.doc.pos_to_flat(bi, start);
            self.cursor = next;
            self.anchor = next;
        } else {
            self.doc.blocks[bi].drain_chars(ci - 1, ci);
            let next = self.doc.pos_to_flat(bi, ci - 1);
            self.cursor = next;
            self.anchor = next;
        }
        self.pending_marks = None;
        self.preferred_x = None;
        self.bump_rev();
    }

    pub(crate) fn delete_forward(&mut self, word: bool) {
        if self.delete_selection_inner() {
            self.pending_marks = None;
            self.preferred_x = None;
            self.bump_rev();
            return;
        }
        let (bi, ci) = self.doc.flat_to_pos(self.cursor);
        let len = self.doc.blocks[bi].char_len();
        if ci >= len {
            if bi + 1 < self.doc.blocks.len() {
                let removed = self.doc.blocks.remove(bi + 1);
                self.doc.blocks[bi].text.push_str(&removed.text);
                self.doc.blocks[bi].marks.extend(removed.marks);
                self.preferred_x = None;
                self.bump_rev();
            }
            return;
        }
        let end = if word { step_word(&self.doc.blocks[bi].text, ci, 1) } else { ci + 1 };
        self.doc.blocks[bi].drain_chars(ci, end);
        self.preferred_x = None;
        self.bump_rev();
    }

    pub(crate) fn toggle_check(&mut self, block_idx: usize) -> bool {
        if self.doc.toggle_check(block_idx) {
            self.bump_rev();
            true
        } else {
            false
        }
    }

    pub(crate) fn toggle_mark(&mut self, bit: u8) -> bool {
        let (lo, hi) = self.sel_range();
        if lo == hi {
            let cur = self.active_marks();
            self.pending_marks = Some(cur ^ bit);
            return false;
        }
        let (sb, sc) = self.doc.flat_to_pos(lo);
        let (eb, ec) = self.doc.flat_to_pos(hi);
        let mut all_on = true;
        for bi in sb..=eb {
            let b = &self.doc.blocks[bi];
            let from = if bi == sb { sc } else { 0 };
            let to = if bi == eb { ec } else { b.char_len() };
            for &m in &b.marks[from.min(b.char_len())..to.min(b.char_len())] {
                if m & bit == 0 {
                    all_on = false;
                }
            }
        }
        for bi in sb..=eb {
            let b = &mut self.doc.blocks[bi];
            let len = b.char_len();
            let from = if bi == sb { sc } else { 0 };
            let to = if bi == eb { ec } else { len };
            for m in &mut b.marks[from.min(len)..to.min(len)] {
                if all_on { *m &= !bit; } else { *m |= bit; }
            }
        }
        self.pending_marks = None;
        self.bump_rev();
        true
    }

    pub(crate) fn clear_formatting(&mut self) -> bool {
        let (lo, hi) = self.sel_range();
        if lo == hi {
            let (bi, _) = self.doc.flat_to_pos(lo);
            let changed = self.doc.blocks[bi].kind != BlockKind::Paragraph
                || self.doc.blocks[bi].marks.iter().any(|&m| m != 0);
            self.doc.blocks[bi].kind = BlockKind::Paragraph;
            self.doc.blocks[bi].marks.fill(0);
            self.pending_marks = Some(0);
            if changed {
                self.bump_rev();
            }
            return changed;
        }
        let (sb, sc) = self.doc.flat_to_pos(lo);
        let (eb, ec) = self.doc.flat_to_pos(hi);
        for bi in sb..=eb {
            let b = &mut self.doc.blocks[bi];
            let len = b.char_len();
            let from = if bi == sb { sc } else { 0 };
            let to = if bi == eb { ec } else { len };
            b.marks[from.min(len)..to.min(len)].fill(0);
        }
        self.pending_marks = None;
        self.bump_rev();
        true
    }

    pub(crate) fn copy_selection(&self) -> Option<String> {
        let (lo, hi) = self.sel_range();
        (lo < hi).then(|| self.doc.selected_plain(lo, hi))
    }

    pub(crate) fn cut_selection(&mut self) -> Option<String> {
        let out = self.copy_selection()?;
        self.delete_selection_inner();
        self.pending_marks = None;
        self.preferred_x = None;
        self.bump_rev();
        Some(out)
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.undo_idx > 0
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.undo_idx + 1 < self.undo_stack.len()
    }

    pub(crate) fn undo(&mut self) -> bool {
        if !self.can_undo() {
            return false;
        }
        self.undo_idx -= 1;
        let snap = self.undo_stack[self.undo_idx].clone();
        self.doc = snap.doc;
        self.cursor = snap.cursor.min(self.doc.total_chars());
        self.anchor = snap.anchor.min(self.doc.total_chars());
        self.pending_marks = None;
        self.preferred_x = None;
        self.bump_rev();
        true
    }

    pub(crate) fn redo(&mut self) -> bool {
        if !self.can_redo() {
            return false;
        }
        self.undo_idx += 1;
        let snap = self.undo_stack[self.undo_idx].clone();
        self.doc = snap.doc;
        self.cursor = snap.cursor.min(self.doc.total_chars());
        self.anchor = snap.anchor.min(self.doc.total_chars());
        self.pending_marks = None;
        self.preferred_x = None;
        self.bump_rev();
        true
    }

    /// Commits current document to `source` and optionally appends an Undo snapshot.
    pub(crate) fn commit_and_serialize(&mut self, push_undo: bool) -> String {
        let out = self.doc.serialize();
        if push_undo {
            let snap = UndoSnap { doc: self.doc.clone(), cursor: self.cursor, anchor: self.anchor };
            let changed = self.undo_stack.get(self.undo_idx).is_none_or(|s| s.doc != snap.doc);
            if changed {
                self.undo_stack.truncate(self.undo_idx + 1);
                self.undo_stack.push(snap);
                if self.undo_stack.len() > MAX_UNDO {
                    let drop_n = self.undo_stack.len() - MAX_UNDO;
                    self.undo_stack.drain(0..drop_n);
                }
                self.undo_idx = self.undo_stack.len() - 1;
            }
        }
        self.source.clone_from(&out);
        out
    }

    /// Restores `self` back to `self.source` if persistence rejected an oversized edit.
    pub(crate) fn revert_to_source(&mut self) {
        self.doc = RichDoc::parse(&self.source);
        let end = self.doc.total_chars();
        self.cursor = self.cursor.min(end);
        self.anchor = self.anchor.min(end);
        self.bump_rev();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_editor_click_drag_select_copy_cut_and_preedit() {
        let mut ed = LineEditor::default();
        let mut s = String::from("hello world");
        ed.on_click(&s, 1, 100, (10, 10), 500);
        assert_eq!((ed.anchor, ed.cursor), (1, 1));
        ed.drag_to(&s, 5);
        ed.end_drag();
        assert_eq!(ed.copy_selected(&s).as_deref(), Some("ello"));
        assert_eq!(ed.cut_selected(&mut s).as_deref(), Some("ello"));
        assert_eq!(s, "h world");
        ed.preedit = "中".into();
        assert_eq!(ed.display_with_preedit(&s), ("h中 world".into(), 2));
        ed.preedit.clear();
        ed.on_click(&s, 3, 200, (30, 10), 500);
        ed.on_click(&s, 3, 350, (30, 10), 500);
        assert_eq!(ed.copy_selected(&s).as_deref(), Some("world"));
    }

    #[test]
    fn rich_editor_live_markdown_block_and_inline_code_triggers() {
        let mut ed = RichEditor::new();
        ed.insert_text("# ");
        assert_eq!(ed.doc.blocks[0].kind, BlockKind::Heading(1));
        ed.insert_text("Title");
        ed.enter();
        assert_eq!(ed.doc.blocks[1].kind, BlockKind::Paragraph);

        ed.insert_text("[] ");
        assert_eq!(ed.doc.blocks[1].kind, BlockKind::Check { done: false });
        ed.insert_text("Run `cargo`");
        assert_eq!(ed.doc.blocks[1].text, "Run cargo");
        assert!(ed.doc.blocks[1].marks[4..9].iter().all(|&m| m & mark::CODE != 0));
        assert_eq!(ed.doc.blocks[1].marks[0], 0);

        ed.enter();
        assert_eq!(ed.doc.blocks[2].kind, BlockKind::Check { done: false });
        ed.enter(); // empty checklist row exits back to Paragraph
        assert_eq!(ed.doc.blocks[2].kind, BlockKind::Paragraph);

        ed.insert_text("> ");
        assert_eq!(ed.doc.blocks[2].kind, BlockKind::Quote);
        ed.backspace(false); // col 0 backspace exits quote back to Paragraph
        assert_eq!(ed.doc.blocks[2].kind, BlockKind::Paragraph);
    }

    #[test]
    fn rich_editor_selection_format_clipboard_and_undo_redo() {
        let mut ed = RichEditor::new();
        ed.sync_from_note(1, "Alpha Beta\nGamma");
        let _ = ed.commit_and_serialize(false);
        ed.set_caret(0, false);
        ed.set_caret(5, true);
        assert_eq!(ed.copy_selection().as_deref(), Some("Alpha"));
        assert!(ed.toggle_mark(mark::BOLD));
        assert!(ed.toggle_mark(mark::HIGHLIGHT));
        let s1 = ed.commit_and_serialize(true);
        assert!(s1.contains("**==Alpha==**"));
        assert!(ed.undo());
        assert_eq!(ed.doc.serialize(), "Alpha Beta\nGamma");
        assert!(ed.redo());
        assert_eq!(ed.doc.serialize(), s1);
        assert_eq!(ed.cut_selection().as_deref(), Some("Alpha"));
        assert_eq!(ed.doc.plain_text(), " Beta\nGamma");
    }

    #[test]
    fn rich_editor_smart_paste_renders_markdown_blocks() {
        let mut ed = RichEditor::new();
        ed.paste_text("# Header\n- [x] Done\nUse `clip`");
        assert_eq!(ed.doc.blocks.len(), 3);
        assert_eq!(ed.doc.blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(ed.doc.blocks[1].kind, BlockKind::Check { done: true });
        assert!(ed.doc.blocks[2].marks[4..8].iter().all(|&m| m & mark::CODE != 0));
    }

    #[test]
    fn rev_tracks_mutations_and_checkbox_participates_in_undo_redo() {
        let mut ed = RichEditor::new();
        let r0 = ed.rev;
        ed.sync_from_note(7, "- [ ] Task");
        let r1 = ed.rev;
        assert!(r1 > r0);
        // Re-syncing identical content is a no-op.
        ed.sync_from_note(7, "- [ ] Task");
        assert_eq!(ed.rev, r1);
        assert!(ed.toggle_check(0));
        let r2 = ed.rev;
        assert!(r2 > r1);
        assert_eq!(ed.commit_and_serialize(true), "- [x] Task");
        assert!(ed.undo());
        assert!(ed.rev > r2);
        assert_eq!(ed.doc.blocks[0].kind, BlockKind::Check { done: false });
        assert!(ed.redo());
        assert_eq!(ed.doc.blocks[0].kind, BlockKind::Check { done: true });
    }
}
