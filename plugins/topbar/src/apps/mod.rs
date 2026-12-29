//! topbar: programs, shortcuts, package ids and their icons.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    pub(super) static EXE_CACHE: RefCell<HashMap<usize, (u32, String)>> = RefCell::new(HashMap::new()); // hwnd -> (pid, exe): refresh runs twice a second
}

mod exe;
mod icons;
mod process;
mod shown;
mod win_icon;
mod msix;
mod msix_id;
mod winfilter;

pub(crate) use exe::{exe_of, exe_raw, collect, hidden_window_of, app_has_tray_icon, expand_env, lnk_path, read_link, load_shell_link, lnk_target};
pub(crate) use winfilter::{hidden_pin_action, PinAction};
use exe::resolve_cmd;
pub(crate) use icons::{lnk_icon_at, icon_batch, lnk_icon_known, icon_px, labeled_icon_cap, item_icon, note_icons_loaded, reload_icons, reload_icons_if_needed};
use icons::msix_exe_icon;
pub(crate) use process::{end_app, end_app_later};
pub(crate) use win_icon::{is_app_frame, Artwork, inspect_window, store_frame_aumid};
pub(crate) use msix::{ShortcutInfo, link_args, msix_family, fix_msix_pin, package_dir, pin_order_file, save_pin_order, pin_key, lnk_aumid, win_text_prop, icon_res, win_relaunch_icon, win_relaunch_name, relaunch_icon, win_aumid};
pub(crate) use msix::exe_names;
pub(crate) use msix_id::pick_app_id;
#[cfg(test)]
pub(crate) use exe::app_style;
#[cfg(test)]
use icons::{is_apps_folder, family_app_id, with_app_ids, AppIds};
#[cfg(test)]
use process::{may_sweep_descendants};
#[cfg(test)]
use win_icon::{own_app_id, store_aumid};

#[cfg(test)]
mod tests {
    use super::*;

    /// A web app installed from a browser runs in the browser's exe but names the app: its button must not take the
    /// browser's icon (#684).
    #[test]
    fn an_installed_web_app_is_an_app_of_its_own() {
        assert!(own_app_id("chrome._crx_abcdef", "chrome"));
        assert!(own_app_id("brave.profile2", "brave"), "a second profile of one browser");
        assert!(own_app_id("chrome._crx_abcdef", ""), "a process with no app id still runs an app");
    }

    /// A Store app's window id is its process's: nothing of its own to resolve.
    #[test]
    fn a_window_named_like_its_process_is_the_process() {
        assert!(!own_app_id("microsoft.windowscalculator_8wekyb3d8bbwe!app", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(!own_app_id("", "chrome"), "a window with no id has nothing to tell");
    }

    #[test]
    fn is_apps_folder_matches_case_insensitively() {
        assert!(is_apps_folder(r"shell:AppsFolder\Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe!App"));
        assert!(is_apps_folder(r"SHELL:APPSFOLDER\app"));
        assert!(!is_apps_folder(r"C:\Windows\notepad.exe"));
        assert!(!is_apps_folder(r"shell:AppsFolder"));
        assert!(!is_apps_folder(r"C:\Users\日本語フォルダ\app.exe"));
    }

    #[test]
    fn store_aumid_falls_back_to_window_id() {
        assert_eq!(store_aumid("Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe!App", "fallback"), Some("Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe!App"));
        assert_eq!(store_aumid("", "microsoft.microsoftstickynotes_8wekyb3d8bbwe!app"), Some("microsoft.microsoftstickynotes_8wekyb3d8bbwe!app"));
        assert_eq!(store_aumid("", ""), None);
    }

    #[test]
    fn is_app_frame_requires_path_separator() {
        assert!(is_app_frame(r"c:\windows\system32\applicationframehost.exe"));
        assert!(!is_app_frame("applicationframehost.exe"));
        assert!(!is_app_frame(r"c:\apps\myapplicationframehost.exe"));
    }

    /// One worker burst asks the Apps folder for the app id of every Store app pin and window: it is listed once
    /// for all of them, and each answer is what an unshared listing gives.
    #[test]
    fn one_icon_pass_lists_the_apps_folder_once() {
        let listing = || vec![
            ("Calculator".to_string(), "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".to_string()),
            ("Claude".to_string(), "Claude_pzs8!Claude".to_string()),
            ("Skydive".to_string(), "OpenAI.Codex_pzs8!Skydive".to_string()),
            ("ChatGPT".to_string(), "OpenAI.Codex_pzs8!App".to_string()),
        ];
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let asks: [(&str, &str, &[&str]); 4] = [
            ("claude_pzs8", "", &["claude"]),
            ("microsoft.windowscalculator_8wekyb3d8bbwe", "", &[]),
            ("whatsapp_cv1g", "", &[]),
            ("openai.codex_pzs8", "", &[]),
        ];
        let ids: AppIds = RefCell::new(None);
        let unshared: Vec<_> = asks.iter().map(|&(f, known, n)| family_app_id(&ids, f, known, &names(n), listing)).collect();
        assert_eq!(unshared, [Some("Claude_pzs8!Claude".to_string()), Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".to_string()), None, Some("OpenAI.Codex_pzs8!App".to_string())]);

        let calls = Cell::new(0);
        let shared = with_app_ids(&ids, || asks.iter().map(|&(f, known, n)| family_app_id(&ids, f, known, &names(n), || { calls.set(calls.get() + 1); listing() })).collect::<Vec<_>>());
        assert_eq!(shared, unshared);
        assert_eq!(calls.get(), 1, "four lookups, one listing");
        assert!(ids.borrow().is_none(), "the pass forgets the listing");
        family_app_id(&ids, "claude_pzs8", "", &names(&["claude"]), || { calls.set(calls.get() + 1); listing() });
        assert_eq!(calls.get(), 2, "after the pass a lookup lists again: apps are installed and removed");
    }

    /// The shell can pump messages while it lists or draws: a pass started inside one joins it, and a lookup made
    /// while the listing is under way neither panics on the borrow nor ends the outer pass early.
    #[test]
    fn a_nested_icon_pass_joins_the_outer_one() {
        let ids: AppIds = RefCell::new(None);
        let calls = Cell::new(0);
        let list = || { calls.set(calls.get() + 1); vec![("App".to_string(), "a_x!App".to_string())] };
        with_app_ids(&ids, || {
            let inner = family_app_id(&ids, "a_x", "", &[], || {
                assert_eq!(with_app_ids(&ids, || family_app_id(&ids, "a_x", "", &[], list)), Some("a_x!App".to_string()));
                list()
            });
            assert_eq!(inner, Some("a_x!App".to_string()));
            assert!(ids.borrow().is_some(), "the inner pass must not end the outer one");
            assert_eq!(family_app_id(&ids, "a_x", "", &[], list), Some("a_x!App".to_string()));
        });
        assert_eq!(calls.get(), 2, "the re-entrant lookup and the outer one listed; later lookups shared");
        assert!(ids.borrow().is_none());
    }

    #[test]
    fn shell_and_file_manager_roots_skip_descendant_sweep() {
        assert!(!may_sweep_descendants(r"c:\windows\explorer.exe", false));
        assert!(!may_sweep_descendants(r"c:\program files\winrust\rust-explorer.exe", false));
        assert!(!may_sweep_descendants(r"c:\custom\shell.exe", true));
        assert!(may_sweep_descendants(r"c:\program files\google\chrome\application\chrome.exe", false));
        assert!(may_sweep_descendants(r"c:\windows\system32\notepad.exe", false));
        assert!(may_sweep_descendants(r"c:\users\dev\appdata\local\programs\microsoft vs code\code.exe", false));
    }

}
