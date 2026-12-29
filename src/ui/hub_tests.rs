//! Headless visual, WCAG AA contrast, multi-DPI, and non-overlap audit suite for the
//! WinRust 1.0 Installer Hub (`[[test]] installer-hub-ui`).

#[path = "hub.rs"]
mod hub;

use hub::{HubMode, HubState, HUB_H, HUB_W, render_hub};
use winrust_common::style::Style;
use winrust_ui::{Tokens, headless::audit_scene};

fn sample_lines() -> Vec<String> {
    vec![
        r"C:\Program Files\topbar\topbar.exe, reshell.exe".into(),
        r"C:\ProgramData\WinRust\style.txt, lang.txt, shortcuts.txt, autodark.txt".into(),
        "Task Scheduler: topbar (elevated logon), reshell (watchdog logon)".into(),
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
        ("working", HubMode::Working { label: "Installing topbar...".into(), progress_pct: 62 }, false),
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
