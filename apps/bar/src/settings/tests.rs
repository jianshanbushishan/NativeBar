//! Headless visual, WCAG AA/AAA contrast, multi-DPI, non-overlap, and zero-`notepad.exe`
//! regression suite for the compact 6-tab NativeBar Studio window.

use super::*;
use nativebar_common::{ipc::StudioAnchor, style::ALL};
use nativebar_ui::{Tokens, headless::audit_scene};

#[test]
fn tray_icon_preserves_color_transparency_and_scroll_clip() {
    for scale in [1.0, 1.25, 2.0] {
        let tok = Tokens::for_style(Style::Win11Light, false, scale, 100);
        let px = |v| tok.metrics.px(v);
        let mut icon = [0xff12_3456u32; 16 * 16];
        icon[..16 * 8].fill(0);
        for batch in [false, true] {
            let frame = nativebar_ui::render_offscreen(&tok, px(600), px(64), None, None, |ctx| {
                let mut draw = |cv: &mut nativebar_ui::D2dCanvas| {
                    cv.fill_rect(cv.bounds(), 0xffffff);
                    cv.with_clip(RectI::from_xywh(0, 0, px(600), px(39)), |cv| {
                        let mut row = UiCtx { cv, tok: &tok, focus: ctx.focus, hover_id: None, pressed_id: None };
                        nativebar_ui::widgets::draw_tray_row(
                            &mut row, 70, RectI::from_xywh(px(8), px(8), px(580), px(44)),
                            "Example", "example.exe", Some(&icon), 0, ["Bar", "Drawer", "Hide"], true,
                        );
                    });
                };
                if batch { assert!(ctx.cv.paint_batch(draw)); } else { draw(ctx.cv); }
            });
            let rgb = |y| {
                let i = ((px(y) * frame.width + px(31)) * 4) as usize;
                &frame.bgra[i..i + 3]
            };
            assert_eq!(rgb(22), [255, 255, 255]);
            assert_eq!(rgb(35), [0x56, 0x34, 0x12]);
            assert_eq!(rgb(41), [255, 255, 255]);
        }
    }
}

#[test]
fn studio_batch_preserves_scrolled_pixels_and_hit_targets() {
    for scale in [1.0, 1.5] {
        let tok = Tokens::for_style(Style::Win11Dark, false, scale, 100);
        let w = tok.metrics.px(780);
        let h = tok.metrics.px(520);
        let frame = |batched: bool, offset: i32| {
            let mut state = StudioState { active_pillar: 0, dpi_scale: scale, ..Default::default() };
            state.scroll.offset = offset;
            nativebar_ui::render_offscreen(&tok, w, h, Some(10), None, |ctx| {
                if batched {
                    render_studio(&mut state, ctx);
                } else {
                    ctx.cv.set_font_faces(state.view().faces);
                    i18n::with_language(state.view().lang, || draw_contents(&mut state, ctx));
                }
            })
        };
        for scroll in [0, 47] {
            let old = frame(false, scroll);
            let new = frame(true, scroll);
            assert_eq!(old.focus.nodes(), new.focus.nodes());
            let pixels = (w * (h - tok.metrics.px(42))) as usize;
            let differs = old.bgra.chunks_exact(4).zip(new.bgra.chunks_exact(4)).take(pixels)
                .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 3)).count();
            assert!(differs * 1000 < pixels, "{scale}x scroll={scroll}: {differs}/{pixels} changed");
        }
    }
}

#[test]
fn studio_all_six_tabs_pass_wcag_and_non_overlap_expanded_and_collapsed() {
    for st in ALL {
        for hc in [false, true] {
            for scale in [1.0_f32, 1.25, 1.5] {
                let tok = Tokens::for_style(st, hc, scale, 100);
                let w = (780.0 * scale).round() as i32;
                let h = (520.0 * scale).round() as i32;
                for tab in 0..TAB_COUNT {
                    for expanded in [false, true] {
                        let mut state = StudioState {
                            dpi_scale: scale,
                            active_pillar: tab,
                            expand_appearance: expanded,
                            expand_layout: expanded,
                            expand_start: expanded,
                            expand_system: expanded,
                            custom_start_grid: expanded,
                            ..StudioState::default()
                        };
                        let (_frame, audit) = audit_scene(&tok, w, h, |ctx| {
                            render_studio(&mut state, ctx);
                        });
                        assert!(
                            audit.is_ok(),
                            "style={st:?} hc={hc} scale={scale} tab={tab} expanded={expanded} violations: {:?}",
                            audit.violations
                        );
                        assert!(audit.node_count >= 8, "tab={tab} registered too few nodes");
                    }
                }
            }
        }
    }
}

#[test]
fn studio_sidebar_version_card_audits_across_font_scales_and_languages() {
    for lang in [i18n::Lang::Zh, i18n::Lang::En] {
        for font_pct in [85u32, 100, 125] {
            for st in [Style::Win11Dark, Style::Win11Light] {
                let tok = Tokens::for_style(st, false, 1.25, font_pct);
                let mut state = StudioState { dpi_scale: 1.25, ..StudioState::default() };
                state.model.as_mut().unwrap().lang = lang;
                state.model.as_mut().unwrap().tokens = tok;
                let (_frame, audit) = audit_scene(&tok, (780.0 * 1.25) as i32, (520.0 * 1.25) as i32, |ctx| {
                    render_studio(&mut state, ctx);
                });
                assert!(audit.is_ok(), "lang={lang:?} font_pct={font_pct} st={st:?}: {:?}", audit.violations);
            }
        }
    }
}

#[test]
fn studio_search_modified_and_locked_banner_audit_cleanly() {
    let tok = Tokens::for_style(Style::Win11Dark, false, 1.0, 100);
    let mut state = StudioState {
        search_query: "auto".into(),
        active_input: ActiveInput::GlobalSearch,
        locked: true,
        anchor_highlight: Some(StudioAnchor::AutoDark),
        ..StudioState::default()
    };
    let (_frame, audit) = audit_scene(&tok, 780, 520, |ctx| {
        render_studio(&mut state, ctx);
    });
    assert!(audit.is_ok(), "search/locked audit violations: {:?}", audit.violations);
    assert!(audit.node_count >= 8);

    let mut s_mod = StudioState { show_modified_only: true, ..StudioState::default() };
    let (_f, a) = audit_scene(&tok, 780, 520, |ctx| render_studio(&mut s_mod, ctx));
    assert!(a.is_ok(), "modified view violations: {:?}", a.violations);
}

#[test]
fn studio_has_five_opacity_sliders_location_cities_and_two_languages() {
    let tok = Tokens::for_style(Style::Win11Dark, false, 1.0, 100);
    // Appearance exposes all five opacity slider tracks.
    let mut s0 = StudioState { active_pillar: 0, ..StudioState::default() };
    let (_f, a) = audit_scene(&tok, 780, 520, |ctx| render_studio(&mut s0, ctx));
    assert!(a.is_ok(), "{:?}", a.violations);
    for id in [SLIDER_BAR, SLIDER_START, SLIDER_CAL, SLIDER_NOTES, SLIDER_DESKTOP_NOTES, 1140] {
        assert!(s0.actions.contains_key(&id), "missing control {id}");
    }

    // Tab 5 exposes 2 languages (Zh & En) and custom location input without the 8 static preset buttons
    let mut s5 = StudioState { active_pillar: 5, ..StudioState::default() };
    let (_f, a) = audit_scene(&tok, 780, 520, |ctx| render_studio(&mut s5, ctx));
    assert!(a.is_ok(), "{:?}", a.violations);
    let langs: Vec<_> = s5.actions.values().filter_map(|act| match act {
        StudioAction::SetLang(l) => Some(*l),
        _ => None,
    }).collect();
    assert_eq!(langs.len(), 2);
    assert!(langs.contains(&i18n::Lang::Zh) && langs.contains(&i18n::Lang::En));
    assert!(matches!(s5.actions.get(&5105), Some(StudioAction::FocusLocationInput)));
    assert!(matches!(s5.actions.get(&5107), Some(StudioAction::SubmitLocationInput)));
    let cities = s5.actions.values().filter(|act| matches!(act, StudioAction::SetLocation(_))).count();
    assert_eq!(cities, 0);
}

#[test]
fn notes_opacity_drafts_are_independent_and_survive_glass_presets() {
    let mut s = StudioState::default();
    let view = s.model.as_mut().unwrap();
    let mut draft = draft::Draft::default();
    let mut edit = |act| {
        assert!(draft.update(view, &act));
        draft.show(view);
        (view.notes_opacity, view.desktop_notes_opacity)
    };
    edit(StudioAction::SetOpacity(SLIDER_NOTES, 72));
    assert_eq!(edit(StudioAction::SetOpacity(SLIDER_DESKTOP_NOTES, 96)), (72, 96));
    assert_eq!(edit(StudioAction::StepFlyoutOpacity(Opt::NotesOpacity, -5)), (67, 96));
    assert_eq!(edit(StudioAction::StepFlyoutOpacity(Opt::DesktopNotesOpacity, 5)), (67, 100));
    assert_eq!(edit(StudioAction::SetOpacity(SLIDER_DESKTOP_NOTES, 0)), (67, 55));
    assert_eq!(edit(StudioAction::SetGlassPreset(88, 88, 88)), (67, 55));
    assert_eq!(view.opt(Opt::NotesOpacity), 67);
    assert_eq!(view.opt(Opt::DesktopNotesOpacity), 55);
}

#[test]
fn studio_location_input_candidates_audit_cleanly_across_scales() {
    for scale in [1.0_f32, 1.25, 1.5] {
        let tok = Tokens::for_style(Style::Win11Dark, false, scale, 100);
        let w = (780.0 * scale).round() as i32;
        let h = (520.0 * scale).round() as i32;
        let mut s = StudioState {
            dpi_scale: scale,
            active_pillar: 5,
            location_input: "苏州".into(),
            active_input: ActiveInput::LocationInput,
            ..StudioState::default()
        };
        let (_f, a) = audit_scene(&tok, w, h, |ctx| render_studio(&mut s, ctx));
        assert!(a.is_ok(), "scale={scale} candidates violations: {:?}", a.violations);
        assert!(s.actions.values().any(|act| matches!(act, StudioAction::SetCustomLocation(n, _, _) if n == "苏州")));

        let mut s_miss = StudioState {
            dpi_scale: scale,
            active_pillar: 5,
            location_input: "NoSuchCity999".into(),
            active_input: ActiveInput::LocationInput,
            ..StudioState::default()
        };
        let (_f2, a2) = audit_scene(&tok, w, h, |ctx| render_studio(&mut s_miss, ctx));
        assert!(a2.is_ok(), "scale={scale} miss violations: {:?}", a2.violations);
    }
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
fn gpo_lock_allows_navigation_filters_and_restore_only() {
    for safe in [
        StudioAction::SelectPillar(3),
        StudioAction::JumpAnchor(StudioAnchor::AutoDark),
        StudioAction::ToggleModifiedOnly,
        StudioAction::ToggleExpand(0),
        StudioAction::ToggleCustomStartGrid,
        StudioAction::SetTrayFilter(2),
        StudioAction::SetShortcutGroup(1),
        StudioAction::FocusSearch,
        StudioAction::ClearSearch,
        StudioAction::FocusTraySearch,
        StudioAction::ClearTraySearch,
        StudioAction::FocusShortcutSearch,
        StudioAction::ClearShortcutSearch,
        StudioAction::FocusLocationInput,
        StudioAction::ClearLocationInput,
        StudioAction::DismissStatus,
        StudioAction::StartWatchdog,
        StudioAction::LaunchInstaller,
        StudioAction::PauseAndRestore,
        StudioAction::SetLang(i18n::Lang::En),
    ] {
        assert!(!actions::is_mutating(&safe), "{safe:?} must stay available when locked");
    }
    for mutating in [
        StudioAction::SetGlassPreset(88, 88, 88),
        StudioAction::SetStyle(Style::Win11Dark),
        StudioAction::StepOpacity(5),
        StudioAction::StepFlyoutOpacity(Opt::StartOpacity, -5),
        StudioAction::FixColorContrast,
        StudioAction::CollapseAllTrayToOverflow,
        StudioAction::ResetAllShortcuts,
        StudioAction::SetLocation(1),
        StudioAction::SubmitLocationInput,
        StudioAction::SetCustomLocation("苏州".into(), 3130, 12059),
        StudioAction::ToggleOpt(Opt::ShowLunar),
        StudioAction::ToggleRunAsAdmin,
        StudioAction::ResetAll,
    ] {
        assert!(actions::is_mutating(&mutating), "{mutating:?} must be blocked when locked");
    }
}

#[test]
fn shortcut_group_mapping_covers_all_actions() {
    for &act in &nativebar_common::shortcuts::ALL {
        let g = shortcut_group_of(act);
        assert!((1..=3).contains(&g), "unexpected group {g} for {act:?}");
    }
}

#[test]
fn bar_opts_capture_and_opt_discriminants_stay_aligned() {
    for (i, &(o, _)) in crate::OPTS.iter().enumerate() {
        assert_eq!(o as usize, i, "OPTS[{i}] discriminant mismatch");
    }
    let preset = nativebar_common::profile::ProfileSnapshot::for_preset(
        nativebar_common::profile::WorkspacePreset::DevTopbar,
    );
    assert!(!preset.bar_opts.is_empty());
    for (k, _) in &preset.bar_opts {
        assert!(
            crate::OPTS.iter().any(|&(o, _)| opt_name(o) == k),
            "preset opt '{k}' is missing from settings::opt_name"
        );
    }
}
