//! Native Win32 registry helpers for the installer (replaces shelling out to reg.exe).
use crate::*;

fn reg_err(op: &str, key: &str, name: &str, rc: u32) -> String {
    let os = std::io::Error::from_raw_os_error(rc as i32);
    let mut e = if name.is_empty() { format!("reg {op} {key}: {os}") } else { format!("reg {op} {key} /v {name}: {os}") };
    if op == "add" && key.contains("Image File Execution Options") {
        e.push('\n');
        e.push_str(ifeo_refusal_hint());
    }
    e
}

pub(crate) fn reg_add_str(key: &str, name: &str, data: &str) -> Result<(), String> {
    i18n::reg::set_str_err(key, name, data, false).map_err(|rc| reg_err("add", key, name, rc))
}

pub(crate) fn reg_del_val(key: &str, name: &str) -> Result<(), String> {
    i18n::reg::delete_existing_value(key, name).map(|_| ()).map_err(|rc| reg_err("delete", key, name, rc))
}

pub(crate) fn reg_del_tree(key: &str) -> Result<(), String> {
    i18n::reg::delete_tree(key).map_err(|rc| reg_err("delete", key, "", rc))
}
