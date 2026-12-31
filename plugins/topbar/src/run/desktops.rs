//! Virtual desktop switching, Run dialog launch, and lock-key edge detection.

use super::*;

fn desktops() -> Option<(usize, usize)> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
    let key = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops");
    let get = |name: &str| -> Option<Vec<u8>> {
        let n = wide(name);
        let mut buf = vec![0u8; 1024];
        let mut len = buf.len() as u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), n.as_ptr(), RRF_RT_REG_BINARY, null_mut(), buf.as_mut_ptr().cast(), &mut len) };
        (r == 0).then(|| { buf.truncate(len as usize); buf })
    };
    index_in(&get("VirtualDesktopIDs")?, &get("CurrentVirtualDesktop")?)
}

pub(crate) fn index_in(ids: &[u8], cur: &[u8]) -> Option<(usize, usize)> {
    let i = ids.as_chunks::<16>().0.iter().position(|c| c == cur)?;
    Some((i, ids.len() / 16))
}

pub(crate) fn default_desktop_name(index: usize) -> String {
    tf!("Рабочий стол {}", "Desktop {}", ar: "سطح المكتب {}", ja: "デスクトップ {}", pt: "Área de trabalho {}", zh: "桌面 {}", es: "Escritorio {}", de: "Desktop {}", fr: "Bureau {}", tr: "Masaüstü {}", tw: "桌面 {}", ko: "데스크톱 {}", uk: "Робочий стіл {}", pl: "Pulpit {}", index + 1)
}

/// Switches to virtual desktop `target` using Win+Ctrl+Left/Right (if `with_win` is false, Win is already held by the user).
/// shortcut: relies on Windows' own virtual desktop shortcuts being enabled.
pub(super) fn switch_desktop(target: usize, with_win: bool) {
    let Some((cur, count)) = desktops() else { return };
    if target == cur || target >= count { return }
    PREV_DESKTOP.store(cur, Relaxed);
    let key = if target > cur { VK_RIGHT } else { VK_LEFT };
    let tap = |vk: u16, up: bool| key_input(vk, if up { KEYEVENTF_KEYUP } else { 0 }, 0);
    for _ in 0..cur.abs_diff(target) {
        if with_win {
            let seq = [tap(VK_LWIN, false), tap(VK_CONTROL, false), tap(key, false), tap(key, true), tap(VK_CONTROL, true), tap(0xE8, false), tap(0xE8, true), tap(VK_LWIN, true)];
            unsafe { SendInput(seq.len() as u32, seq.as_ptr(), size_of::<INPUT>() as i32) };
        } else {
            let seq = [tap(VK_CONTROL, false), tap(key, false), tap(key, true), tap(VK_CONTROL, true)];
            unsafe { SendInput(seq.len() as u32, seq.as_ptr(), size_of::<INPUT>() as i32) };
        }
    }
}

/// The Task View button's right-click menu while Explorer is the shell (#367, #294): one row per virtual desktop (the
/// current one marked, a click goes there), then a new desktop, closing this one and Task View, through Windows' own
/// shortcuts. Moving a window to another desktop is in Task View itself.
pub(crate) unsafe fn desktops_menu(x: i32) {
    if startup::standalone() { return workspaces::menu(x, None); }
    let (cur, count) = desktops().map_or((0, 1), |(c, n)| (c, n.clamp(1, 9)));
    let mut items: Vec<fly::MItem> = (0..count)
        .map(|i| fly::MItem::new(default_desktop_name(i)).on(i == cur))
        .collect();
    items.push(fly::MItem::new(t!("Новый рабочий стол", "New desktop", ar: "سطح مكتب جديد", ja: "新しいデスクトップ", pt: "Nova área de trabalho", zh: "新建桌面", es: "Nuevo escritorio", de: "Neuer Desktop", fr: "Nouveau bureau", tr: "Yeni masaüstü", tw: "新增桌面", ko: "새 데스크톱", uk: "Новий робочий стіл", pl: "Nowy pulpit")).hint("Ctrl+Win+D").sep());
    if count > 1 {
        items.push(fly::MItem::new(t!("Закрыть этот рабочий стол", "Close this desktop", ar: "إغلاق سطح المكتب هذا", ja: "このデスクトップを閉じる", pt: "Fechar esta área de trabalho", zh: "关闭此桌面", es: "Cerrar este escritorio", de: "Diesen Desktop schließen", fr: "Fermer ce bureau", tr: "Bu masaüstünü kapat", tw: "關閉此桌面", ko: "이 데스크톱 닫기", uk: "Закрити цей робочий стіл", pl: "Zamknij ten pulpit")).hint("Ctrl+Win+F4"));
    }
    items.push(fly::MItem::new(t!("Представление задач", "Task View", ar: "عرض المهام", ja: "タスク ビュー", pt: "Visão de Tarefas", zh: "任务视图", es: "Vista de tareas", de: "Aktive Anwendungen", fr: "Affichage des tâches", tr: "Görev Görünümü", tw: "工作檢視", ko: "작업 보기", uk: "Подання завдань", pl: "Widok zadań")).hint("Win+Tab").sep());
    let title = t!("Рабочие столы", "Desktops", ar: "أسطح المكتب", ja: "デスクトップ", pt: "Áreas de trabalho", zh: "桌面", es: "Escritorios", de: "Desktops", fr: "Bureaux", tr: "Masaüstleri", tw: "桌面", ko: "데스크톱", uk: "Робочі столи", pl: "Pulpity");
    let sub = t!("Колесо мыши на кнопке тоже переключает", "The mouse wheel on the button switches too", ar: "عجلة الماوس على الزر تبدّل أيضًا", ja: "ボタン上のホイールでも切り替え", pt: "A roda do mouse no botão também alterna", zh: "在按钮上滚动滚轮也可切换", es: "La rueda del ratón en el botón también cambia", de: "Auch per Mausrad auf der Schaltfläche wechseln", fr: "La molette sur le bouton change aussi de bureau", tr: "Düğme üzerinde fare tekerleği de geçiş yapar", tw: "在按鈕上捲動滾輪也可切換", ko: "버튼 위에서 마우스 휠로도 전환", uk: "Коліщатко миші на кнопці також перемикає", pl: "Kółko myszy na przycisku też przełącza");
    fly::menu(x, Some((null_mut(), "\u{E7C4}", title.to_string(), sub.to_string())), items, move |i| match i {
        i if i < count => step_desktops(i as isize - cur as isize),
        i if i == count => keys(&[VK_CONTROL, VK_LWIN, b'D' as u16]),
        i if i == count + 1 && count > 1 => keys(&[VK_CONTROL, VK_LWIN, VK_F4]),
        _ => task_view(),
    });
}

/// Only explicit button/menu commands may synthesize the system shortcut.
/// Check the hook's cached state too, in case Explorer just restarted.
pub(crate) unsafe fn task_view() {
    if system_task_view() && !find_other("Shell_TrayWnd").is_null() {
        keys(&[VK_LWIN, VK_TAB]);
    } else {
        task_picker();
    }
}

fn task_windows(buttons: &[Btn], pid: impl Fn(HWND) -> u32) -> Vec<(HWND, u32)> {
    buttons.iter().flat_map(|b| &b.wins).filter_map(|&w| {
        let owner = pid(w);
        (owner != 0).then_some((w, owner))
    }).collect()
}

/// Terminal action for both physical Win+Tab and the injected touchpad gesture.
/// Never send that chord back through the hook, even if Explorer comes back.
pub(crate) unsafe fn task_picker() {
    let wins = BTNS.with_borrow(|b| task_windows(b, |w| pid_of(w)));
    let cx = tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), TASKVIEW);
    task_page(cx, wins, 0, false);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TaskRow { Window(usize), Page(usize), Desktops, Move }

fn task_rows(total: usize, start: usize, room: i32) -> Vec<TaskRow> {
    // Reserve room for the header and both paging commands. Menu row IDs are u8.
    let size = ((room - 100) / 38 - 2).clamp(1, 16) as usize;
    let end = (start + size).min(total);
    let mut rows: Vec<_> = (start..end).map(TaskRow::Window).collect();
    if start > 0 { rows.push(TaskRow::Page(start.saturating_sub(size))); }
    if end < total { rows.push(TaskRow::Page(end)); }
    rows
}

unsafe fn task_page(cx: i32, wins: Vec<(HWND, u32)>, start: usize, moving: bool) {
    let room = (barmon::height() - bar_h()) * 100 / crate::sc(100).max(1);
    let manage = startup::standalone() && !moving;
    let mut rows = task_rows(wins.len(), start, if manage { room - 80 } else { room });
    if manage {
        rows.push(TaskRow::Desktops);
        if !wins.is_empty() { rows.push(TaskRow::Move); }
    }
    let fg = GetForegroundWindow();
    let mut icons = Vec::new();
    let mut items = Vec::new();
    for row in &rows {
        let i = match *row {
            TaskRow::Desktops => {
                items.push(fly::MItem::new(t!("Рабочие столы…", "Desktops…", zh: "管理桌面…")).sep());
                continue;
            }
            TaskRow::Move => {
                items.push(fly::MItem::new(t!("Переместить окно…", "Move window…", zh: "移动窗口…")));
                continue;
            }
            TaskRow::Window(i) => i,
            TaskRow::Page(to) => {
                let label = if to < start { t!("Назад", "Previous page", zh: "上一页") }
                    else { t!("Далее", "Next page", zh: "下一页") };
                let it = fly::MItem::new(label);
                items.push(if to < start || start == 0 { it.sep() } else { it });
                continue;
            }
        };
        let (w, owner) = wins[i];
        if pid_of(w) != owner {
            items.push(fly::MItem::head(t!("Окно закрыто", "Window closed", zh: "窗口已关闭")));
            continue;
        }
        let icon = icon_service::window(w, crate::sc(16));
        let mut title = win_title(w);
        if title.is_empty() { title = tf!("Окно {}", "Window {}", zh: "窗口 {}", i + 1); }
        items.push(fly::MItem { icon: icon.handle(), ..fly::MItem::new(title).on(w == fg) });
        icons.push(icon);
    }
    if rows.is_empty() {
        items.push(fly::MItem::head(t!("Нет открытых окон", "No open windows", zh: "没有打开的窗口")));
    }
    let sub = if startup::standalone() { format!("{} · {}", workspaces::active_name(), windows_ru(wins.len())) }
        else { windows_ru(wins.len()) };
    let title = if moving { t!("Выберите окно", "Choose a window", zh: "选择要移动的窗口").to_string() }
        else { tip_text(TASKVIEW) };
    let head = (null_mut(), "\u{E7C4}", title, sub);
    fly::widen_next_menu(80);
    fly::menu(cx, Some(head), items, move |i| {
        let _keep_icons = &icons;
        match rows.get(i) {
            Some(&TaskRow::Window(index)) => {
                let (w, owner) = wins[index];
                if pid_of(w) == owner && buttons::model::target(w).is_some() {
                    if moving { workspaces::menu(cx, Some((w, owner))); }
                    else { bring(w); }
                }
            }
            Some(&TaskRow::Page(to)) => task_page(cx, wins, to, moving),
            Some(TaskRow::Desktops) => workspaces::menu(cx, None),
            Some(TaskRow::Move) => task_page(cx, wins, 0, true),
            None => {}
        }
    });
}

/// Moves `by` virtual desktops to the right (left when negative) with Ctrl+Win+arrow, which needs Explorer.
pub(crate) unsafe fn step_desktops(by: isize) {
    if startup::standalone() { return workspaces::step(by); }
    for _ in 0..by.unsigned_abs() {
        keys(&[VK_CONTROL, VK_LWIN, if by > 0 { VK_RIGHT } else { VK_LEFT }]);
    }
}

thread_local! {
    static RUN_CBT: Cell<HHOOK> = const { Cell::new(null_mut()) };
}

unsafe fn bring_run_dialog_front(hw: HWND) {
    use windows_sys::Win32::{
        System::Threading::{AttachThreadInput, GetCurrentThreadId},
        UI::{Input::KeyboardAndMouse::{GetFocus, SetFocus}, WindowsAndMessaging::IsChild},
    };
    if SetForegroundWindow(hw) != 0 && GetForegroundWindow() == hw {
        return;
    }
    let me = GetCurrentThreadId();
    let ft = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
    let attach = ft != 0 && ft != me && AttachThreadInput(me, ft, 1) != 0;
    BringWindowToTop(hw);
    SetForegroundWindow(hw);
    let focused = GetFocus();
    if attach {
        AttachThreadInput(me, ft, 0);
    }
    if !focused.is_null() && (focused == hw || IsChild(hw, focused) != 0) {
        SetFocus(focused);
    }
}

unsafe extern "system" fn run_cbt_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetParent, HCBT_ACTIVATE};
    let hook = RUN_CBT.get();
    if code == HCBT_ACTIVATE as i32 && wp != 0 {
        let hw = wp as HWND;
        if GetParent(hw).is_null() {
            RUN_CBT.set(null_mut());
            if !hook.is_null() {
                UnhookWindowsHookEx(hook);
            }
            bring_run_dialog_front(hw);
            return CallNextHookEx(null_mut(), code, wp, lp);
        }
    }
    CallNextHookEx(hook, code, wp, lp)
}

/// The Windows "Run" box. `rundll32 shell32.dll,#61` cannot do it: ordinal 61 is RunFileDlg(hwnd, icon, dir, title,
/// prompt, flags) and rundll32 passes other arguments. Its own thread: the box runs a modal loop until closed.
fn run_dialog() {
    use windows_sys::Win32::{
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::WH_CBT,
    };
    crate::shared::spawn(|| unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        AllowSetForegroundWindow(u32::MAX);
        let hook = SetWindowsHookExW(WH_CBT, Some(run_cbt_hook), null_mut(), GetCurrentThreadId());
        RUN_CBT.set(hook);
        let sh = LoadLibraryExW(wide("shell32.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if !sh.is_null() {
            if let Some(f) = GetProcAddress(sh, 61 as *const u8) {
                type RunFileDlg = unsafe extern "system" fn(HWND, HICON, *const u16, *const u16, *const u16, u32);
                std::mem::transmute::<_, RunFileDlg>(f)(null_mut(), null_mut(), null(), null(), null(), 0);
            }
            FreeLibrary(sh);
        }
        let hook = RUN_CBT.replace(null_mut());
        if !hook.is_null() {
            UnhookWindowsHookEx(hook);
        }
        if com {
            windows::Win32::System::Com::CoUninitialize();
        }
    });
}

/// Win+R and the Start menu's "Run": opens the Windows Run dialog.
pub(crate) unsafe fn run_box() {
    run_dialog();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_picker_includes_grouped_and_secondary_windows_but_skips_pins_and_dead_handles() {
        let button = |mon, wins: &[usize]| Btn {
            mon, pin: Some(0), title: String::new(), wins: wins.iter().map(|&w| w as HWND).collect(),
        };
        let buttons = [button(0, &[]), button(0, &[11, 12]), button(7, &[13, 14])];
        let windows = task_windows(&buttons, |w| if w as usize == 13 { 0 } else { 9 });
        assert_eq!(windows, [(11 as HWND, 9), (12 as HWND, 9), (14 as HWND, 9)]);
    }

    #[test]
    fn task_picker_pages_reach_every_window_without_wrapping_menu_indices() {
        use TaskRow::{Page, Window};
        assert!(task_rows(0, 0, 720).is_empty());
        assert_eq!(task_rows(3, 1, 120), [Window(1), Page(0), Page(2)]);
        for room in [120, 480, 1080, 2160] {
            let mut start = 0;
            let mut seen = Vec::new();
            loop {
                let rows = task_rows(300, start, room);
                assert!(rows.len() <= 18);
                for &row in &rows {
                    if let Window(i) = row { seen.push(i); }
                }
                let Some(&Page(next)) = rows.last() else { break };
                if next <= start { break; }
                assert!(task_rows(300, next, room).contains(&Page(start)));
                start = next;
            }
            assert_eq!(seen, (0..300).collect::<Vec<_>>());
        }
    }
}

