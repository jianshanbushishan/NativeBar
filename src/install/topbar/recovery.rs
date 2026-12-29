//! Cross-process recovery can restore WinRust logon policy, never replay XML,
//! registry commands or executable paths taken from a serialized record.
use super::*;
use put::{Desktop, Journal};
use winrust_common::task::TopbarMode;

fn invalid() -> String {
    t!("Проверьте пользователя и запись восстановления", "Check the signed-in user and recovery record", zh: "请检查登录用户和恢复记录").into()
}

#[derive(Clone, Copy)]
pub(super) struct Startup {
    running: bool,
    task: u8,
    run: u8,
}

impl Startup {
    fn capture(item: &Component, sid: &str) -> Result<Self, String> {
        let task = match &item.task {
            None => 0,
            Some(t) if !t.existed() => 1,
            Some(t) => match t.mode(&item.exe, sid).ok_or_else(invalid)? {
                TopbarMode::Standard => 2,
                TopbarMode::LegacyHighest => 3,
                TopbarMode::Administrator => 4,
            },
        };
        let run = match &item.run {
            None => 0,
            Some((kind, value)) => 1 + (kind == "REG_EXPAND_SZ") as u8 * 2 + value.starts_with('"') as u8,
        };
        Ok(Self { running: item.was_running, task, run })
    }

    fn read(data: &[u8]) -> Result<Self, String> {
        match data {
            [running @ 0..=1, task @ 0..=4, run @ 0..=4] => Ok(Self { running: *running == 1, task: *task, run: *run }),
            _ => Err(invalid()),
        }
    }

    pub(super) fn restore(self, item: &Component) -> Result<(), String> {
        let now = Self::capture(item, &task_sid())?;
        if self.task != 0 && now.task != self.task {
            if now.task == 0 { return Err(invalid()); }
            if self.task == 1 {
                crate::task::delete(item.name)?;
            } else {
                // Legacy highest is not an explicit administrator opt-in.
                let admin = item.name == "topbar" && self.task == 4;
                user_task(item.name, &item.exe, "", admin, crate::task::When::Logon)?;
            }
        }
        if now.run == self.run { return Ok(()); }
        if self.run == 0 { return reg_del_val(RUN_KEY, item.name); }
        let exe = item.exe.display();
        let value = if self.run.is_multiple_of(2) { format!("\"{exe}\"") } else { exe.to_string() };
        i18n::reg::set_str_err(RUN_KEY, item.name, &value, self.run >= 3)
            .map_err(|rc| std::io::Error::from_raw_os_error(rc as i32).to_string())
    }
}

impl BarDesktop {
    pub(super) fn serialize(&self) -> Result<Vec<u8>, String> {
        let sid = task_sid();
        if !i18n::reg::valid_sid(&sid) { return Err(invalid()); }
        let mut bytes = sid.as_bytes().to_vec();
        bytes.push(0);
        for item in [&self.bar, &self.guard] {
            let startup = Startup::capture(item, &sid)?;
            bytes.extend([startup.running as u8, startup.task, startup.run]);
        }
        if let Some(profile) = &self.profile { bytes.extend(profile.record()?); }
        Ok(bytes)
    }

    /// Uninstall is forward-only. Repeating any prefix must leave unrelated
    /// files, processes, tasks, and optional user settings untouched.
    fn finish_remove(&mut self, record: &Journal) -> Result<(), String> {
        let dir = bar_dir();
        record.finish_removal(&dir, &program_files(), || self.unregister(),
            || super::super::owned::remove(&dir, &tool_files("topbar")?))
    }

    fn unregister(&mut self) -> Result<(), String> {
        self.stop()?;
        if self.bar.exe.is_file() && !crate::trial_live::stock_restored() { self.restore_desktop()?; }
        winrust_common::settings::ensure_explorer_shell();
        for item in [&self.guard, &self.bar] {
            if item.task.as_ref().ok_or_else(invalid)?.existed() { crate::task::delete(item.name)?; }
            if item.run.is_some() { reg_del_val(RUN_KEY, item.name)?; }
        }
        Ok(())
    }
}

pub(super) fn remove() -> Result<(), String> {
    let dir = bar_dir();
    super::super::owned::plain_dir(&dir)?;
    let mut desktop = BarDesktop::capture(&dir)?;
    if desktop.bar.task.is_none() || desktop.guard.task.is_none() {
        return Err(t!("Включите планировщик и повторите удаление", "Start Task Scheduler and retry uninstall", zh: "请启动计划任务服务后重试卸载").into());
    }
    let record = Journal { intent: put::Intent::Remove, original: put::snapshot(&dir)?, payload: [None; 2], desktop: desktop.serialize()?, committed: false };
    record.publish(&program_files())?;
    desktop.finish_remove(&record)
}

pub(in crate::install) fn recover(record: Journal) -> Result<(), String> {
    let dir = bar_dir();
    super::super::owned::plain_dir(&dir)?;
    if record.committed {
        return record.cleanup(&dir, &program_files());
    }
    let sid = task_sid();
    if !i18n::reg::valid_sid(&sid) { return Err(invalid()); }
    let data = record.desktop.strip_prefix(sid.as_bytes()).and_then(|b| b.strip_prefix(&[0])).ok_or_else(invalid)?;
    let (items, settings) = data.split_at_checked(6).ok_or_else(invalid)?;
    let bar = Startup::read(&items[..3])?;
    let guard = Startup::read(&items[3..])?;
    let mut desktop = BarDesktop::capture(&dir)?;
    if record.intent == put::Intent::Remove { return desktop.finish_remove(&record); }
    desktop.recovery = Some([bar, guard]);
    desktop.verifying = true;
    desktop.bar.was_running = bar.running;
    desktop.guard.was_running = guard.running;
    if !settings.is_empty() { desktop.profile = Some(InstallProfile::from_record(settings)?); }
    record.rollback(&dir, &mut desktop, true)?;
    if !settings.is_empty() { i18n::style::broadcast(); }
    Ok(())
}
