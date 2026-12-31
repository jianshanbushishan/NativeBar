//! Native popup menus and the temporary workspace name editor. Never borrow
//! the model while tracking a menu or changing focus.
use super::*;

enum Command { Rename, Change(Edit) }

fn items(b: &Board, hit: Hit) -> Vec<(String, Option<Command>)> {
    let change = |name: &str, edit| (name.to_string(), Some(Command::Change(edit)));
    let mut rows = vec![];
    let n = b.names.len();
    let i = b.active;
    if i >= n { return rows; }
    match hit {
        Hit::Card(key) => {
            let Some(task) = b.tasks.iter().find(|t| t.key == key) else { return rows };
            let label = if task.all { t!("Show only here", "只在这里显示") }
                else { t!("Show on all workspaces", "在所有工作区显示") };
            rows.push(change(label, Edit::All(key)));
            let rule = if task.rule { t!("Remove app rule", "取消应用分配规则") }
                else { t!("Assign this app here", "将此应用分配到当前工作区") };
            rows.push(change(rule, if task.rule { Edit::Unassign(key) } else { Edit::Assign(key) }));
            if !task.all {
                rows.push((String::new(), None));
                for (j, name) in b.names.iter().enumerate() {
                    if i == j { continue; }
                    let title = tf!("Move to {} · {}", "移动到 {} · {}", j + 1, name.replace('&', "&&"));
                    rows.push(change(&title, Edit::Move(key, j)));
                }
                if n < workspaces::LIMIT {
                    rows.push(change(t!("Move to new workspace", "移动到新工作区"), Edit::Move(key, n)));
                }
            }
        }
        Hit::Desk(j) if j != i && j < n => {
            rows.push(change(t!("Switch to workspace", "切换到此工作区"), Edit::Go(j)));
        }
        Hit::Desk(_) | Hit::Manage => {
            rows.push((t!("Rename…\tF2", "重命名…\tF2").into(), Some(Command::Rename)));
            if i > 0 { rows.push(change(t!("Move left", "左移工作区"), Edit::Reorder(i - 1))); }
            if i + 1 < n { rows.push(change(t!("Move right", "右移工作区"), Edit::Reorder(i + 1))); }
            rows.push((String::new(), None));
            for (j, name) in [t!("Blue", "蓝色"), t!("Green", "绿色"), t!("Orange", "橙色"),
                t!("Purple", "紫色"), t!("Pink", "粉色"), t!("Teal", "青色")].iter().enumerate() {
                let mark = if b.colors.get(i) == Some(&j) { "✓  " } else { "    " };
                rows.push(change(&format!("{mark}{name}"), Edit::Color(j)));
            }
            if n > 1 {
                rows.push((String::new(), None));
                rows.push(change(t!("Close this workspace", "关闭当前工作区"), Edit::Close));
            }
        }
        _ => {}
    }
    rows
}

pub(super) unsafe fn menu(h: HWND, state: &State, hit: Hit, pt: Option<POINT>) {
    let (rows, at, active, names, generation) = {
        let s = state.borrow();
        let Some(b) = &s.board else { return };
        if s.locked() { return; }
        let Some(t) = s.scene.tile(hit) else { return };
        (items(b, hit), t.rect, b.active, b.names.clone(), b.generation)
    };
    if rows.is_empty() { return; }
    let popup = CreatePopupMenu();
    if popup.is_null() { return; }
    for (i, (text, action)) in rows.iter().enumerate() {
        let flags = if action.is_some() { MF_STRING } else { MF_SEPARATOR };
        AppendMenuW(popup, flags, i + 1, wide(text).as_ptr());
    }
    let pt = pt.unwrap_or_else(|| {
        let mut p = POINT { x: at.left, y: at.bottom };
        ClientToScreen(h, &mut p);
        p
    });
    state.borrow_mut().in_menu = true;
    let id = TrackPopupMenu(popup, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null()) as usize;
    DestroyMenu(popup);
    if OPEN.load(Relaxed) != h as isize { return; }
    {
        let mut s = state.borrow_mut();
        s.in_menu = false;
        s.resume(h);
    }
    if id == 0 { return; }
    let now = workspaces::overview();
    if active != now.active || names != now.names { refresh(); return; }
    match rows.into_iter().nth(id - 1).and_then(|r| r.1) {
        Some(Command::Rename) => rename(h, state),
        Some(Command::Change(edit)) => {
            if let Hit::Card(key) = hit && (!present(key) || !workspaces::visible_at(key, generation)) { return; }
            DestroyWindow(h);
            workspaces::perform(edit);
        }
        None => {}
    }
}

unsafe extern "system" fn editor_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, _: usize) -> LRESULT {
    if msg == WM_KEYDOWN && matches!(wp as u16, VK_ESCAPE | VK_RETURN) {
        PostMessageW(GetParent(h), END_EDIT, usize::from(wp as u16 == VK_RETURN), h as LPARAM);
        return 0;
    }
    if msg == WM_NCDESTROY { RemoveWindowSubclass(h, Some(editor_proc), id); }
    DefSubclassProc(h, msg, wp, lp)
}

pub(super) unsafe fn rename(h: HWND, state: &State) {
    let (name, area) = {
        let s = state.borrow();
        let Some(b) = &s.board else { return };
        if s.locked() { return; }
        let Some(name) = b.names.get(b.active) else { return };
        (wide(name), s.scene.header)
    };
    let edit = CreateWindowExW(WS_EX_CLIENTEDGE, wide("EDIT").as_ptr(), name.as_ptr(), WS_CHILD | WS_VISIBLE | 0x80,
        area.left, area.top, area.w(), area.h(), h, null_mut(), GetModuleHandleW(null()), null());
    if edit.is_null() { return; }
    if SetWindowSubclass(edit, Some(editor_proc), 1, 0) == 0 { DestroyWindow(edit); return; }
    state.borrow_mut().editor = edit;
    SendMessageW(edit, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as usize, 1);
    SendMessageW(edit, 0x00C5, 64, 0); // EM_SETLIMITTEXT
    SendMessageW(edit, 0x00B1, 0, -1);
    SetFocus(edit);
}

pub(super) unsafe fn finish(h: HWND, state: &State, save: bool, edit: HWND) {
    let active = {
        let mut s = state.borrow_mut();
        if edit.is_null() || s.editor != edit { return; }
        s.editor = null_mut();
        s.resume(h);
        s.board.as_ref().map(|b| b.active)
    };
    let mut buf = [0; 65];
    let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
    DestroyWindow(edit);
    if save && Some(workspaces::active_index()) == active && let Ok(name) = String::from_utf16(&buf[..n]) {
        workspaces::perform(Edit::Rename(name.trim().chars().take(32).collect()));
        refresh();
    }
    if GetForegroundWindow() == h { SetFocus(h); }
    InvalidateRect(h, null(), 0);
}
