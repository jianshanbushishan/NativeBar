//! Selection, keyboard, label editor and snapshot-based context commands.
use super::*;
type State = RefCell<Desktop>;

pub(super) struct Pointer {
    start: POINT,
    end: POINT,
    from: Option<usize>,
    moved: bool,
    base: BTreeSet<usize>,
    collapse: bool,
}

impl Pointer {
    pub(super) fn rubber_band(&self) -> Option<RECT> {
        let (a, b) = (self.start, self.end);
        (self.moved && self.from.is_none()).then_some(RECT {
            left: a.x.min(b.x), right: a.x.max(b.x), top: a.y.min(b.y), bottom: a.y.max(b.y),
        })
    }
}

fn held(vk: u16) -> bool { unsafe { GetKeyState(vk as i32) < 0 } }

unsafe fn submit(hwnd: HWND, state: &State, op: Op, paths: Vec<PathBuf>) {
    if state.borrow().closing { return; }
    let source = if matches!(op, Op::Rename(_)) { paths.first().cloned() } else { None };
    if !files::submit(hwnd, op, paths) {
        state.borrow_mut().message(hwnd, t!("Could not start the file operation. Try again shortly.",
            "暂时无法执行文件操作，请稍后重试。").into());
    } else if let Some(source) = source {
        state.borrow_mut().layout.begin_rename(&source);
    }
}

fn range(map: &[Option<usize>], a: usize, b: usize) -> impl Iterator<Item = usize> + '_ {
    (a.min(b)..=a.max(b)).filter(|&i| map.get(i).is_some_and(Option::is_some))
}

fn next(map: &[Option<usize>], target: usize, forward: bool) -> Option<usize> {
    let at = target.min(map.len().checked_sub(1)?);
    let up = || (0..=at).rev().find(|&i| map[i].is_some());
    let down = || (at..map.len()).find(|&i| map[i].is_some());
    if forward { down().or_else(up) } else { up().or_else(down) }
}

impl Desktop {
    fn refresh(&mut self, hwnd: HWND) {
        self.wallpaper.refresh(hwnd);
        self.images.clear();
        // Ignore in-flight results for the old cache, even if the scan is slow.
        self.generation = self.catalog.images(Vec::new());
        self.catalog.refresh();
    }

    pub(super) fn hit(&self, pt: POINT) -> Option<usize> {
        self.slots.iter().position(|s| s.contains(pt)).map(|i| self.first + i)
    }

    unsafe fn invalidate_slot(&self, hwnd: HWND, index: usize) {
        if let Some(slot) = self.slots.get(index.wrapping_sub(self.first)) {
            let mut rect = slot.rect;
            InflateRect(&mut rect, 1, 1); // include the label shadow
            InvalidateRect(hwnd, &rect, 0);
        }
    }

    pub(super) unsafe fn set_drop(&mut self, hwnd: HWND, at: Option<usize>) {
        if self.drop_at == at { return; }
        for i in [self.drop_at, at].into_iter().flatten() { self.invalidate_slot(hwnd, i); }
        self.drop_at = at;
    }

    unsafe fn select(&mut self, hwnd: HWND, hit: Option<usize>, ctrl: bool, shift: bool) {
        let previous = (!ctrl).then(|| std::mem::take(&mut self.selected));
        self.cursor = hit;
        if let Some(i) = hit {
            if shift {
                self.selected.extend(range(&self.map, *self.anchor.get_or_insert(i), i));
            } else {
                self.anchor = Some(i);
                if !self.selected.insert(i) && ctrl { self.selected.remove(&i); }
            }
            if page_first(i, self.map.len(), self.slots.len()) != self.first {
                return self.reload(hwnd);
            }
        } else if !ctrl { self.anchor = None; }
        if let Some(before) = previous {
            for &i in before.symmetric_difference(&self.selected) { self.invalidate_slot(hwnd, i); }
        } else if shift {
            InvalidateRect(hwnd, null(), 0);
        } else if let Some(i) = hit {
            self.invalidate_slot(hwnd, i);
        }
    }

    pub(super) unsafe fn reposition(&mut self, hwnd: HWND, from: usize, to: usize) -> bool {
        let selected: Vec<_> = self.selected.iter().copied().collect();
        if !self.layout.move_icons(&self.entries, &self.slots, &self.map, &selected, from, to) { return false; }
        self.arrange(hwnd, None);
        true
    }

    unsafe fn preference(&mut self, hwnd: HWND, command: u32) {
        let p = &mut self.layout.prefs;
        match command {
            20..=22 => p.size = (command - 20) as u8,
            23 => p.auto = !p.auto,
            24 => p.visible = !p.visible,
            25..=27 => {
                let on = &mut p.system[(command - 25) as usize];
                *on = !*on;
            }
            _ => return,
        }
        self.layout.save();
        if command <= 22 { self.request_layout(hwnd, false); }
        else { self.arrange(hwnd, None); }
    }
}

pub(super) unsafe fn mouse(hwnd: HWND, state: &State, msg: u32, pt: POINT) {
    if msg == WM_CAPTURECHANGED {
        let mut d = state.borrow_mut();
        if d.pointer.take().is_some() {
            d.drop_at = None;
            InvalidateRect(hwnd, null(), 0);
        }
        return;
    }
    if msg == WM_MOUSEMOVE || msg == WM_LBUTTONUP {
        let mut d = state.borrow_mut();
        let Some(mut p) = d.pointer.take() else {
            drop(d);
            if msg == WM_LBUTTONUP && GetCapture() == hwnd { ReleaseCapture(); }
            return;
        };
        let old = p.rubber_band();
        p.end = pt;
        p.moved |= (pt.x - p.start.x).abs() >= GetSystemMetrics(SM_CXDRAG).max(4)
            || (pt.y - p.start.y).abs() >= GetSystemMetrics(SM_CYDRAG).max(4);
        if !p.moved && msg == WM_MOUSEMOVE { d.pointer = Some(p); return; }
        if let Some(from) = p.from {
            if p.moved && d.selected.contains(&from) {
                if d.ole && msg == WM_MOUSEMOVE && d.selected.iter().all(|&i| d.entry(i).is_some_and(|e| !e.system)) {
                    let paths = d.paths();
                    d.drag = Some(from);
                    drop(d);
                    ReleaseCapture();
                    drag::begin(hwnd, &paths);
                    let mut d = state.borrow_mut();
                    d.drag = None;
                    d.set_drop(hwnd, None);
                    return;
                }
                let at = d.hit(pt);
                if msg == WM_LBUTTONUP {
                    d.set_drop(hwnd, None);
                    if let Some(to) = at { d.reposition(hwnd, from, to); }
                } else { d.set_drop(hwnd, at); }
            } else if p.collapse && msg == WM_LBUTTONUP { d.select(hwnd, Some(from), false, false); }
        } else if let Some(rect) = p.rubber_band() {
            let mut ids = p.base.clone();
            for (i, slot) in d.slots.iter().enumerate() {
                let r = slot.rect;
                if r.left < rect.right && r.right > rect.left && r.top < rect.bottom && r.bottom > rect.top
                    && d.entry(d.first + i).is_some() { ids.insert(d.first + i); }
            }
            for &i in d.selected.symmetric_difference(&ids) {
                if let Some(s) = d.slots.get(i.wrapping_sub(d.first)) { InvalidateRect(hwnd, &s.rect, 0); }
            }
            if let Some(old) = old { InvalidateRect(hwnd, &old, 0); }
            InvalidateRect(hwnd, &rect, 0);
            d.cursor = ids.last().copied();
            d.anchor = ids.first().copied();
            d.selected = ids;
        }
        if msg == WM_MOUSEMOVE { d.pointer = Some(p); }
        else { d.set_drop(hwnd, None); drop(d); ReleaseCapture(); }
        return;
    }
    end_edit(hwnd, state, false);
    SetFocus(hwnd);
    let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
    let mut d = state.borrow_mut();
    let hit = d.hit(pt).filter(|&i| d.entry(i).is_some());
    if msg == WM_LBUTTONDBLCLK {
        if let Some(e) = hit.and_then(|i| d.entry(i)) { Action::Open(e.path.clone()).submit(); }
        else { d.preference(hwnd, 24); }
        return;
    }
    let collapse = !ctrl && !shift && hit.is_some_and(|i| d.selected.contains(&i));
    if msg == WM_RBUTTONDOWN {
        if !hit.is_some_and(|i| d.selected.contains(&i)) { d.select(hwnd, hit, false, false); }
        else { d.cursor = hit; }
        return;
    }
    if !collapse { d.select(hwnd, hit, ctrl, shift); }
    else { d.cursor = hit; }
    let base = if hit.is_none() && ctrl { d.selected.clone() } else { BTreeSet::new() };
    d.pointer = Some(Pointer { start: pt, end: pt, from: hit, moved: false, base, collapse });
    drop(d);
    SetCapture(hwnd);
}

pub(super) unsafe fn wheel(hwnd: HWND, state: &State, delta: i16) {
    if held(VK_CONTROL) {
        let mut d = state.borrow_mut();
        let size = d.layout.prefs.size.saturating_add_signed(delta.signum() as i8).min(2);
        if size != d.layout.prefs.size { d.preference(hwnd, 20 + u32::from(size)); }
    } else if state.borrow().map.len() > state.borrow().slots.len() {
        key(hwnd, state, if delta > 0 { VK_PRIOR } else { VK_NEXT }, false);
    }
}

pub(super) unsafe fn key(hwnd: HWND, state: &State, key: u16, repeat: bool) {
    let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
    let mut d = state.borrow_mut();
    let i = d.cursor.unwrap_or(d.first);
    let rows = d.slots.get(i.saturating_sub(d.first)).map_or(1, |s| s.rows);
    if matches!(key, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_HOME | VK_END | VK_NEXT | VK_PRIOR) {
        let forward = matches!(key, VK_DOWN | VK_RIGHT | VK_HOME | VK_NEXT);
        let step = match key {
            VK_PRIOR | VK_NEXT => d.slots.len(),
            _ if d.cursor.is_none() => 0,
            VK_LEFT | VK_RIGHT => rows,
            _ => 1,
        };
        let target = match key {
            VK_HOME => 0, VK_END => d.map.len(),
            _ if forward => i.saturating_add(step),
            _ => i.saturating_sub(step),
        };
        let hit = next(&d.map, target, forward);
        d.select(hwnd, hit, ctrl && shift, shift);
        return;
    }
    if repeat { return; }
    let op = match key {
        VK_ESCAPE => {
            if d.pointer.take().is_some() { InvalidateRect(hwnd, null(), 0); }
            d.set_drop(hwnd, None);
            d.select(hwnd, None, false, false);
            drop(d);
            ReleaseCapture();
            return;
        }
        VK_F5 => { d.refresh(hwnd); return; }
        VK_RETURN => {
            if let Some(e) = d.cursor.filter(|i| d.selected.contains(i)).and_then(|i| d.entry(i)) {
                Action::Open(e.path.clone()).submit();
            }
            return;
        }
        VK_A if ctrl => {
            d.selected = range(&d.map, 0, d.map.len()).collect();
            d.cursor = d.selected.range(d.first..).next().copied().or_else(|| d.selected.first().copied());
            d.anchor = d.cursor;
            InvalidateRect(hwnd, null(), 0);
            return;
        }
        VK_F2 => { drop(d); begin_edit(hwnd, state); return; }
        VK_DELETE if !shift => Op::Recycle,
        VK_C if ctrl => Op::Copy,
        VK_X if ctrl => Op::Cut,
        VK_V if ctrl => Op::Paste,
        VK_N if ctrl && shift => Op::NewFolder,
        _ => return,
    };
    let paths = if matches!(op, Op::Paste | Op::NewFolder) { Vec::new() } else {
        let paths = d.paths();
        if paths.is_empty() { return; }
        paths
    };
    drop(d);
    submit(hwnd, state, op, paths);
}

unsafe fn begin_edit(hwnd: HWND, state: &State) {
    let (path, label, slot) = {
        let d = state.borrow();
        if d.selected.len() != 1 || d.editor.is_some() { return; }
        let i = *d.selected.first().unwrap();
        let Some(e) = d.entry(i).filter(|e| !e.system) else { return };
        let Some(slot) = d.slots.get(i.wrapping_sub(d.first)) else { return };
        (e.file(), e.label.clone(), *slot)
    };
    let r = slot.rect;
    let edit = CreateWindowExW(WS_EX_CLIENTEDGE, wide("EDIT").as_ptr(), label.as_ptr(),
        WS_CHILD | WS_VISIBLE | 0x80, r.left, r.top + slot.icon_px() + 3, r.right - r.left,
        scaled(25, slot.dpi), hwnd, null_mut(), GetModuleHandleW(null()), null());
    if edit.is_null() { return; }
    state.borrow_mut().editor = Some((edit, path));
    SendMessageW(edit, 0x00C5, 255, 0); // EM_SETLIMITTEXT
    SendMessageW(edit, 0x00B1, 0, -1); // EM_SETSEL
    SetFocus(edit);
}

// A catalog refresh may remove the item while its label is being edited.
// An untouched label is not necessarily the real filename (hidden .LNK
// suffixes and display replacements for unpaired UTF-16 surrogates).
fn edited_name(entry: Option<&Entry>, source: &std::path::Path, text: &[u16]) -> Option<String> {
    let e = entry?;
    if e.system || e.file() != source || text.is_empty() || e.label.strip_suffix(&[0])? == text { return None; }
    String::from_utf16(text).ok()
}

pub(super) unsafe fn end_edit(hwnd: HWND, state: &State, commit: bool) {
    let editor = state.borrow_mut().editor.take();
    let Some((edit, path)) = editor else { return };
    let mut buf = [0; 256];
    let n = GetWindowTextW(edit, buf.as_mut_ptr(), 256) as usize;
    DestroyWindow(edit);
    if !commit { return; }
    let name = {
        let d = state.borrow();
        if d.selected.len() != 1 { return; }
        edited_name(d.selected.first().and_then(|&i| d.entry(i)), &path, &buf[..n])
    };
    if let Some(name) = name {
        submit(hwnd, state, Op::Rename(name), vec![path]);
    }
}

pub(super) unsafe fn editor_key(hwnd: HWND, state: &State, msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || !matches!(msg.wParam as u16, VK_RETURN | VK_ESCAPE)
        || !state.borrow().editor.as_ref().is_some_and(|(h, _)| *h == msg.hwnd) { return false; }
    end_edit(hwnd, state, msg.wParam as u16 == VK_RETURN);
    SetFocus(hwnd);
    true
}


pub(super) unsafe fn menu(hwnd: HWND, state: &State, mut pt: POINT) {
    let menu = CreatePopupMenu();
    if menu.is_null() { return; }
    let add = |id, title: &str, checked| {
        AppendMenuW(menu, if checked { MF_CHECKED } else { MF_STRING }, id, wide(title).as_ptr());
    };
    let sep = || { AppendMenuW(menu, MF_SEPARATOR, 0, null()); };
    let d = state.borrow();
    if pt.x == -1 && pt.y == -1 {
        pt = d.cursor.and_then(|i| d.slots.get(i.wrapping_sub(d.first))).or_else(|| d.slots.first())
            .map_or(POINT { x: 0, y: 0 }, |s| POINT { x: s.rect.left, y: s.rect.bottom });
        ClientToScreen(hwnd, &mut pt);
    }
    let paths = d.paths();
    let item = d.cursor.filter(|i| d.selected.contains(i)).or_else(|| d.selected.first().copied()).and_then(|i| d.entry(i));
    let path = item.map(|e| e.path.clone());
    let target = path.as_deref().and_then(reveal_target);
    if let Some(e) = item {
        if d.selected.len() == 1 {
            add(1, t!("Open", "打开"), false);
            if e.folder && target.is_some() {
                add(11, t!("Open in new window", "在新窗口中打开"), false);
                if !e.system { add(12, t!("Open in Terminal", "在终端中打开"), false); }
            }
            if !e.system && target.is_some() { add(10, t!("Open file location", "打开文件所在位置"), false); }
        }
        if !paths.is_empty() {
            if d.selected.len() == 1 { sep(); }
            add(13, t!("Cut\tCtrl+X", "剪切\tCtrl+X"), false);
            add(14, t!("Copy\tCtrl+C", "复制\tCtrl+C"), false);
            add(2, t!("Copy as path", "复制文件路径"), false);
            if d.selected.len() == 1 { add(15, t!("Rename\tF2", "重命名\tF2"), false); }
            add(16, t!("Move to Recycle Bin\tDelete", "移入回收站\tDelete"), false);
            if d.selected.len() == 1 { sep(); add(3, t!("Properties", "属性"), false); }
        }
    } else {
        add(17, t!("New folder\tCtrl+Shift+N", "新建文件夹\tCtrl+Shift+N"), false);
        add(18, t!("New text document", "新建文本文档"), false);
        add(19, t!("Paste\tCtrl+V", "粘贴\tCtrl+V"), false);
        add(4, t!("Refresh\tF5", "刷新\tF5"), false);
        let p = d.layout.prefs;
        let view = CreatePopupMenu();
        if !view.is_null() {
            let labels = [t!("Small icons", "小图标"), t!("Medium icons", "中图标"), t!("Large icons", "大图标"),
                t!("Auto arrange icons", "自动排列图标"), t!("Show desktop icons", "显示桌面图标"),
                t!("This PC", "此电脑"), t!("Recycle Bin", "回收站"), t!("Personal folder", "个人文件夹")];
            let checks = [p.size == 0, p.size == 1, p.size == 2, p.auto, p.visible, p.system[0], p.system[1], p.system[2]];
            for (i, name) in labels.iter().enumerate() {
                if matches!(i, 3 | 5) { AppendMenuW(view, MF_SEPARATOR, 0, null()); }
                AppendMenuW(view, if checks[i] { MF_CHECKED } else { MF_STRING }, 20 + i, wide(name).as_ptr());
            }
            if AppendMenuW(menu, MF_POPUP, view as usize, wide(t!("View", "查看")).as_ptr()) == 0 { DestroyMenu(view); }
        }
        sep();
        add(5, t!("Open Desktop folder", "打开桌面文件夹"), false);
        add(6, t!("This PC", "此电脑"), false);
        add(7, t!("Recycle Bin", "回收站"), false);
        sep();
        add(8, t!("Display settings", "显示设置"), false);
        add(9, t!("Personalize", "个性化"), false);
    }
    drop(d);
    let command = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null()) as u32;
    DestroyMenu(menu);
    if IsWindow(hwnd) == 0 || state.borrow().closing { return; }
    match command {
        1 => if let Some(p) = path { Action::Open(p).submit(); },
        2 => {
            let text = paths.iter().map(|p| format!("\"{}\"", p.display())).collect::<Vec<_>>().join("\r\n");
            shared::set_clip_text(hwnd, &text);
        }
        3 => if let Some(p) = path { Action::Properties(p).submit(); },
        4 => state.borrow_mut().refresh(hwnd),
        5 => Action::Open(wide("shell:Desktop")).submit(),
        6 => Action::Open(wide("shell:ThisPCFolder")).submit(),
        7 => Action::Open(wide("shell:RecycleBinFolder")).submit(),
        8 => crate::activate::open(&wide("ms-settings:display")),
        9 => crate::activate::open(&wide("ms-settings:personalization")),
        10 => if let Some(p) = target { crate::file_browser::reveal(&p); },
        11 => if let Some(p) = target { Action::NewWindow(p).submit(); },
        12 => if let Some(p) = paths.into_iter().next() { Action::Terminal(p).submit(); },
        15 if state.borrow().paths() == paths => begin_edit(hwnd, state),
        13 | 14 | 16..=19 => {
            let op = match command { 13 => Op::Cut, 14 => Op::Copy, 16 => Op::Recycle,
                17 => Op::NewFolder, 18 => Op::NewText, _ => Op::Paste };
            submit(hwnd, state, op, paths);
        }
        20..=27 => state.borrow_mut().preference(hwnd, command),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_label_or_replaced_selection_never_renames_an_item() {
        let path = r"C:\Desktop\work.lnk.LNK";
        let item = Entry::new(wide(path), wide("work.lnk"), false, false, 0);
        let original = item.file();
        let name = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        assert_eq!(edited_name(Some(&item), &original, &name("work.lnk")), None);
        assert_eq!(edited_name(None, &original, &name("renamed")), None);
        assert_eq!(edited_name(Some(&item), &original.with_file_name("other"), &name("renamed")), None);
        assert_eq!(edited_name(Some(&item), &original, &name("renamed")).as_deref(), Some("renamed"));
    }

    #[test]
    fn sparse_selection_never_treats_empty_or_off_grid_cells_as_files() {
        let map = [None, Some(0), None, Some(1), None, Some(2)];
        assert_eq!(range(&map, 6, 1).collect::<Vec<_>>(), [1, 3, 5]);
        assert_eq!(next(&map, 2, true), Some(3));
        assert_eq!(next(&map, 2, false), Some(1));
        assert_eq!(next(&map, usize::MAX, false), Some(5));
        assert_eq!(next(&[], 0, true), None);
        assert_eq!(next(&[None], 0, true), None);
    }
}
