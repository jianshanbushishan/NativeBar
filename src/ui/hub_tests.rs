//! Headless visual, WCAG AA contrast, multi-DPI, and non-overlap audit suite for the
//! NativeBar 1.0 Installer Hub (`[[test]] installer-hub-ui`).

#[path = "hub.rs"]
mod hub;
#[path = "../trial.rs"]
mod trial;

use hub::{BarRuntime, HubAction, HubMode, HubState, HUB_H, HUB_W, render_hub};
use nativebar_common::{profile::WorkspacePreset, style::Style};
use nativebar_ui::{RectI, Tokens, headless::audit_scene, render_offscreen};

fn trial_mode(remaining_secs: u64, review: bool) -> HubMode {
    let snapshot = trial::TrialSnapshot::sample(WorkspacePreset::DevTopbar, review);
    HubMode::TrialRunning { remaining_secs, snapshot }
}

#[test]
fn per_user_hub_offers_trial_promotion_update_and_safe_removal() {
    for scale in [1.0, 1.5, 2.0] {
        let tok = Tokens::for_style(Style::Win11Light, false, scale, 100);
        let mut state = HubState::new(HubMode::Fresh, "v1".into(), "English", sample_lines());
        state.per_user = true;
        state.dpi_scale = scale;
        for (mode, expected) in [
            (HubMode::Fresh, [HubAction::Install, HubAction::StartTrial]),
            (trial_mode(900, false), [HubAction::StopTrial, HubAction::KeepAndInstall]),
            (trial_mode(0, false), [HubAction::ResumeTrial, HubAction::KeepAndInstall]),
            (HubMode::Installed { stale: true, runtime: BarRuntime::Running }, [HubAction::HotUpdate, HubAction::UninstallArmed]),
        ] {
            state.finish_job(mode);
            let (_, audit) = audit_scene(&tok, tok.metrics.px(HUB_W), tok.metrics.px(HUB_H), |ctx| render_hub(&mut state, ctx));
            assert!(audit.is_ok(), "{:?}", audit.violations);
            for action in expected { assert!(state.actions.values().any(|&a| a == action)); }
            assert!(!state.actions.values().any(|&a| a == HubAction::ToggleKeepSettings));
            assert!(state.keep_settings);
        }
    }
}

#[test]
fn returning_after_pause_offers_resume_and_never_broadcasts_to_a_missing_bar() {
    use BarRuntime::*;
    let tok = Tokens::for_style(Style::Win11Light, false, 1.0, 100);
    let mut state = HubState::new(HubMode::Fresh, String::new(), "English", sample_lines());
    for (process, responsive, guard, expected) in [
        (true, true, true, Running), (false, false, false, Paused), (true, true, false, MissingGuard),
        (false, false, true, GuardOnly), (true, false, true, Unresponsive),
    ] {
        let runtime = BarRuntime::observe(process, responsive, guard);
        assert_eq!(runtime, expected);
        state.finish_job(HubMode::Installed { stale: false, runtime });
        let (_, audit) = audit_scene(&tok, hub::MIN_W, hub::MIN_H, |ctx| render_hub(&mut state, ctx));
        assert!(audit.is_ok(), "{:?}", audit.violations);
        let offers = |action| state.actions.values().any(|&a| a == action);
        assert_eq!(offers(HubAction::OpenStudio), responsive);
        assert_eq!(offers(HubAction::PauseBar), runtime != Paused);
        assert_eq!(offers(HubAction::ResumeBar), matches!(runtime, Paused | MissingGuard | GuardOnly));
    }
}

#[test]
fn recovery_blocks_install_and_only_offers_explicit_actions() {
    let tok = Tokens::for_style(Style::Win11Light, false, 1.0, 100);
    for mode in [HubMode::RecoveryRequired, trial_mode(0, true), trial_mode(840, true),
        trial_mode(0, false), HubMode::TrialRunning { remaining_secs: 0, snapshot: Default::default() }] {
        let mut state = HubState::new(mode, String::new(), "English", sample_lines());
        let (_, audit) = audit_scene(&tok, hub::MIN_W, hub::MIN_H, |ctx| render_hub(&mut state, ctx));
        assert!(audit.is_ok(), "{:?}", audit.violations);
        let offers = |action| state.actions.values().any(|&a| a == action);
        assert!(!offers(HubAction::Install) && !offers(HubAction::StartTrial));
        if let HubMode::TrialRunning { snapshot, .. } = state.mode {
            assert!(offers(HubAction::StopTrial));
            assert_eq!(offers(HubAction::ResumeTrial), snapshot.preset.is_some());
            assert_eq!(offers(HubAction::AcceptSaved), snapshot.needs_review());
            assert_eq!(offers(HubAction::KeepAndInstall), snapshot.preset.is_some() && !snapshot.needs_review());
        } else {
            assert!(offers(HubAction::RecoverInstall) && offers(HubAction::CloseApp));
            assert!(!offers(HubAction::OpenLangMenu));
            assert!(!offers(HubAction::KeepAndInstall) && !offers(HubAction::HotUpdate));
        }
        assert!(!state.confirm(HubAction::StopTrial));
        assert!(!state.confirm(HubAction::AcceptSaved));
        assert!(state.confirm(HubAction::AcceptSaved));
        assert!(!state.confirm(HubAction::UninstallArmed));
        assert!(!state.confirm(HubAction::StopTrial));
        assert!(state.confirm(HubAction::StopTrial));
    }
}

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
                for mode in [HubMode::Fresh, trial_mode(0, false), trial_mode(0, true), HubMode::RecoveryRequired, HubMode::Installed { stale: true, runtime: BarRuntime::MissingGuard }] {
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
            if nativebar_ui::focus::first_key_press(event) {
                assert!(!hub.confirm(HubAction::UninstallArmed));
            }
        }
        assert_eq!(hub.armed, Some(HubAction::UninstallArmed));
        assert!(nativebar_ui::focus::first_key_press(first) && hub.confirm(HubAction::UninstallArmed));
    }
}

fn sample_lines() -> Vec<String> {
    vec![
        r"C:\Program Files\NativeBar\NativeBar.exe, NativeBarHost.exe".into(),
        r"C:\ProgramData\NativeBar\style.txt, lang.txt, shortcuts.txt, autodark.txt".into(),
        "Logon tasks: NativeBar (standard by default), NativeBarHost (watchdog)".into(),
        "Sandbox Trial (try): 0 registry keys, 0 Program Files, 0 scheduled tasks".into(),
    ]
}

#[test]
fn all_hub_modes_pass_wcag_and_non_overlap_across_styles_and_dpi() {
    let modes = [
        ("fresh", HubMode::Fresh, false),
        ("fresh-audit", HubMode::Fresh, true),
        ("trial", trial_mode(842, false), true),
        ("trial-review", trial_mode(0, true), true),
        ("recovery", HubMode::RecoveryRequired, true),
        ("installed", HubMode::Installed { stale: false, runtime: BarRuntime::Running }, false),
        ("installed-stale", HubMode::Installed { stale: true, runtime: BarRuntime::MissingGuard }, true),
        ("paused", HubMode::Installed { stale: false, runtime: BarRuntime::Paused }, false),
        ("working", HubMode::Working { label: "Installing NativeBar...".into(), close_when_done: true }, false),
        ("done-ok", HubMode::Done { ok: true, message: "NativeBar installed.".into() }, false),
        ("done-err", HubMode::Done { ok: false, message: "Access denied.".into() }, false),
    ];

    for (name, mode, expanded) in modes {
        for style in [Style::Win11Dark, Style::Win11Light] {
            for hc in [false, true] {
                for scale in [1.0_f32, 1.25, 1.5] {
                    let tok = Tokens::for_style(style, hc, scale, 100);
                    let w = (HUB_W as f32 * scale).round() as i32;
                    let h = (HUB_H as f32 * scale).round() as i32;
                    let mut state = HubState::new(mode.clone(), concat!("v", env!("CARGO_PKG_VERSION")).into(), "English", sample_lines());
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

#[test]
fn partial_trial_paints_keep_all_visible_hit_targets() {
    let tok = Tokens::for_style(Style::Win11Light, false, 1.0, 100);
    let mut hub = HubState::new(trial_mode(600, false), String::new(), "English", sample_lines());
    let bounds = RectI::from_xywh(0, 0, HUB_W, HUB_H);
    let paint = |hub: &mut HubState, dirty| {
        render_offscreen(&tok, HUB_W, HUB_H, None, None, |ctx| hub.paint(ctx.cv, &tok, dirty))
    };
    paint(&mut hub, bounds);
    let hits = hub.focus.nodes().to_vec();
    let [a, b] = hub.countdown_rects;
    let dirty = RectI::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom));
    hub.focus.set_focus(Some(202), true);
    hub.mode = trial_mode(599, false);
    let frame = paint(&mut hub, dirty);
    assert_eq!(hub.focus.nodes(), hits);
    assert_eq!(hub.focused_action(), Some(HubAction::ResumeTrial));
    for node in hits {
        let r = node.rect;
        assert_eq!(hub.focus.hit_test(r.left + r.w() / 2, r.top + r.h() / 2), Some(&node));
    }
    // The header and buttons retain hits even though this DIB only drew the timer.
    assert!(frame.non_bg_pixel_count(tok.bg_window) > 0);
    let bg = tok.bg_window;
    let bgr = [(bg >> 16) as u8, (bg >> 8) as u8, bg as u8];
    for (i, px) in frame.bgra.chunks_exact(4).enumerate() {
        if !dirty.contains(i as i32 % HUB_W, i as i32 / HUB_W) {
            assert_eq!(&px[..3], &bgr);
        }
    }
}

#[test]
fn enter_follows_pointer_focus_and_ignores_clipped_actions() {
    let tok = Tokens::for_style(Style::Win11Light, false, 1.0, 100);
    let mut hub = HubState::new(HubMode::Fresh, String::new(), "English", sample_lines());
    let paint = |hub: &mut HubState, h| {
        render_offscreen(&tok, HUB_W, h, None, None, |ctx| {
            hub.paint(ctx.cv, &tok, RectI::from_xywh(0, 0, HUB_W, h));
        });
    };
    paint(&mut hub, HUB_H);
    hub.focus.set_focus(Some(120), true);
    assert_eq!(hub.focused_action(), Some(HubAction::Install));
    let preset = hub.focus.nodes().iter().find(|node| node.id == 100).unwrap().rect;
    let action = hub.pointer_down(preset.left + 1, preset.top + 1);
    assert!(matches!(action, Some(HubAction::SelectPreset(_))));
    assert_eq!(hub.focused_action(), action);
    assert!(!hub.focus.keyboard_mode());
    assert_eq!(hub.pointer_down(0, 0), None);
    assert_eq!(hub.focused_action(), None);

    hub.focus.set_focus(Some(120), true);
    paint(&mut hub, 260);
    assert_eq!(hub.actions[&120], HubAction::Install);
    assert_eq!(hub.focused_action(), None);
}

#[test]
fn ticking_changes_only_the_counter_and_progress_track() {
    let tok = Tokens::for_style(Style::Win11Light, false, 1.25, 100);
    let mut state = HubState::new(trial_mode(600, false), String::new(), "English", sample_lines());
    state.dpi_scale = 1.25;
    let (before, _) = audit_scene(&tok, HUB_W, HUB_H, |ctx| render_hub(&mut state, ctx));
    state.mode = trial_mode(599, false);
    let (after, _) = audit_scene(&tok, HUB_W, HUB_H, |ctx| render_hub(&mut state, ctx));
    let mut changed = 0;
    for (i, (a, b)) in before.bgra.chunks_exact(4).zip(after.bgra.chunks_exact(4)).enumerate() {
        if a == b { continue; }
        let (x, y) = (i as i32 % HUB_W, i as i32 / HUB_W);
        assert!(state.countdown_rects.iter().any(|r| r.contains(x, y)), "untracked pixel ({x}, {y})");
        changed += 1;
    }
    assert!(changed > 0);
}
