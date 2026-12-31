//! Opens Windows Settings (`ms-settings:...`) and checks Explorer shell readiness.
mod explorer;

/// NativeBar created this volatile marker to suppress an autostart pass.
pub const AUTOSTART_SUPPRESSED: &str = "NativeBarSuppressed";

pub use explorer::{
    ensure_explorer_shell, explorer_comes, explorer_ready, explorer_shell,
    mark_autostart_done, wait_for_explorer,
};

use std::process::Command;

/// Opens a Windows Settings URI (`ms-settings:...`) via explorer.exe so it runs with the user's normal token.
pub fn open(uri: &str) {
    let uri = uri.to_string();
    let _ = std::thread::Builder::new().spawn(move || {
        let _ = Command::new(crate::launch::system_program("explorer.exe")).arg(&uri).status();
    });
}
