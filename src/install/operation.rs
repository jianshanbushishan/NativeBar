//! Keep the original user intent through every asynchronous boundary.
//! Lock order: operation, optional trial profile, legacy installer file, settings.
use super::*;
use winrust_common::profile::WorkspacePreset;
pub(crate) use winrust_common::install::{Operation, recovery_pending};
pub(crate) type InstalledPair = put::Pair;

pub(crate) fn begin_operation() -> Result<Operation, String> {
    let guard = Operation::acquire()?;
    require_clean()?;
    Ok(guard)
}

pub(crate) fn require_clean() -> Result<(), String> {
    if recovery_pending() {
        return Err(t!("Сначала выполните plugin-launcher recover", "Run plugin-launcher recover first", zh: "请先执行 plugin-launcher recover").into());
    }
    Ok(())
}

pub(crate) enum InstallPlan {
    Fresh,
    Profile(Option<WorkspacePreset>),
    Update(Option<bool>),
}

impl InstallPlan {
    pub(super) fn intent(&self) -> put::Intent {
        match self {
            Self::Update(_) => put::Intent::Update,
            Self::Profile(None) => put::Intent::Promote,
            _ => put::Intent::Install,
        }
    }

    pub(super) fn validate(&self, name: &str) -> Result<InstalledPair, String> {
        let dir = bar_dir();
        owned::plain_dir(&dir)?;
        let pair = put::snapshot(&dir)?;
        if self.intent() == put::Intent::Install && crate::trial_live::active_trial_remaining().is_some() {
            return Err(t!("Проверьте песочницу", "Review the existing trial in Setup", zh: "请先在安装器中处理已有试用").into());
        }
        if !self.intent().accepts(pair[0].is_some())
            || matches!(self, Self::Update(Some(stale)) if *stale != crate::update::StaleCheck::new().is_stale(name)) {
            return Err(changed());
        }
        Ok(pair)
    }
}

pub(super) fn changed() -> String {
    t!("Установка изменилась. Обновите состояние.", "Installation changed. Refresh and retry.", zh: "安装状态已改变，请刷新后重试。").into()
}

pub(crate) fn install_plugin(i: usize) -> Result<String, String> {
    install_locked(&begin_operation()?, i, InstallPlan::Fresh)
}

pub(crate) fn update_plugin(i: usize, stale: Option<bool>) -> Result<String, String> {
    install_locked(&begin_operation()?, i, InstallPlan::Update(stale))
}

pub(crate) fn install_profile(operation: &Operation, preset: Option<WorkspacePreset>) -> Result<String, String> {
    let result = install_locked(operation, 0, InstallPlan::Profile(preset));
    if result.is_ok() { i18n::style::broadcast(); }
    result
}

pub(crate) fn recover_install() -> Result<String, String> {
    let _operation = Operation::acquire()?;
    let _legacy = topbar::operation_lock()?;
    let _reset = ResetPhase;
    let root = program_files();
    let record = put::Journal::load(&root)?;
    if record.is_none() && !recovery_pending() {
        return Ok(t!("Восстановление не требуется", "No recovery is pending", zh: "没有需要恢复的操作").into());
    }
    set_phase(InstallPhase::Restoring);
    if let Some(record) = record {
        init()?;
        topbar::recover(record).inspect_err(|e| log(&format!("recovery: {e}")))?;
    }
    put::Journal::discard_unpublished(&root)?;
    owned::discard_stage(&root)?;
    Ok(t!("Восстановление завершено", "Recovery completed", zh: "恢复完成").into())
}
