//! Headless visual, WCAG AA/AAA contrast, multi-DPI, non-overlap, and zero-`notepad.exe`
//! regression suite for the 9-tab + sub-tab WinRust Studio workbench.

use super::*;
use winrust_common::{ipc::StudioAnchor, style::ALL};
use winrust_ui::{Tokens, headless::audit_scene};

#[test]
fn studio_all_nine_tabs_and_subtabs_pass_wcag_and_non_overlap() {
    for st in ALL {
        for hc in [false, true] {
            for scale in [1.0_f32, 1.25, 1.5] {
                let tok = Tokens::for_style(st, hc, scale, 100);
                let w = (960.0 * scale).round() as i32;
                let h = (680.0 * scale).round() as i32;
                for tab in 0..TAB_COUNT {
                    let sub_count = tab_sub_labels(tab).len().max(1);
                    for sub in 0..sub_count {
                        let mut sub_tabs = [0; TAB_COUNT];
                        sub_tabs[tab] = sub;
                        let mut state = StudioState {
                            dpi_scale: scale,
                            active_pillar: tab,
                            sub_tabs,
                            share_drawer_open: tab == 0 && sub == 0,
                            ..StudioState::default()
                        };
                        let (_frame, audit) = audit_scene(&tok, w, h, |ctx| {
                            render_studio(&mut state, ctx);
                        });
                        assert!(
                            audit.is_ok(),
                            "style={st:?} hc={hc} scale={scale} tab={tab} sub={sub} violations: {:?}",
                            audit.violations
                        );
                        assert!(audit.node_count >= 10, "tab={tab} sub={sub} registered too few nodes");
                    }
                }
            }
        }
    }
}

#[test]
fn studio_search_collapsed_preview_and_locked_banner_audit_cleanly() {
    let tok = Tokens::for_style(Style::Win11Dark, false, 1.0, 100);
    let mut state = StudioState {
        search_query: "auto".into(),
        search_focused: true,
        preview_collapsed: true,
        locked: true,
        anchor_highlight: Some(StudioAnchor::AutoDark),
        ..StudioState::default()
    };
    let (_frame, audit) = audit_scene(&tok, 960, 680, |ctx| {
        render_studio(&mut state, ctx);
    });
    assert!(audit.is_ok(), "search/locked audit violations: {:?}", audit.violations);
    assert!(audit.node_count >= 10);
}

#[test]
fn studio_edge_picker_renders_cleanly_for_every_screen_edge() {
    let tok = Tokens::for_style(Style::Dock, false, 1.25, 100);
    let mut sub_tabs = [0; TAB_COUNT];
    sub_tabs[1] = 0;
    let mut state = StudioState {
        dpi_scale: 1.25,
        active_pillar: 1,
        sub_tabs,
        ..StudioState::default()
    };
    let (_frame, audit) = audit_scene(&tok, 1200, 850, |ctx| {
        render_studio(&mut state, ctx);
    });
    assert!(audit.is_ok(), "edge picker violations: {:?}", audit.violations);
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
fn gpo_lock_allows_navigation_filters_export_and_restore_only() {
    for safe in [
        StudioAction::SelectPillar(5),
        StudioAction::SelectSubTab(1),
        StudioAction::JumpAnchor(StudioAnchor::AutoDark),
        StudioAction::TogglePreviewCollapse,
        StudioAction::ToggleShareDrawer,
        StudioAction::SetTrayFilter(2),
        StudioAction::SetShortcutGroup(1),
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
        StudioAction::FixColorContrast,
        StudioAction::CollapseAllTrayToOverflow,
        StudioAction::ResetAllShortcuts,
        StudioAction::ToggleOpt(Opt::FlatBar),
        StudioAction::ResetPillar(0),
        StudioAction::ResetAll,
    ] {
        assert!(actions::is_mutating(&mutating), "{mutating:?} must be blocked when locked");
    }
}

#[test]
fn studio_live_stage_audits_cleanly_on_all_four_edges() {
    let zones = [
        winrust_ui::widgets::StageZoneSpec { id: 1, label: "Start", glyph: '\u{E71D}', weight: 2, highlighted: false },
        winrust_ui::widgets::StageZoneSpec { id: 2, label: "Apps", glyph: '\u{E737}', weight: 4, highlighted: true },
        winrust_ui::widgets::StageZoneSpec { id: 3, label: "Stats", glyph: '\u{E9D9}', weight: 2, highlighted: false },
        winrust_ui::widgets::StageZoneSpec { id: 4, label: "Tray", glyph: '\u{E712}', weight: 2, highlighted: false },
        winrust_ui::widgets::StageZoneSpec { id: 5, label: "Clock", glyph: '\u{E823}', weight: 2, highlighted: false },
    ];
    for scale in [1.0_f32, 1.25, 1.5] {
        let tok = Tokens::for_style(Style::Win11Dark, false, scale, 100);
        let w = (720.0 * scale).round() as i32;
        let h = (120.0 * scale).round() as i32;
        for side_idx in 0..4usize {
            let (_frame, audit) = audit_scene(&tok, w, h, |ctx| {
                let r = RectI::from_xywh(8, 8, w - 16, h - 16);
                winrust_ui::widgets::draw_studio_live_stage(
                    ctx,
                    r,
                    "Preview",
                    99,
                    "Hide",
                    false,
                    &zones,
                    side_idx,
                    side_idx == 0,
                    false,
                    tok.bg_card,
                    tok.ink_primary,
                    tok.accent,
                );
            });
            assert!(
                audit.is_ok(),
                "stage side={side_idx} scale={scale} violations: {:?}",
                audit.violations
            );
        }
    }
}

#[test]
fn shortcut_group_mapping_covers_all_actions() {
    for &act in &winrust_common::shortcuts::ALL {
        let g = shortcut_group_of(act);
        assert!((1..=3).contains(&g), "unexpected group {g} for {act:?}");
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
