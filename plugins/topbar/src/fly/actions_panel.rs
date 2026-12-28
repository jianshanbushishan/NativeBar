//! topbar flyouts: calendar, notification, network, Start, and power actions.

use super::*;

/// Hands off foreground permission, destroys the Start flyout immediately (no fading `WS_EX_TOPMOST` ghost
/// whose delayed `DestroyWindow` shifts focus and dismisses overlays like Xbox Game Bar, #3194), then opens `path`.
pub(in crate::fly) unsafe fn launch_from_start(path: &[u16]) {
    launch_after_dismiss(|| { AllowSetForegroundWindow(u32::MAX); }, close_now, || open(path));
}

pub(super) fn launch_after_dismiss(allow_fg: impl FnOnce(), dismiss: impl FnOnce(), launch: impl FnOnce()) {
    allow_fg();
    dismiss();
    launch();
}

pub(super) fn needs_start_power_confirm(confirm_on: bool, mac: bool, armed: i32, p: u8) -> bool {
    if !confirm_on {
        return false;
    }
    if mac {
        matches!(p, 2 | 3 | 5) && armed != p as i32
    } else {
        true
    }
}

pub(super) unsafe fn run_panel_act(a: Act, rect: RECT, x: i32) {
    match a {
        Act::CalPrev | Act::CalNext => {
            let (mut y, mut m) = CAL.get();
            m += if a == Act::CalNext { 1 } else { -1 };
            (y, m) = if m < 1 { (y - 1, 12) } else if m > 12 { (y + 1, 1) } else { (y, m) };
            CAL.set((y, m));
        }
        Act::Note(id) => crate::notif::dismiss(id),
        Act::NoteOpen(id) => {
            crate::notif::mark_seen(id);
            if READING.get() == Some(id) {
                READING.set(None);
            } else if crate::notif::activate(id) {
                crate::notif::dismiss(id);
                close();
            } else {
                reset_note_scroll();
                READING.set(Some(id));
            }
        }
        Act::NoteClear => crate::notif::clear(),
        Act::NoteCollapse => cal_todo_input::toggle_notif_collapsed(),
        Act::NoteDnd => {
            crate::quiet::toggle();
            repaint_bar();
        }
        Act::TodoScope => cal_todo_input::toggle_show_all(),
        Act::TodoInput => cal_todo_input::set_focused(true),
        Act::TodoDraftRem => cal_todo_input::toggle_draft_rem(),
        Act::TodoAdd => {
            cal_todo_input::submit();
        }
        Act::TodoToggle(id) => crate::todo::toggle_done(id),
        Act::TodoRemind(id) => {
            let existing = crate::todo::list_for(pick_day(), true)
                .into_iter()
                .find(|it| it.id == id)
                .and_then(|it| it.reminder);
            cal_todo_input::toggle_edit_rem(id, existing);
        }
        Act::TodoLinkPomo(id) => crate::pomodoro::toggle_link_todo(id),
        Act::TodoDelete(id) => crate::todo::delete(id),
        Act::RemStep(delta) => cal_todo_input::step_active_rem(delta),
        Act::RemClear => cal_todo_input::clear_active_rem(),
        Act::RemApply => cal_todo_input::apply_active_rem(),
        Act::PomoToggle => {
            crate::pomodoro::toggle_run();
            repaint_bar();
        }
        Act::PomoReset => {
            crate::pomodoro::reset();
            repaint_bar();
        }
        Act::PomoMode(m) => {
            crate::pomodoro::set_mode(if m == 1 {
                crate::pomodoro::PomoMode::Break
            } else {
                crate::pomodoro::PomoMode::Focus
            });
            repaint_bar();
        }
        Act::CalToday => {
            let t = display_now();
            CAL.set((t.wYear as i32, t.wMonth as i32));
            SELDAY.set((0, 0, 0));
        }
        Act::CalDay(d) => {
            // a grey day of the month before or after turns the page to its month
            let (y, m) = CAL.get();
            let day = super::cal_wheel::glide::day_date(calendar::days_from_civil(y, m as u32, 1) + d - 1);
            CAL.set((day.0, day.1));
            SELDAY.set(day);
        }
        Act::StartScroll => {} // start_bar takes its presses
        Act::Net(i) => match NETS.with_borrow(|n| n.get(i).map(|n| (n.connected, n.ways.len()))) {
            None | Some((true, _)) => {} // the card is information; its Disconnect button is the action
            Some((_, 2..)) => open_ctx(i, x, rect.bottom), // several adapters see it: the menu asks which one joins (#1572)
            _ => join_with(i, 0),
        },
        Act::NetOff(i) => {
            // only the clicked network's adapter: a second adapter keeps its connection (#1335)
            if let Some(g) = NETS.with_borrow(|n| disconnect_target(n, i)) {
                with_iface(&g, |h, g| _ = WlanDisconnect(h, g, null()));
            }
            CONNECTING.set(None);
            NOTE.set(t!("Отключено", "Disconnected", ar: "منقطع الاتصال", ja: "切断", pt: "Desconectado", zh: "已断开", es: "Desconectado", de: "Getrennt", fr: "Déconnecté", tr: "Bağlı değil", tw: "已中斷連線", uk: "Відключено", pl: "Rozłączono").into());
            networks_changed();
        }
        Act::Ctx(j) => {
            let Some((ssid, g, ..)) = CTX.take() else { return };
            let row = NETS.with_borrow(|n| row_of(n, &ssid, &g));
            match ctx_items(&ssid, &g).get(j as usize).map(|i| i.1) {
                Some(0) => {
                    if let Some(i) = row {
                        run_act(Act::Net(i), rect, x);
                    }
                }
                Some(1) => {
                    if let Some(i) = row {
                        run_act(Act::NetOff(i), rect, x);
                    }
                }
                Some(k @ CTX_WAY..) => {
                    if let Some(i) = row {
                        join_with(i, (k - CTX_WAY) as usize);
                    }
                }
                Some(2) => forget(&ssid),
                Some(3) => {
                    open(&wide("ms-settings:network-wifisettings"));
                    close();
                }
                _ => {}
            }
        }
        Act::App(i) => {
            _ = launch(i);
        }
        Act::StartLetter(i) => {
            let layout = start_layout(size(Kind::Start).0);
            let max_y = max_scroll_y(layout.content_h);
            if let Some(target) = rail_jump_target(&layout.rail, i, max_y) {
                SCROLL_Y.set(target);
                clear_tile_glide();
                BUSY.set(true); // next animation frame paints the new offset and refreshes the active letter
                InvalidateRect(FH.get(), null(), 0);
            }
        }
        Act::LetterHeader(_) => {
            toggle_start_letters();
        }
        Act::JumpLetter(i) => {
            jump_to_letter(size(Kind::Start).0, i);
        }
        Act::PinGroupBackdrop | Act::PinGroupCard => {
            close_pin_group(FH.get(), true);
        }
        Act::PinGroupTitle => {
            start_group_rename(FH.get(), rect, x);
        }
        Act::PinItem(_) | Act::PinGroupMember(_) => {}
        Act::PowerNo => {
            CONFIRM.set(-1);
            OVER.set(None);
        }
        // lock, sleep, hibernate, restart, sign out, switch user and shut down ask first when confirmation is on
        Act::Power(p) | Act::PowerGo(p) => {
            if a == Act::Power(p) && needs_start_power_confirm(crate::power_confirm(), false, CONFIRM.get(), p) {
                OVER.set(None); // the question's buttons now sit where the icons were: no stale hover (and name hint) of the icon
                CONFIRM.set(p as i32);
                return;
            }
            CONFIRM.set(-1);
            close();
            match p {
                0 => {
                    let _ = Command::new(winrust_common::launch::system_program("rundll32.exe")).args(["user32.dll,LockWorkStation"]).creation_flags(NO_WINDOW).spawn();
                }
                1 => {
                    // on its own thread: the call returns only after wake-up
                    crate::shared::spawn(sleep_now);
                }
                2 => {
                    let args = winrust_common::power::Action::Restart.shutdown_args().unwrap_or(&["/r", "/t", "0"]);
                    let _ = winrust_common::power::shutdown_exe(args);
                }
                4 => {
                    let _ = winrust_common::power::shutdown_exe(&["/h"]);
                }
                5 => {
                    let _ = winrust_common::power::Action::SignOut.run();
                }
                6 => crate::switch_user(),
                _ => {
                    let args = winrust_common::power::Action::ShutDown.shutdown_args().unwrap_or(&["/s", "/t", "0"]);
                    let _ = winrust_common::power::shutdown_exe(args);
                }
            }
        }
        _ => {}
    }
}
