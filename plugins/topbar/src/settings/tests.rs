//! Headless visual, WCAG AA/AAA contrast, multi-DPI, non-overlap, and zero-`notepad.exe`
//! regression suite for the 5-pillar WinRust Studio workbench.

use super::*;
use winrust_common::{ipc::StudioAnchor, style::ALL};
use winrust_ui::{Tokens, headless::audit_scene};

#[test]
fn studio_all_five_pillars_pass_wcag_and_non_overlap_across_styles_and_dpi() {
    for st in ALL {
        for hc in [false, true] {
            for scale in [1.0_f32, 1.25, 1.5] {
                let tok = Tokens::for_style(st, hc, scale, 100);
                let w = (960.0 * scale).round() as i32;
                let h = (680.0 * scale).round() as i32;
                for pillar in 0..5usize {
                    let mut state = StudioState {
                        dpi_scale: scale,
                        active_pillar: pillar,
                        ..StudioState::default()
                    };
                    let (_frame, audit) = audit_scene(&tok, w, h, |ctx| {
                        render_studio(&mut state, ctx);
                    });
                    assert!(
                        audit.is_ok(),
                        "style={st:?} hc={hc} scale={scale} pillar={pillar} violations: {:?}",
                        audit.violations
                    );
                    assert!(audit.node_count >= 10, "pillar={pillar} registered too few nodes");
                }
            }
        }
    }
}

#[test]
fn studio_search_mode_and_anchor_highlighting_audit_cleanly() {
    let tok = Tokens::for_style(Style::Win11Dark, false, 1.0, 100);
    let mut state = StudioState {
        search_query: "auto".into(),
        search_focused: true,
        anchor_highlight: Some(StudioAnchor::AutoDark),
        ..StudioState::default()
    };
    let (_frame, audit) = audit_scene(&tok, 960, 680, |ctx| {
        render_studio(&mut state, ctx);
    });
    assert!(audit.is_ok(), "search audit violations: {:?}", audit.violations);
    assert!(audit.node_count >= 12);
}

#[test]
fn settings_module_contains_zero_notepad_fallbacks() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("settings");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "rs") && path.file_name().is_some_and(|n| n != "tests.rs") {
            let text = std::fs::read_to_string(&path).unwrap().to_lowercase();
            assert!(
                !text.contains("notepad.exe") && !text.contains("open_file_in_notepad"),
                "legacy notepad delegate found in {}",
                path.display()
            );
        }
    }
}

#[test]
fn gpo_lock_allows_navigation_export_and_restore_only() {
    for safe in [
        StudioAction::SelectPillar(1),
        StudioAction::JumpAnchor(StudioAnchor::AutoDark),
        StudioAction::FocusSearch,
        StudioAction::ClearSearch,
        StudioAction::DismissStatus,
        StudioAction::ExportProfile,
        StudioAction::CopyShareCode,
        StudioAction::PauseAndRestore,
        StudioAction::SetLang(i18n::Lang::En),
    ] {
        assert!(!actions::is_mutating(&safe), "{safe:?} must stay available when locked");
    }
    for mutating in [
        StudioAction::ApplyPreset(winrust_common::profile::WorkspacePreset::Win11Pro),
        StudioAction::ImportProfile,
        StudioAction::PasteShareCode,
        StudioAction::SetStyle(Style::Win11Dark),
        StudioAction::StepOpacity(5),
        StudioAction::ToggleOpt(Opt::FlatBar),
        StudioAction::ResetPillar(0),
        StudioAction::ResetAll,
    ] {
        assert!(actions::is_mutating(&mutating), "{mutating:?} must be blocked when locked");
    }
}

#[test]
fn bar_opts_capture_and_opt_discriminants_stay_aligned() {
    for (i, &(o, _)) in crate::OPTS.iter().enumerate() {
        assert_eq!(o as usize, i, "OPTS[{i}] discriminant mismatch");
    }
    let preset = winrust_common::profile::ProfileSnapshot::for_preset(
        winrust_common::profile::WorkspacePreset::DevTopbar,
    );
    assert!(!preset.bar_opts.is_empty());
    for (k, _) in &preset.bar_opts {
        assert!(
            crate::OPTS.iter().any(|&(o, _)| opt_name(o) == k),
            "preset opt '{k}' is missing from settings::opt_name"
        );
    }
}
