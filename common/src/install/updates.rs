//! Version parsing and fullscreen/busy desktop state check (purely local, no networking).

/// True when the active desktop is in a fullscreen game/app, busy, or presenting.
pub fn is_fullscreen_or_busy() -> bool {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHQueryUserNotificationState(state: *mut i32) -> i32;
    }
    let mut state: i32 = 0;
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    if hr != 0 {
        return false;
    }
    // 2 = QUNS_BUSY, 3 = QUNS_RUNNING_D3D_FULL_SCREEN, 4 = QUNS_PRESENTATION_MODE
    matches!(state, 2..=4)
}

/// `"v0.7.12"` -> `Some(vec![0, 7, 12])`. Strictly numeric dot-separated components; optional single leading `v`/`V`.
pub fn parse_ver(s: &str) -> Option<Vec<u32>> {
    let body = s.strip_prefix('v').or_else(|| s.strip_prefix('V')).unwrap_or(s);
    if body.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for part in body.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts.push(part.parse().ok()?);
    }
    Some(parts)
}
