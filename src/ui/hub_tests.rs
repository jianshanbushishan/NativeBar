//! Headless visual, WCAG AA contrast, multi-DPI, and non-overlap audit suite for the
//! WinRust 1.0 Installer Hub (`[[test]] installer-hub-ui`).

#[path = "hub.rs"]
mod hub;

use hub::{HubMode, HubState, HUB_H, HUB_W, render_hub};
use winrust_common::style::Style;
use winrust_ui::{Tokens, headless::audit_scene};

#[test]
fn waiting_for_a_restore_point_does_not_animate_or_reset_the_close_request() {
    let mut state = HubState::new(
        HubMode::Working { label: "Installing".into(), close_when_done: false },
        String::new(), "English", sample_lines(),
    );
    assert!(state.set_phase("Creating a restore point"));
    assert!(!state.request_close());
    for _ in 0..480 {
        assert!(!state.set_phase("Creating a restore point"));
    }
    assert!(state.set_phase("Preparing files"));
    assert!(matches!(state.mode, HubMode::Working { close_when_done: true, .. }));
}

#[test]
fn expanded_audit_never_covers_an_action_at_small_client_sizes() {
    for (w, h) in [(hub::MIN_W, hub::MIN_H), (760, 560), (HUB_W, HUB_H)] {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            for hc in [false, true] {
                let tok = Tokens::for_style(Style::Win11Dark, hc, scale, 125);
                for mode in [HubMode::Fresh, HubMode::TrialRunning { remaining_secs: 0 }, HubMode::Installed { stale: true, reshell_alive: false }] {
                    let mut lines = sample_lines();
                    lines[1] = "安装目标路径".repeat(64);
                    let mut state = HubState::new(mode, String::new(), "Português (Brasil)", lines);
                    state.dpi_scale = scale;
                    state.audit_expanded = true;
                    let (frame, audit) = audit_scene(&tok, tok.metrics.px(w), tok.metrics.px(h), |ctx| render_hub(&mut state, ctx));
                    assert!(audit.is_ok(), "{w}x{h} {scale} {:?}: {:?}", state.mode, audit.violations);
                    for id in state.actions.keys() {
                        let nodes = frame.focus.nodes();
                        let r = nodes.iter().find(|n| n.id == *id).unwrap().rect;
                        for x in [r.left, r.left + r.w() / 2, r.right - 1] {
                            for y in [r.top, r.top + r.h() / 2, r.bottom - 1] {
                                assert_eq!(frame.focus.hit_test(x, y).map(|n| n.id), Some(*id));
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn repeated_close_requests_wait_for_commit_and_leave_errors_visible() {
    for ok in [true, false] {
        let mut hub = HubState::new(
            HubMode::Working { label: "Installing".into(), close_when_done: false },
            String::new(), "English", sample_lines(),
        );
        let (release, wait) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            wait.recv().unwrap();
            HubMode::Done { ok, message: String::new() }
        });
        for _ in 0..3 {
            assert!(!hub.request_close());
            assert!(!worker.is_finished());
        }
        release.send(()).unwrap();
        assert_eq!(hub.finish_job(worker.join().unwrap()), ok);
        assert!(hub.request_close());
    }
}

#[test]
fn holding_an_activation_key_cannot_confirm_uninstall() {
    for scan in [0x1c, 0x39] {
        let mut hub = HubState::new(HubMode::Fresh, String::new(), "English", sample_lines());
        let first = (scan << 16) | 1;
        for event in std::iter::once(first).chain(std::iter::repeat_n(first | (1 << 30), 60)) {
            if winrust_ui::focus::first_key_press(event) {
                assert!(!hub.confirm_uninstall());
            }
        }
        assert!(hub.armed_uninstall);
        assert!(winrust_ui::focus::first_key_press(first) && hub.confirm_uninstall());
    }
}

fn sample_lines() -> Vec<String> {
    vec![
        r"C:\Program Files\topbar\topbar.exe, reshell.exe".into(),
        r"C:\ProgramData\WinRust\style.txt, lang.txt, shortcuts.txt, autodark.txt".into(),
        "Logon tasks: topbar (standard by default), reshell (watchdog)".into(),
        "Sandbox Trial (try): 0 registry keys, 0 Program Files, 0 scheduled tasks".into(),
    ]
}

#[test]
fn all_hub_modes_pass_wcag_and_non_overlap_across_styles_and_dpi() {
    let modes = [
        ("fresh", HubMode::Fresh, false),
        ("fresh-audit", HubMode::Fresh, true),
        ("trial", HubMode::TrialRunning { remaining_secs: 842 }, true),
        ("installed", HubMode::Installed { stale: false, reshell_alive: true }, false),
        ("installed-stale", HubMode::Installed { stale: true, reshell_alive: false }, true),
        ("working", HubMode::Working { label: "Installing topbar...".into(), close_when_done: true }, false),
        ("done-ok", HubMode::Done { ok: true, message: "topbar installed.".into() }, false),
        ("done-err", HubMode::Done { ok: false, message: "Access denied.".into() }, false),
    ];

    for (name, mode, expanded) in modes {
        for style in [Style::Win11Dark, Style::Win11Light] {
            for hc in [false, true] {
                for scale in [1.0_f32, 1.25, 1.5] {
                    let tok = Tokens::for_style(style, hc, scale, 100);
                    let w = (HUB_W as f32 * scale).round() as i32;
                    let h = (HUB_H as f32 * scale).round() as i32;
                    let mut state = HubState::new(mode.clone(), "v0.10.1".into(), "English", sample_lines());
                    state.dpi_scale = scale;
                    state.audit_expanded = expanded;
                    let (_frame, audit) = audit_scene(&tok, w, h, |ctx| {
                        render_hub(&mut state, ctx);
                    });
                    assert!(
                        audit.is_ok(),
                        "mode={name} style={style:?} hc={hc} scale={scale} violations: {:?}",
                        audit.violations
                    );
                }
            }
        }
    }
}
