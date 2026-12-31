//! Layout and keyboard traversal for the two on-demand window pickers.
//! The same integer boundaries drive the diagram and the actual work area.
use super::{Window, R};
use nativebar_ui::{Metrics, TextAlign::*, UiRole, ensure_contrast, widgets::UiCtx};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Hit {
    Close, Manage, Desk(usize), New, Card(Window), Page(usize), Zone(usize, usize),
}

#[derive(PartialEq, Eq)]
pub(super) struct Task {
    pub key: Window,
    pub all: bool,
    pub rule: bool,
}

#[derive(PartialEq, Eq)]
pub(super) struct Board {
    pub generation: u64,
    pub active: usize,
    pub names: Vec<String>,
    pub colors: Vec<usize>,
    pub tasks: Vec<Task>,
}

pub(super) struct Tile {
    pub rect: R,
    pub hit: Hit,
    pub name: String,
    pub preview: Option<R>,
    task: Option<usize>,
    color: Option<usize>,
    current: bool,
}

impl Tile {
    fn new(rect: R, hit: Hit, name: &str) -> Self {
        Self { rect, hit, name: name.into(), preview: None, task: None, current: false, color: None }
    }
}

pub(super) struct Scene {
    pub tiles: Vec<Tile>,
    pub page: usize,
    pub pages: usize,
    labels: Vec<(R, String)>,
    pub header: R,
    pub title: String,
    footer: R,
    hint: String,
}

pub(super) fn zones(work: R, index: usize) -> Vec<R> {
    let (l, t, r, b) = (work.left, work.top, work.right, work.bottom);
    let (x, y) = (l + work.w() / 2, t + work.h() / 2);
    match index {
        0..=2 => {
            let cut = l + work.w() * [5, 7, 3][index] / 10;
            vec![R::new(l, t, cut, b), R::new(cut, t, r, b)]
        }
        3 => (0..3).map(|i| R::new(l + work.w() * i / 3, t, l + work.w() * (i + 1) / 3, b)).collect(),
        4 => vec![R::new(l, t, x, b), R::new(x, t, r, y), R::new(x, y, r, b)],
        5 => vec![R::new(l, t, x, y), R::new(x, t, r, y), R::new(l, y, x, b), R::new(x, y, r, b)],
        _ => vec![],
    }
}

fn cell(r: R, cols: usize, rows: usize, n: usize, gap: i32) -> R {
    let part = |start: i32, len: i32, count: usize, i: usize| {
        let at = |k: usize| start + (len + gap) * k as i32 / count as i32;
        (at(i), at(i + 1) - gap)
    };
    let (x, x2) = part(r.left, r.w(), cols, n % cols);
    let (y, y2) = part(r.top, r.h(), rows, n / cols);
    R::new(x, y, x2, y2)
}

impl Scene {
    pub fn build(bounds: R, m: Metrics, tasks: Option<&Board>, page: usize, title: impl FnMut(Window) -> String) -> Self {
        let gap = m.gap_row;
        let inner = bounds.inset(m.pad_outer, m.pad_outer);
        let (head, body) = inner.split_top(m.ctrl_h, m.gap_section);
        let (body, footer) = body.split_top(body.h() - m.ctrl_h - gap, gap);
        let (mut header, close) = head.split_right(m.ctrl_h, gap);
        let mut tiles = Vec::new();
        if tasks.is_some() {
            let (h, manage) = header.split_right(m.px(130), gap);
            tiles.push(Tile::new(manage, Hit::Manage, t!("Workspace…", "管理工作区…")));
            header = h;
        }
        tiles.push(Tile::new(close, Hit::Close, t!("Close", "关闭")));
        let mut scene = Self { tiles, page: 0, pages: 1, labels: vec![], header, footer,
            title: String::new(), hint: String::new() };
        if let Some(board) = tasks {
            scene.board(body, m, board, page);
            scene.titles(board, |_| true, title);
        } else {
            scene.gallery(body, m);
        }
        scene
    }

    fn gallery(&mut self, body: R, m: Metrics) {
        self.title = t!("Snap layout", "分屏布局").into();
        self.hint = t!("1–6  Layout    Arrows  Zone    Enter  Apply    Esc  Cancel",
            "1–6 选择布局     方向键选择区域     Enter 应用     Esc 取消").into();
        let layouts = ["50 / 50", "70 / 30", "30 / 70", t!("Thirds", "三栏"),
            t!("Left + two", "一大两小"), t!("Quarters", "四分屏")];
        for (i, label) in layouts.into_iter().enumerate() {
            let box_rect = cell(body, 3, 2, i, m.gap_section);
            let (name, diagram) = box_rect.split_top(m.font_body + m.px(6), m.px(3));
            self.labels.push((name, format!("{}   {}", i + 1, label)));
            for (j, r) in zones(diagram, i).into_iter().enumerate() {
                let desc = tf!("{} · Zone {}", "{} · 区域 {}", label, j + 1);
                self.tiles.push(Tile::new(r.inset(m.px(2), m.px(2)), Hit::Zone(i, j), &desc));
            }
        }
    }

    fn board(&mut self, body: R, m: Metrics, board: &Board, page: usize) {
        let gap = m.gap_row;
        self.title = tf!("Task view  ·  {}", "任务视图  ·  {}", board.tasks.len());
        self.hint = if body.w() < m.px(610) {
            t!("Drag to move  ·  Right-click for more", "拖动可移动窗口  ·  右键查看更多")
        } else {
            t!("Drag to a workspace   ·   Right-click for options", "拖到工作区可移动窗口   ·   右键查看更多操作")
        }.into();
        let n = board.names.len();
        let total = n + usize::from(n < crate::workspaces::LIMIT);
        let rows = if total as i32 * m.px(95) > body.w() { 2 } else { 1 };
        let cols = total.div_ceil(rows).max(1);
        let (tabs, content) = body.split_top((m.ctrl_h + gap) * rows as i32 - gap, m.gap_section);
        for (i, name) in board.names.iter().enumerate() {
            let area = cell(tabs, cols, rows, i, gap);
            let text = if name == &crate::run::default_desktop_name(i) {
                if area.w() < m.px(115) { (i + 1).to_string() } else { name.clone() }
            } else { format!("{}  {name}", i + 1) };
            let mut tab = Tile::new(area, Hit::Desk(i), &text);
            tab.current = i == board.active;
            tab.color = board.colors.get(i).copied();
            self.tiles.push(tab);
        }
        if total > n {
            self.tiles.push(Tile::new(cell(tabs, cols, rows, n, gap), Hit::New, t!("+  New", "+  新建")));
        }
        let count = board.tasks.len();
        if count == 0 {
            self.labels.push((content, t!("No open windows here", "此工作区没有打开的窗口").into()));
            return;
        }
        let cols = (content.w() / m.px(215)).clamp(2, 4) as usize;
        let rows = (content.h() / m.px(138)).clamp(1, 3) as usize;
        let capacity = rows * cols;
        self.pages = count.div_ceil(capacity);
        self.page = page.min(self.pages - 1);
        if self.pages > 1 {
            let (hint, pager) = self.footer.split_right(m.px(152), gap);
            self.footer = hint;
            let (back, rest) = pager.split_left(m.ctrl_h, gap);
            let (label, next) = rest.split_right(m.ctrl_h, gap);
            self.labels.push((label, format!("{} / {}", self.page + 1, self.pages)));
            if self.page > 0 { self.tiles.push(Tile::new(back, Hit::Page(self.page - 1), t!("Previous page", "上一页"))); }
            if self.page + 1 < self.pages { self.tiles.push(Tile::new(next, Hit::Page(self.page + 1), t!("Next page", "下一页"))); }
        }
        let items = &board.tasks[self.page * capacity..];
        let rows = rows.min(count.div_ceil(cols));
        let cols = cols.min(count.div_ceil(rows).max(2));
        for (i, task) in items.iter().take(capacity).enumerate() {
            let r = cell(content, cols, rows, i, m.gap_section);
            let mut tile = Tile::new(r, Hit::Card(task.key), "");
            tile.task = Some(self.page * capacity + i);
            let pad = m.px(8);
            tile.preview = Some(R::new(r.left + pad, r.top + pad, r.right - pad, r.bottom - m.ctrl_h));
            self.tiles.push(tile);
        }
    }

    pub fn titles(&mut self, board: &Board, selected: impl Fn(Window) -> bool, mut title: impl FnMut(Window) -> String) -> bool {
        let mut changed = false;
        for tile in &mut self.tiles {
            let Some(i) = tile.task else { continue };
            let task = &board.tasks[i];
            if !selected(task.key) { continue; }
            let mut name = title(task.key);
            if name.trim().is_empty() { name = tf!("Window {}", "窗口 {}", i + 1); }
            if task.all { name.insert_str(0, t!("[All] ", "[全部] ")); }
            else if task.rule { name.insert_str(0, t!("[App] ", "[应用] ")); }
            if tile.name != name {
                tile.name = name;
                changed = true;
            }
        }
        changed
    }

    pub fn first(&self) -> Hit {
        self.tiles.iter().find(|t| matches!(t.hit, Hit::Card(_) | Hit::Zone(..)))
            .or_else(|| self.tiles.iter().find(|t| t.current)).map_or(Hit::Close, |t| t.hit)
    }

    pub fn tile(&self, hit: Hit) -> Option<&Tile> { self.tiles.iter().find(|t| t.hit == hit) }

    pub fn at(&self, x: i32, y: i32) -> Option<Hit> {
        self.tiles.iter().find(|t| t.rect.contains(x, y)).map(|t| t.hit)
    }

    pub fn step(&self, hit: Hit, forward: bool) -> Hit {
        let n = self.tiles.len();
        let i = self.tiles.iter().position(|t| t.hit == hit).unwrap_or_default();
        self.tiles[(i + if forward { 1 } else { n - 1 }) % n].hit
    }

    pub fn arrow(&self, hit: Hit, dx: i32, dy: i32) -> Hit {
        let Some(from) = self.tile(hit) else { return self.first() };
        // Prefer a lane crossing the selected cell, including unequal split zones.
        let score = |dest: &Tile| {
            let a = from.rect;
            let b = dest.rect;
            let x = b.left + b.right - a.left - a.right;
            let y = b.top + b.bottom - a.top - a.bottom;
            let along = x * dx + y * dy;
            if along <= 0 { return None; }
            let cross = (x * dy + y * dx).abs();
            let in_lane = if dx == 0 { b.left < a.right && b.right > a.left } else { b.top < a.bottom && b.bottom > a.top };
            Some(((!in_lane, along + cross, cross), dest.hit))
        };
        self.tiles.iter().filter_map(score).min_by_key(|x| x.0).map_or(hit, |x| x.1)
    }

    pub fn draw(&self, ctx: &mut UiCtx<'_>, focus: Hit, hover: Option<Hit>, pressed: Option<Hit>,
        mut live: impl FnMut(Window) -> bool) {
        let t = ctx.tok;
        let m = t.metrics;
        ctx.cv.fill_rect(ctx.cv.bounds(), t.bg_window);
        ctx.cv.text(&self.title, self.header, m.font_title, 650, t.ink_primary, Left, false);
        ctx.cv.text(&self.hint, self.footer, m.font_caption, 500, t.ink_secondary, Left, false);
        for (r, label) in &self.labels {
            ctx.cv.text(label, *r, m.font_body, 600, t.ink_secondary, Center, false);
        }
        for (i, tile) in self.tiles.iter().enumerate() {
            let r = tile.rect;
            let id = i as u32 + 1;
            let hit = tile.hit;
            let tab = matches!(hit, Hit::Desk(_));
            let role = if tab { UiRole::Tab } else { UiRole::Button };
            ctx.register(id, role, &tile.name, r, true, tab.then_some(tile.current));
            let selected = focus == hit;
            let zone = matches!(hit, Hit::Zone(..));
            let active = tile.current || pressed == Some(hit) || (zone && selected);
            let hot = hover == Some(hit);
            let fill = if active { t.accent_soft } else if hot { t.bg_card_hover } else { t.bg_card };
            let ring = if selected || hot { (t.focus_ring, m.focus_ring_w) }
                else if active { (t.accent, m.focus_ring_w) }
                else { (if zone { t.border_strong } else { t.border_subtle }, 1.0) };
            let radius = if zone { m.px(4) as f32 } else { m.radius_ctrl };
            ctx.cv.round_box(r, radius, Some(fill), Some(ring));
            let ink = ensure_contrast(t.ink_primary, fill, 4.6);
            let mut text = r.inset(m.px(7), 0);
            if let Some(color) = tile.color {
                let (line, rest) = text.split_left(m.px(5), m.px(5));
                let colors = [0xf38b36, 0x86a426, 0x4494ef, 0xd36eb1, 0x8451de, 0xe57f7b];
                ctx.cv.round_box(line.inset(0, m.px(8)), m.px(3) as f32, Some(colors[color % colors.len()]), None);
                text = rest;
            }
            let glyph = match hit {
                Hit::Close => Some('\u{E711}'),
                Hit::Page(p) => Some(if p < self.page { '\u{E76B}' } else { '\u{E76C}' }),
                _ => None,
            };
            if let Some(glyph) = glyph {
                ctx.cv.glyph(glyph, r, m.px(14), ink);
            } else if let Hit::Zone(_, z) = hit {
                ctx.cv.text(&(z + 1).to_string(), r, m.font_body, 600, ink, Center, false);
            } else {
                if let (Hit::Card(key), Some(preview)) = (hit, tile.preview) {
                    text.top = preview.bottom;
                    ctx.cv.round_box(preview, m.px(4) as f32, Some(t.bg_stage), None);
                    if !live(key) { ctx.cv.glyph('\u{E737}', preview, m.px(27), t.ink_secondary); }
                }
                ctx.cv.text(&tile.name, text, m.font_body, if active { 650 } else { 500 }, ink, Center, false);
            }
        }
    }
}
