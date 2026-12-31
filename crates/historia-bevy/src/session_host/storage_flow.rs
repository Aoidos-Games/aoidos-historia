//! 后台读写槽位，只有精确匹配的剧本通过校验后才发布恢复后的会话。

use super::{Action, Host, Launch, Operation, SaveNotice, UiLocale};
use crate::navigation::Page;
use crate::scenario_source::LocalScenarios;
use crate::storage::{
    RecoveryMode, SaveIdentity, SaveRequest, SaveSummary, SaveTarget, SessionId, Slot, Storage,
};
use historia_luau::{PackageError, Scenario, load_scene};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) struct Saved {
    notice: SaveNotice,
    summary: SaveSummary,
}

pub(super) struct SaveConfirmation {
    pub slot: Slot,
    pub target: SaveTarget,
    mode: Option<RecoveryMode>,
}

impl SaveConfirmation {
    pub(super) fn mode(&self) -> Option<RecoveryMode> {
        self.mode
    }
}

impl Host {
    /// 恢复需要先选择方式，再确认一次。错误阶段的动作不消费本次检查结果。
    pub(super) fn respond_to_save(&mut self, action: &Action) -> Option<Result<(), String>> {
        let Operation::Confirming(confirmation) = &mut self.operation else {
            return None;
        };
        match (&confirmation.target, confirmation.mode, action) {
            (_, _, Action::CancelSave) => {
                self.operation = Operation::Idle;
                Some(Ok(()))
            }
            (SaveTarget::Recovery(_), None, Action::SelectRecovery(mode)) => {
                confirmation.mode = Some(*mode);
                Some(Ok(()))
            }
            (SaveTarget::Ordinary { .. }, None, Action::ConfirmSave)
            | (SaveTarget::Recovery(_), Some(_), Action::ConfirmSave) => {
                let Operation::Confirming(confirmation) = std::mem::take(&mut self.operation)
                else {
                    return None;
                };
                Some(self.confirm_save(*confirmation))
            }
            _ => None,
        }
    }

    pub(super) fn inspect_slot(&mut self, slot: Slot) -> Result<(), String> {
        let locale = self.ui_locale();
        if self.is_preview() || self.active.is_none() {
            return Err(locale.cannot_save_session_error());
        }
        let storage = self.storage()?;
        self.save.notice = None;
        self.operation = Operation::inspect(locale, move || {
            let target = storage
                .inspect(slot)
                .map_err(|error| locale.storage_error(&error))?;
            Ok(SaveConfirmation {
                slot,
                target,
                mode: None,
            })
        })?;
        Ok(())
    }

    fn confirm_save(&mut self, confirmation: SaveConfirmation) -> Result<(), String> {
        let locale = self.ui_locale();
        let storage = self.storage()?;
        let active = self
            .active
            .as_ref()
            .ok_or_else(|| locale.no_active_session_error())?;
        let slot = confirmation.slot;
        let (expected_revision, expected_file, recovery) = match confirmation.target {
            SaveTarget::Ordinary { previous, file } => {
                (previous.map(|summary| summary.revision), file, None)
            }
            SaveTarget::Recovery(ticket) => {
                let mode = confirmation
                    .mode
                    .ok_or_else(|| locale.no_pending_save_error())?;
                (None, None, Some((ticket, mode)))
            }
        };
        let source = active.simulation.checkpoint_source();
        let session_id = active.session_id.clone();
        let source_hint = active.source_hint.clone();
        let identity = SaveIdentity {
            id: active.scenario.id.clone(),
            version: active.scenario.version.clone(),
            scene: active.scenario.scene_id.clone(),
            digest: active.scenario.content_digest().to_owned(),
        };
        self.operation = Operation::write(locale, move || {
            let checkpoint = source
                .request()
                .map_err(|_| locale.simulation_stopped_error())?
                .recv()
                .map_err(|_| locale.simulation_stopped_error())?;
            let session_id = session_id
                .map_or_else(SessionId::new, Ok)
                .map_err(|error| locale.storage_error(&error))?;
            let request = SaveRequest {
                slot,
                expected_revision,
                expected_file,
                session_id,
                identity,
                checkpoint,
                source_hint,
            };
            let (summary, archive) = match recovery {
                Some((ticket, mode)) => storage.recover(request, *ticket, mode),
                None => storage.save(request).map(|summary| (summary, None)),
            }
            .map_err(|error| locale.storage_error(&error))?;
            Ok(Saved {
                notice: SaveNotice { slot, archive },
                summary,
            })
        })?;
        Ok(())
    }

    pub(super) fn publish_saved(&mut self, Saved { notice, summary }: Saved) -> Page {
        if let Some(active) = &mut self.active {
            active.session_id = Some(summary.session_id.clone());
        }
        // 菜单保留最近一次扫描的结果，成功保存后只刷新刚提交的槽位。
        if let Some((_, status)) = self
            .save
            .slots
            .iter_mut()
            .find(|(id, _)| *id == notice.slot)
        {
            *status = Ok(Some(summary));
        }
        self.save.notice = Some(notice);
        Page::InSession
    }

    pub(super) fn restore_slot(&mut self, slot: Slot) -> Result<Page, String> {
        let locale = self.ui_locale();
        let storage = self.storage()?;
        let source = self.source.clone();
        self.start_session(move || {
            let saved = storage
                .load(slot)
                .map_err(|error| locale.storage_error(&error))?
                .ok_or_else(|| locale.empty_save_slot_error(slot))?;
            let (scenario, source_hint) = load_saved_scenario(&source, &saved.summary, locale)?;
            Ok(Launch::Restored {
                scenario: Arc::new(scenario),
                checkpoint: Box::new(saved.checkpoint),
                session_id: saved.summary.session_id,
                source_hint,
            })
        })
    }

    fn storage(&self) -> Result<Storage, String> {
        self.save
            .storage
            .clone()
            .ok_or_else(|| self.ui_locale().missing_save_directory_error())
    }
}

fn load_saved_scenario(
    source: &LocalScenarios,
    saved: &SaveSummary,
    locale: UiLocale,
) -> Result<(Scenario, PathBuf), String> {
    let expected = &saved.identity;
    let mut conflict = None;
    let mut located = None;
    for candidate in source.discover() {
        let summary = match candidate {
            Ok(summary) => summary,
            Err(error) => {
                if error.conflict.as_ref().is_some_and(|(id, version, scene)| {
                    id == &expected.id && version == &expected.version && scene == &expected.scene
                }) {
                    tracing::warn!(error = %error.error, scenario = %expected.id, scene = %expected.scene, "saved scenario has conflicting installed versions");
                    conflict = Some(locale.package_error(&error.error));
                }
                continue;
            }
        };
        if summary.id != expected.id
            || summary.version != expected.version
            || summary.scene_id != expected.scene
        {
            continue;
        }
        located = Some(summary.root.clone());
        match load_matching(&summary.root, expected, locale)? {
            InstalledMatch::Exact(matched) => return Ok(*matched),
            InstalledMatch::DigestMismatch(path) => {
                return Err(locale.mismatched_saved_scenario_error(
                    &expected.id,
                    &expected.version,
                    &expected.scene,
                    &path,
                ));
            }
            InstalledMatch::Other => {}
        }
    }
    if let Some(conflict) = conflict {
        return Err(conflict);
    }
    if let Some(path) = saved
        .source_hint
        .as_deref()
        .filter(|path| path.is_absolute() && LocalScenarios::may_exist(path))
    {
        match load_matching(path, expected, locale)? {
            InstalledMatch::Exact(matched) => return Ok(*matched),
            InstalledMatch::DigestMismatch(canonical) => {
                located = Some(canonical);
            }
            InstalledMatch::Other => {
                located = Some(path.to_path_buf());
            }
        }
    }
    if let Some(path) = located {
        return Err(locale.mismatched_saved_scenario_error(
            &expected.id,
            &expected.version,
            &expected.scene,
            &path,
        ));
    }
    Err(locale.missing_saved_scenario_error(&expected.id, &expected.version, &expected.scene))
}

enum InstalledMatch {
    Exact(Box<(Scenario, PathBuf)>),
    DigestMismatch(PathBuf),
    Other,
}

fn load_matching(
    path: &Path,
    expected: &SaveIdentity,
    locale: UiLocale,
) -> Result<InstalledMatch, String> {
    let report = |error: PackageError| {
        tracing::warn!(%error, scenario = %expected.id, scene = %expected.scene, "saved scenario package could not be loaded");
        locale.package_error(&error)
    };
    let canonical = path.canonicalize().map_err(|source| {
        report(PackageError::Io {
            path: path.to_path_buf(),
            source,
        })
    })?;
    let scenario = load_scene(&canonical, Some(&expected.scene)).map_err(report)?;
    if scenario.id != expected.id
        || scenario.scene_id != expected.scene
        || scenario.version != expected.version
    {
        return Ok(InstalledMatch::Other);
    }
    if scenario.content_digest() == expected.digest {
        Ok(InstalledMatch::Exact(Box::new((scenario, canonical))))
    } else {
        Ok(InstalledMatch::DigestMismatch(canonical))
    }
}
