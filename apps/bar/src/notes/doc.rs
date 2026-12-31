//! Pure rich-text document model and backward-compatible Markdown-subset codec for Sticky Notes.
//! Supports mixed blocks (paragraph, heading, interactive checkbox, bullet, numbered, quote)
//! and 6 inline marks (bold, italic, underline, strike, highlight, inline code).

use nativebar_common::dwrite::RichStyleRun;

pub(crate) mod mark {
    pub(crate) const BOLD: u8 = 1 << 0;
    pub(crate) const ITALIC: u8 = 1 << 1;
    pub(crate) const UNDERLINE: u8 = 1 << 2;
    pub(crate) const STRIKE: u8 = 1 << 3;
    pub(crate) const HIGHLIGHT: u8 = 1 << 4;
    pub(crate) const CODE: u8 = 1 << 5;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockKind {
    Paragraph,
    Heading(u8),
    Check { done: bool },
    Bullet,
    Numbered,
    Quote,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    pub(crate) kind: BlockKind,
    pub(crate) text: String,
    /// Per-char inline mark bitmask; invariant: `marks.len() == text.chars().count()`.
    pub(crate) marks: Vec<u8>,
}

impl Block {
    pub(crate) fn new(kind: BlockKind, text: String, marks: Vec<u8>) -> Self {
        let len = text.chars().count();
        let mut m = marks;
        m.resize(len, 0);
        Self { kind, text, marks: m }
    }

    pub(crate) fn empty(kind: BlockKind) -> Self {
        Self { kind, text: String::new(), marks: Vec::new() }
    }

    pub(crate) fn char_len(&self) -> usize {
        self.marks.len()
    }

    pub(crate) fn byte_idx(&self, ch: usize) -> usize {
        char_byte_idx(&self.text, ch)
    }

    pub(crate) fn insert_str(&mut self, at: usize, s: &str, m: u8) {
        let at = at.min(self.char_len());
        let b = self.byte_idx(at);
        self.text.insert_str(b, s);
        let n = s.chars().count();
        self.marks.splice(at..at, std::iter::repeat_n(m, n));
    }

    pub(crate) fn drain_chars(&mut self, lo: usize, hi: usize) {
        let len = self.char_len();
        let (lo, hi) = (lo.min(len), hi.min(len));
        if lo >= hi {
            return;
        }
        let (lb, hb) = (self.byte_idx(lo), self.byte_idx(hi));
        self.text.drain(lb..hb);
        self.marks.drain(lo..hi);
    }

    pub(crate) fn slice_text(&self, lo: usize, hi: usize) -> &str {
        let len = self.char_len();
        let (lo, hi) = (lo.min(len), hi.min(len));
        if lo >= hi {
            return "";
        }
        &self.text[self.byte_idx(lo)..self.byte_idx(hi)]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RichDoc {
    pub(crate) blocks: Vec<Block>,
}

impl Default for RichDoc {
    fn default() -> Self {
        Self::empty()
    }
}

impl RichDoc {
    pub(crate) fn empty() -> Self {
        Self { blocks: vec![Block::empty(BlockKind::Paragraph)] }
    }

    pub(crate) fn parse(raw: &str) -> Self {
        if raw.is_empty() {
            return Self::empty();
        }
        let blocks: Vec<Block> = raw
            .split('\n')
            .map(|line| {
                let (kind, body) = parse_block_prefix(line);
                let (text, marks) = parse_inline_marks(body);
                Block::new(kind, text, marks)
            })
            .collect();
        if blocks.is_empty() { Self::empty() } else { Self { blocks } }
    }

    pub(crate) fn serialize(&self) -> String {
        let mut out = Vec::with_capacity(self.blocks.len());
        let mut num_idx = 0usize;
        for b in &self.blocks {
            let prefix = match b.kind {
                BlockKind::Paragraph => { num_idx = 0; String::new() }
                BlockKind::Heading(1) => { num_idx = 0; "# ".to_string() }
                BlockKind::Heading(2) => { num_idx = 0; "## ".to_string() }
                BlockKind::Heading(_) => { num_idx = 0; "### ".to_string() }
                BlockKind::Check { done: false } => { num_idx = 0; "- [ ] ".to_string() }
                BlockKind::Check { done: true } => { num_idx = 0; "- [x] ".to_string() }
                BlockKind::Bullet => { num_idx = 0; "- ".to_string() }
                BlockKind::Numbered => { num_idx += 1; format!("{num_idx}. ") }
                BlockKind::Quote => { num_idx = 0; "> ".to_string() }
            };
            let inline = serialize_inline_marks(&b.text, &b.marks);
            out.push(format!("{prefix}{inline}"));
        }
        out.join("\n")
    }

    /// Returns `true` when `raw` contains simple Markdown block prefixes or paired inline markers
    /// worth auto-rendering on paste.
    pub(crate) fn has_simple_markdown(raw: &str) -> bool {
        if raw.lines().any(|line| !matches!(parse_block_prefix(line).0, BlockKind::Paragraph)) {
            return true;
        }
        has_inline_markers(raw)
    }

    pub(crate) fn total_chars(&self) -> usize {
        if self.blocks.is_empty() {
            return 0;
        }
        let body: usize = self.blocks.iter().map(Block::char_len).sum();
        body + self.blocks.len().saturating_sub(1)
    }

    pub(crate) fn flat_to_pos(&self, flat: usize) -> (usize, usize) {
        let mut rem = flat;
        for (i, b) in self.blocks.iter().enumerate() {
            let len = b.char_len();
            if rem <= len {
                return (i, rem);
            }
            rem -= len + 1;
        }
        let last = self.blocks.len().saturating_sub(1);
        (last, self.blocks.get(last).map_or(0, Block::char_len))
    }

    pub(crate) fn pos_to_flat(&self, block_idx: usize, ch_idx: usize) -> usize {
        let mut flat = 0usize;
        for (i, b) in self.blocks.iter().enumerate() {
            if i == block_idx {
                return flat + ch_idx.min(b.char_len());
            }
            flat += b.char_len() + 1;
        }
        self.total_chars()
    }

    pub(crate) fn plain_text(&self) -> String {
        self.blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    pub(crate) fn selected_plain(&self, lo: usize, hi: usize) -> String {
        let total = self.total_chars();
        let (lo, hi) = (lo.min(total), hi.min(total));
        if lo >= hi {
            return String::new();
        }
        let (sb, sc) = self.flat_to_pos(lo);
        let (eb, ec) = self.flat_to_pos(hi);
        if sb == eb {
            return self.blocks[sb].slice_text(sc, ec).to_string();
        }
        let mut out = String::new();
        out.push_str(self.blocks[sb].slice_text(sc, self.blocks[sb].char_len()));
        for b in &self.blocks[(sb + 1)..eb] {
            out.push('\n');
            out.push_str(&b.text);
        }
        out.push('\n');
        out.push_str(self.blocks[eb].slice_text(0, ec));
        out
    }

    pub(crate) fn summary(&self) -> (String, Option<(usize, usize)>) {
        let mut total = 0usize;
        let mut done = 0usize;
        for b in &self.blocks {
            if let BlockKind::Check { done: d } = b.kind {
                total += 1;
                if d {
                    done += 1;
                }
            }
        }
        let preview = if total > 0 {
            self.blocks
                .iter()
                .find(|b| matches!(b.kind, BlockKind::Check { done: false }) && !b.text.trim().is_empty())
                .or_else(|| self.blocks.iter().find(|b| !b.text.trim().is_empty()))
                .map(|b| b.text.clone())
                .unwrap_or_default()
        } else {
            self.blocks
                .iter()
                .find(|b| !b.text.trim().is_empty())
                .map(|b| b.text.clone())
                .unwrap_or_default()
        };
        (preview, (total > 0).then_some((done, total)))
    }

    pub(crate) fn block_bounds(&self, flat: usize) -> (usize, usize) {
        let (bi, _) = self.flat_to_pos(flat);
        let start = self.pos_to_flat(bi, 0);
        let len = self.blocks.get(bi).map_or(0, Block::char_len);
        (start, start + len)
    }

    pub(crate) fn word_bounds(&self, flat: usize) -> (usize, usize) {
        let (bi, ci) = self.flat_to_pos(flat);
        let Some(b) = self.blocks.get(bi) else { return (0, 0) };
        let chars: Vec<char> = b.text.chars().collect();
        if chars.is_empty() {
            let start = self.pos_to_flat(bi, 0);
            return (start, start);
        }
        let idx = ci.min(chars.len().saturating_sub(1));
        let cls = char_class(chars[idx]);
        let mut lo = idx;
        while lo > 0 && char_class(chars[lo - 1]) == cls {
            lo -= 1;
        }
        let mut hi = idx + 1;
        while hi < chars.len() && char_class(chars[hi]) == cls {
            hi += 1;
        }
        let base = self.pos_to_flat(bi, 0);
        (base + lo, base + hi)
    }

    pub(crate) fn toggle_check(&mut self, block_idx: usize) -> bool {
        let Some(b) = self.blocks.get_mut(block_idx) else { return false };
        match b.kind {
            BlockKind::Check { done } => {
                b.kind = BlockKind::Check { done: !done };
                true
            }
            _ => false,
        }
    }

    /// 1-based ordinal for `BlockKind::Numbered` blocks in the current contiguous run.
    pub(crate) fn numbered_ordinal(&self, block_idx: usize) -> usize {
        let mut count = 0usize;
        let mut i = block_idx;
        loop {
            if matches!(self.blocks.get(i).map(|b| b.kind), Some(BlockKind::Numbered)) {
                count += 1;
                if i == 0 {
                    break;
                }
                i -= 1;
            } else {
                break;
            }
        }
        count.max(1)
    }

    pub(crate) fn visible_char_count(&self) -> usize {
        self.blocks.iter().map(|b| b.text.chars().filter(|c| !c.is_whitespace()).count()).sum()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharCls {
    Word,
    Cjk,
    Space,
    Punct,
}

fn char_class(c: char) -> CharCls {
    if c.is_whitespace() {
        CharCls::Space
    } else if c.is_ascii_alphanumeric() || c == '_' {
        CharCls::Word
    } else if is_cjk(c) {
        CharCls::Cjk
    } else {
        CharCls::Punct
    }
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF
    )
}

pub(crate) fn char_byte_idx(s: &str, ch: usize) -> usize {
    if ch == 0 {
        return 0;
    }
    s.char_indices().nth(ch).map_or(s.len(), |(i, _)| i)
}

pub(crate) fn parse_block_prefix(line: &str) -> (BlockKind, &str) {
    let s = line;
    if let Some(rest) = s.strip_prefix("- [ ] ") {
        return (BlockKind::Check { done: false }, rest);
    }
    if let Some(rest) = s.strip_prefix("- [x] ").or_else(|| s.strip_prefix("- [X] ")) {
        return (BlockKind::Check { done: true }, rest);
    }
    if let Some(rest) = s.strip_prefix("- [ ]").or_else(|| s.strip_prefix("- []")) && rest.is_empty() {
        return (BlockKind::Check { done: false }, "");
    }
    if let Some(rest) = s.strip_prefix("- [x]").or_else(|| s.strip_prefix("- [X]")) && rest.is_empty() {
        return (BlockKind::Check { done: true }, "");
    }
    if let Some(rest) = s.strip_prefix("[] ").or_else(|| s.strip_prefix("[ ] ")) {
        return (BlockKind::Check { done: false }, rest);
    }
    if let Some(rest) = s.strip_prefix("[x] ").or_else(|| s.strip_prefix("[X] ")) {
        return (BlockKind::Check { done: true }, rest);
    }
    if let Some(rest) = s.strip_prefix("### ") {
        return (BlockKind::Heading(3), rest);
    }
    if let Some(rest) = s.strip_prefix("## ") {
        return (BlockKind::Heading(2), rest);
    }
    if let Some(rest) = s.strip_prefix("# ") {
        return (BlockKind::Heading(1), rest);
    }
    if let Some(rest) = s.strip_prefix("> ") {
        return (BlockKind::Quote, rest);
    }
    if let Some(rest) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
        return (BlockKind::Bullet, rest);
    }
    if let Some(dot) = s.find(". ") {
        let num = &s[..dot];
        if !num.is_empty() && num.len() <= 3 && num.bytes().all(|b| b.is_ascii_digit()) {
            return (BlockKind::Numbered, &s[dot + 2..]);
        }
    }
    (BlockKind::Paragraph, s)
}

fn has_inline_markers(raw: &str) -> bool {
    for line in raw.lines() {
        let (_, marks) = parse_inline_marks(line);
        if marks.iter().any(|&m| m != 0) {
            return true;
        }
    }
    false
}

/// Parses inline Markdown markers (`code`, `**bold**`, `__underline__`, `~~strike~~`, `==highlight==`, `*italic*`).
/// Unmatched delimiters are preserved as literal text.
pub(crate) fn parse_inline_marks(input: &str) -> (String, Vec<u8>) {
    let chars: Vec<char> = input.chars().collect();
    let mut text = String::with_capacity(input.len());
    let mut marks = Vec::with_capacity(chars.len());
    parse_span(&chars, 0, chars.len(), 0, &mut text, &mut marks);
    (text, marks)
}

fn find_closing(chars: &[char], from: usize, end: usize, delim: &[char], single_only: bool) -> Option<usize> {
    let dlen = delim.len();
    let mut i = from;
    while i + dlen <= end {
        if &chars[i..i + dlen] == delim {
            if single_only && i + 1 < end && chars[i + 1] == delim[0] {
                i += 2;
                continue;
            }
            if i > from {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn parse_span(chars: &[char], mut i: usize, end: usize, active: u8, out: &mut String, marks: &mut Vec<u8>) {
    let pairs: &[(&[char], u8, bool)] = &[
        (&['*', '*'], mark::BOLD, false),
        (&['_', '_'], mark::UNDERLINE, false),
        (&['~', '~'], mark::STRIKE, false),
        (&['=', '='], mark::HIGHLIGHT, false),
        (&['*'], mark::ITALIC, true),
    ];
    while i < end {
        if chars[i] == '`'
            && let Some(close) = find_closing(chars, i + 1, end, &['`'], false)
        {
            for &ch in &chars[i + 1..close] {
                out.push(ch);
                marks.push(active | mark::CODE);
            }
            i = close + 1;
            continue;
        }
        let mut matched = false;
        for &(delim, bit, single_only) in pairs {
            let dlen = delim.len();
            if i + dlen <= end && &chars[i..i + dlen] == delim {
                if single_only && i + 1 < end && chars[i + 1] == delim[0] {
                    continue;
                }
                if let Some(close) = find_closing(chars, i + dlen, end, delim, single_only) {
                    parse_span(chars, i + dlen, close, active | bit, out, marks);
                    i = close + dlen;
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            out.push(chars[i]);
            marks.push(active);
            i += 1;
        }
    }
}

fn serialize_inline_marks(text: &str, marks: &[u8]) -> String {
    if text.is_empty() || marks.iter().all(|&m| m == 0) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let order: &[(u8, &str)] = &[
        (mark::BOLD, "**"),
        (mark::ITALIC, "*"),
        (mark::UNDERLINE, "__"),
        (mark::STRIKE, "~~"),
        (mark::HIGHLIGHT, "=="),
        (mark::CODE, "`"),
    ];
    let mut out = String::with_capacity(text.len() + 16);
    let mut i = 0usize;
    while i < chars.len() {
        let m = marks.get(i).copied().unwrap_or(0);
        let mut j = i + 1;
        while j < chars.len() && marks.get(j).copied().unwrap_or(0) == m {
            j += 1;
        }
        for &(bit, delim) in order {
            if m & bit != 0 {
                out.push_str(delim);
            }
        }
        for &ch in &chars[i..j] {
            out.push(ch);
        }
        for &(bit, delim) in order.iter().rev() {
            if m & bit != 0 {
                out.push_str(delim);
            }
        }
        i = j;
    }
    out
}

pub(crate) fn block_char_to_utf16(text: &str, ch_idx: usize) -> u32 {
    text.chars().take(ch_idx).map(|c| c.len_utf16() as u32).sum()
}

pub(crate) fn block_utf16_to_char(text: &str, u16_pos: u32) -> usize {
    let mut acc = 0u32;
    let mut idx = 0usize;
    for ch in text.chars() {
        let len = ch.len_utf16() as u32;
        if acc + len > u16_pos {
            return idx;
        }
        acc += len;
        idx += 1;
    }
    idx
}

/// Converts per-char marks into contiguous UTF-16 `RichStyleRun` entries for DirectWrite.
/// `extra_underline` highlights an active IME composition span.
pub(crate) fn build_style_runs(
    text: &str,
    marks: &[u8],
    force_bold: bool,
    force_strike: bool,
    extra_underline: Option<(usize, usize)>,
) -> Vec<RichStyleRun> {
    let mut runs = Vec::new();
    let mut cur_u16 = 0u32;
    let mut prev: Option<(u32, u32, bool, bool, bool, bool, bool)> = None;
    for (i, ch) in text.chars().enumerate() {
        let len_u16 = ch.len_utf16() as u32;
        let m = marks.get(i).copied().unwrap_or(0);
        let bold = force_bold || (m & mark::BOLD != 0);
        let italic = m & mark::ITALIC != 0;
        let ime_u = extra_underline.is_some_and(|(lo, hi)| i >= lo && i < hi);
        let underline = ime_u || (m & mark::UNDERLINE != 0);
        let strike = force_strike || (m & mark::STRIKE != 0);
        let code = m & mark::CODE != 0;
        match prev {
            Some((s, l, pb, pi, pu, ps, pc)) if (pb, pi, pu, ps, pc) == (bold, italic, underline, strike, code) => {
                prev = Some((s, l + len_u16, pb, pi, pu, ps, pc));
            }
            Some((s, l, pb, pi, pu, ps, pc)) => {
                if pb || pi || pu || ps || pc {
                    runs.push(RichStyleRun { start_utf16: s, len_utf16: l, bold: pb, italic: pi, underline: pu, strike: ps, code: pc });
                }
                prev = Some((cur_u16, len_u16, bold, italic, underline, strike, code));
            }
            None => prev = Some((cur_u16, len_u16, bold, italic, underline, strike, code)),
        }
        cur_u16 += len_u16;
    }
    if let Some((s, l, pb, pi, pu, ps, pc)) = prev && (pb || pi || pu || ps || pc) {
        runs.push(RichStyleRun { start_utf16: s, len_utf16: l, bold: pb, italic: pi, underline: pu, strike: ps, code: pc });
    }
    runs
}

/// Returns UTF-16 `(start, len)` spans for chars matching `bit` (used for `HIGHLIGHT` and `CODE` pills).
pub(crate) fn mark_utf16_ranges(text: &str, marks: &[u8], bit: u8) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut cur_u16 = 0u32;
    let mut span_start: Option<u32> = None;
    let mut span_len = 0u32;
    for (i, ch) in text.chars().enumerate() {
        let len_u16 = ch.len_utf16() as u32;
        let on = marks.get(i).copied().unwrap_or(0) & bit != 0;
        if on {
            if span_start.is_none() {
                span_start = Some(cur_u16);
                span_len = len_u16;
            } else {
                span_len += len_u16;
            }
        } else if let Some(s) = span_start.take() {
            out.push((s, span_len));
            span_len = 0;
        }
        cur_u16 += len_u16;
    }
    if let Some(s) = span_start {
        out.push((s, span_len));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_markdown_document_round_trips_and_summarizes() {
        let raw = "## 标题\n正文 **粗体** *斜体* __下划线__ ~~删除~~ ==高亮== `code`\n- [x] 已办\n- [ ] 待办\n- 列表\n1. 第一\n2. 第二\n> 引用";
        let doc = RichDoc::parse(raw);
        assert_eq!(doc.blocks.len(), 8);
        assert_eq!(doc.blocks[0].kind, BlockKind::Heading(2));
        assert_eq!(doc.blocks[1].kind, BlockKind::Paragraph);
        assert_eq!(doc.blocks[2].kind, BlockKind::Check { done: true });
        assert_eq!(doc.blocks[3].kind, BlockKind::Check { done: false });
        assert_eq!(doc.blocks[4].kind, BlockKind::Bullet);
        assert_eq!(doc.blocks[5].kind, BlockKind::Numbered);
        assert_eq!(doc.blocks[6].kind, BlockKind::Numbered);
        assert_eq!(doc.blocks[7].kind, BlockKind::Quote);
        assert_eq!(doc.summary(), ("待办".to_string(), Some((1, 2))));
        let saved = doc.serialize();
        let reparsed = RichDoc::parse(&saved);
        assert_eq!(reparsed, doc);
    }

    #[test]
    fn plain_text_and_legacy_checklist_stay_compatible() {
        let plain = "第一行\n第二行";
        let doc = RichDoc::parse(plain);
        assert_eq!(doc.serialize(), plain);
        assert_eq!(doc.summary(), ("第一行".to_string(), None));

        let cl = "- [x] 买牛奶\n- [ ] 写周报";
        let cdoc = RichDoc::parse(cl);
        assert_eq!(cdoc.serialize(), cl);
        assert_eq!(cdoc.summary(), ("写周报".to_string(), Some((1, 2))));
    }

    #[test]
    fn unmatched_delimiters_stay_literal() {
        let (t, m) = parse_inline_marks("price * 2 and `unclosed and **open");
        assert_eq!(t, "price * 2 and `unclosed and **open");
        assert!(m.iter().all(|&b| b == 0));
    }

    #[test]
    fn flat_offsets_and_word_bounds_work_across_blocks_and_cjk() {
        let doc = RichDoc::parse("hello world\n你好世界 test");
        assert_eq!(doc.flat_to_pos(0), (0, 0));
        assert_eq!(doc.flat_to_pos(11), (0, 11));
        assert_eq!(doc.flat_to_pos(12), (1, 0));
        assert_eq!(doc.pos_to_flat(1, 4), 16);
        assert_eq!(doc.selected_plain(6, 14), "world\n你好");
        let (wl, wh) = doc.word_bounds(2);
        assert_eq!(doc.selected_plain(wl, wh), "hello");
        let (cl, ch) = doc.word_bounds(13);
        assert_eq!(doc.selected_plain(cl, ch), "你好世界");
    }

    #[test]
    fn heading_levels_parse_and_serialize_distinctly() {
        let raw = "# H1\n## H2\n### H3";
        let doc = RichDoc::parse(raw);
        assert_eq!(doc.blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(doc.blocks[1].kind, BlockKind::Heading(2));
        assert_eq!(doc.blocks[2].kind, BlockKind::Heading(3));
        assert_eq!(doc.serialize(), raw);
    }

    #[test]
    fn style_runs_and_mark_ranges_handle_surrogate_pairs() {
        let text = "a📝b";
        let marks = [mark::BOLD, mark::CODE, mark::HIGHLIGHT];
        let runs = build_style_runs(text, &marks, false, false, None);
        // HIGHLIGHT is drawn as a background pill (via mark_utf16_ranges), not a RichStyleRun.
        assert_eq!(runs.len(), 2);
        assert_eq!((runs[1].start_utf16, runs[1].len_utf16), (1, 2));
        assert_eq!(mark_utf16_ranges(text, &marks, mark::CODE), vec![(1, 2)]);
        assert_eq!(mark_utf16_ranges(text, &marks, mark::HIGHLIGHT), vec![(3, 1)]);
    }
}
