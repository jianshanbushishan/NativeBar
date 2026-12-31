//! Pure-Rust declarative layout primitives (`RectI`, `FlexRow`, `FlexCol`, `GridSlots`, `ScrollViewport`).
//! Zero Win32 calls — deterministic geometry testable without an active desktop window.

use windows_sys::Win32::Foundation::RECT;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RectI {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectI {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    pub const fn from_xywh(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + if w > 0 { w } else { 0 },
            bottom: y + if h > 0 { h } else { 0 },
        }
    }

    pub const fn w(self) -> i32 {
        let d = self.right - self.left;
        if d > 0 { d } else { 0 }
    }

    pub const fn h(self) -> i32 {
        let d = self.bottom - self.top;
        if d > 0 { d } else { 0 }
    }

    pub const fn is_empty(self) -> bool {
        self.w() <= 0 || self.h() <= 0
    }

    pub const fn inset(self, dx: i32, dy: i32) -> Self {
        let l = self.left + dx;
        let t = self.top + dy;
        let r = self.right - dx;
        let b = self.bottom - dy;
        Self {
            left: l,
            top: t,
            right: if r > l { r } else { l },
            bottom: if b > t { b } else { t },
        }
    }

    pub const fn translate(self, dx: i32, dy: i32) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right + dx,
            bottom: self.bottom + dy,
        }
    }

    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub const fn intersects(self, other: Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.left < other.right
            && self.right > other.left
            && self.top < other.bottom
            && self.bottom > other.top
    }

    pub const fn intersect(self, other: Self) -> Self {
        let l = if self.left > other.left { self.left } else { other.left };
        let t = if self.top > other.top { self.top } else { other.top };
        let r = if self.right < other.right { self.right } else { other.right };
        let b = if self.bottom < other.bottom { self.bottom } else { other.bottom };
        Self {
            left: l,
            top: t,
            right: if r > l { r } else { l },
            bottom: if b > t { b } else { t },
        }
    }

    pub const fn split_left(self, left_w: i32, gap: i32) -> (Self, Self) {
        let cut = self.left + left_w;
        let l = Self::new(self.left, self.top, if cut < self.right { cut } else { self.right }, self.bottom);
        let r_start = cut + gap;
        let r = Self::new(if r_start < self.right { r_start } else { self.right }, self.top, self.right, self.bottom);
        (l, r)
    }

    pub const fn split_right(self, right_w: i32, gap: i32) -> (Self, Self) {
        let cut = self.right - right_w;
        let r = Self::new(if cut > self.left { cut } else { self.left }, self.top, self.right, self.bottom);
        let l_end = cut - gap;
        let l = Self::new(self.left, self.top, if l_end > self.left { l_end } else { self.left }, self.bottom);
        (l, r)
    }

    pub const fn split_top(self, top_h: i32, gap: i32) -> (Self, Self) {
        let cut = self.top + top_h;
        let t = Self::new(self.left, self.top, self.right, if cut < self.bottom { cut } else { self.bottom });
        let b_start = cut + gap;
        let b = Self::new(self.left, if b_start < self.bottom { b_start } else { self.bottom }, self.right, self.bottom);
        (t, b)
    }

    pub const fn to_win32(self) -> RECT {
        RECT { left: self.left, top: self.top, right: self.right, bottom: self.bottom }
    }
}

/// Vertical stack cursor laying out full-width cards and rows without manual pixel accumulation errors.
#[derive(Clone, Copy, Debug)]
pub struct FlexCol {
    bounds: RectI,
    cursor_y: i32,
    gap: i32,
}

impl FlexCol {
    pub const fn new(bounds: RectI, gap: i32) -> Self {
        Self { bounds, cursor_y: bounds.top, gap }
    }

    pub fn next(&mut self, height: i32) -> RectI {
        let top = self.cursor_y;
        let bottom = top + height.max(0);
        self.cursor_y = bottom + self.gap;
        RectI::new(self.bounds.left, top, self.bounds.right, bottom)
    }

    pub fn skip(&mut self, extra_px: i32) {
        self.cursor_y += extra_px;
    }

    pub const fn total_height(&self) -> i32 {
        let used = self.cursor_y - self.bounds.top;
        if used > self.gap { used - self.gap } else { 0 }
    }
}

/// Horizontal row cursor supporting leading and trailing allocations with guaranteed non-overlap.
#[derive(Clone, Copy, Debug)]
pub struct FlexRow {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
    gap: i32,
}

impl FlexRow {
    pub const fn new(bounds: RectI, gap: i32) -> Self {
        Self {
            left: bounds.left,
            right: bounds.right,
            top: bounds.top,
            bottom: bounds.bottom,
            gap,
        }
    }

    pub fn take_left(&mut self, w: i32) -> RectI {
        let end = (self.left + w.max(0)).min(self.right);
        let r = RectI::new(self.left, self.top, end, self.bottom);
        self.left = (end + self.gap).min(self.right);
        r
    }

    pub fn take_right(&mut self, w: i32) -> RectI {
        let start = (self.right - w.max(0)).max(self.left);
        let r = RectI::new(start, self.top, self.right, self.bottom);
        self.right = (start - self.gap).max(self.left);
        r
    }

    pub const fn remaining(&self) -> RectI {
        RectI::new(self.left, self.top, self.right, self.bottom)
    }
}

/// Computes `count` non-overlapping grid cells arranged in `cols` equal-width columns.
pub fn grid_cells(bounds: RectI, cols: usize, row_h: i32, gap_x: i32, gap_y: i32, count: usize) -> Vec<RectI> {
    let cols = cols.max(1);
    let total_gap = gap_x * (cols as i32 - 1);
    let cell_w = ((bounds.w() - total_gap).max(cols as i32)) / cols as i32;
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        let col = (idx % cols) as i32;
        let row = (idx / cols) as i32;
        let l = bounds.left + col * (cell_w + gap_x);
        let r = if col as usize + 1 == cols { bounds.right.max(l) } else { l + cell_w };
        let t = bounds.top + row * (row_h + gap_y);
        out.push(RectI::new(l, t, r, t + row_h));
    }
    out
}

pub fn grid_total_height(cols: usize, row_h: i32, gap_y: i32, count: usize) -> i32 {
    if count == 0 {
        return 0;
    }
    let rows = count.div_ceil(cols.max(1)) as i32;
    rows * row_h + (rows - 1).max(0) * gap_y
}

/// Clamped scroll state helper ensuring keyboard-focused items stay fully visible.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollViewport {
    pub offset: i32,
    pub content_h: i32,
    pub view_h: i32,
}

impl ScrollViewport {
    /// Preserve the logical scroll position across WM_DPICHANGED. The next
    /// layout measures both heights again and clamps against the new extent.
    pub fn rescale(&mut self, from: f32, to: f32) {
        if from == to || from <= 0.0 || to <= 0.0 { return; }
        let scale = |v: i32| (v as f64 * to as f64 / from as f64).round() as i32;
        self.offset = scale(self.offset);
        self.content_h = scale(self.content_h);
        self.view_h = scale(self.view_h);
    }

    pub fn max_offset(self) -> i32 {
        (self.content_h - self.view_h).max(0)
    }

    pub fn clamp(&mut self) {
        self.offset = self.offset.clamp(0, self.max_offset());
    }

    pub fn scroll_by(&mut self, delta_px: i32) {
        self.offset = (self.offset + delta_px).clamp(0, self.max_offset());
    }

    pub fn ensure_visible(&mut self, item_top: i32, item_bottom: i32, margin: i32) {
        if item_top - margin < self.offset {
            self.offset = (item_top - margin).max(0);
        } else if item_bottom + margin > self.offset + self.view_h {
            self.offset = (item_bottom + margin - self.view_h).min(self.max_offset());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flex_row_and_grid_cells_never_overlap() {
        let box_r = RectI::from_xywh(10, 20, 400, 40);
        let mut row = FlexRow::new(box_r, 8);
        let a = row.take_left(80);
        let c = row.take_right(100);
        let b = row.remaining();
        assert!(!a.intersects(b) && !b.intersects(c) && !a.intersects(c));

        let cells = grid_cells(RectI::from_xywh(0, 0, 500, 300), 3, 64, 10, 10, 7);
        assert_eq!(cells.len(), 7);
        for i in 0..cells.len() {
            for j in (i + 1)..cells.len() {
                assert!(!cells[i].intersects(cells[j]), "cell {i} overlapped {j}");
            }
        }
    }

    #[test]
    fn changing_monitors_preserves_logical_scroll_and_clamps_after_layout() {
        let mut view = ScrollViewport { offset: 64, content_h: 1000, view_h: 600 };
        let mut old = 1.0;
        for scale in [1.25, 1.5, 2.0, 1.0] {
            view.rescale(old, scale);
            assert_eq!(view.offset, (64.0 * scale) as i32);
            assert_eq!(view.max_offset(), (400.0 * scale) as i32);
            old = scale;
        }
        view.content_h = 625;
        view.clamp();
        assert_eq!(view.offset, 25);
    }

    #[test]
    fn scroll_viewport_clamps_and_reveals_target() {
        let mut sv = ScrollViewport { offset: 0, content_h: 900, view_h: 300 };
        sv.ensure_visible(420, 470, 12);
        assert_eq!(sv.offset, 182);
        sv.scroll_by(9999);
        assert_eq!(sv.offset, 600);
    }
}
