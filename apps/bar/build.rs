use std::path::Path;

fn rerun_on_rs(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            rerun_on_rs(&p);
        } else if p.extension().is_some_and(|e| e == "rs") {
            println!("cargo:rerun-if-changed={}", p.display());
        }
    }
}

fn workspace_version() -> String {
    println!("cargo:rerun-if-changed=../../Cargo.toml");
    if let Ok(toml) = std::fs::read_to_string("../../Cargo.toml") {
        let mut in_pkg = false;
        for line in toml.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                in_pkg = trimmed == "[package]";
                continue;
            }
            if in_pkg && let Some(rest) = trimmed.strip_prefix("version") {
                if let Some(val) = rest.trim_start().strip_prefix('=') {
                    let v = val.trim().trim_matches('"');
                    if !v.is_empty() {
                        return format!("v{v}");
                    }
                }
            }
        }
    }
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

#[cfg(windows)]
fn local_build_time() -> String {
    #[repr(C)]
    struct SystemTime {
        year: u16, month: u16, dow: u16, day: u16,
        hour: u16, min: u16, sec: u16, ms: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(st: *mut SystemTime);
    }
    let mut st = SystemTime { year: 0, month: 0, dow: 0, day: 0, hour: 0, min: 0, sec: 0, ms: 0 };
    unsafe { GetLocalTime(&mut st) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", st.year, st.month, st.day, st.hour, st.min)
}

#[cfg(not(windows))]
fn local_build_time() -> String {
    "unknown".to_string()
}

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.ico");
    rerun_on_rs(Path::new("src"));
    println!("cargo:rerun-if-changed=src/poetry_data.tsv");
    println!("cargo:rustc-env=NATIVEBAR_VERSION={}", workspace_version());
    println!("cargo:rustc-env=NATIVEBAR_BUILD_TIME={}", local_build_time());
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_optional().unwrap();
    // wlanapi.dll only on first use: Windows Server without the Wireless LAN Service has none, and a missing import
    // stopped the exe before main (#390). Every Wlan* call asks nativebar_common::wlan_api() first.
    // /DELAYLOAD is an MSVC linker flag: the GNU toolchain has no delayimp, so there the DLLs are ordinary imports.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rerun-if-changed=nativebar.manifest");
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("nativebar.manifest");
        println!("cargo:rustc-link-arg-bin=NativeBar=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin=NativeBar=/MANIFESTINPUT:{}", manifest.display());
        println!("cargo:rustc-link-arg-bin=NativeBar=/DELAYLOAD:wlanapi.dll");
        // The graphics backend, file chooser and device panels are optional paths.
        // Keep their DLL initialization out of the default GDI Start menu launch.
        for dll in ["d2d1", "dwrite", "setupapi", "comdlg32", "iphlpapi", "version", "bluetoothapis", "dxva2"] {
            println!("cargo:rustc-link-arg-bin=NativeBar=/DELAYLOAD:{dll}.dll");
        }
        println!("cargo:rustc-link-arg=delayimp.lib");
    }
}
