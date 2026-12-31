//! 后台读写槽位，只有精确匹配的剧本通过校验后才发布恢复后的会话。

use super::{Action, Active, Host, Loaded, ScriptDiagnostic, UiLocale};
use crate::navigation::Page;
use crate::scenario_source::LocalScenarios;
use crate::storage::{
    LoadedSave, RecoveryMode, SaveIdentity, SaveRequest, SaveSummary, SaveTarget, SessionId, Slot,
    Storage,
};
use historia_luau::{PackageError, Scenario, Script, load_scene};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) struct SaveConfirmation {
    pub slot: Slot,
    pub target: SaveTarget,
    pub mode: Option<RecoveryMode>,
}

impl SaveConfirmation {
    /// 选择恢复方式和最终确认是两个独立动作。此前界面遗留的按钮不能跳过其中一步。
    pub(super) fn accepts(&self, action: &Action) -> bool {
        matches!(
            (&self.target, self.mode, action),
            (_, _, Action::CancelSave)
                | (SaveTarget::Ordinary { .. }, None, Action::ConfirmSave)
                | (SaveTarget::Recovery(_), None, Action::SelectRecovery(_))
                | (SaveTarget::Recovery(_), Some(_), Action::ConfirmSave)
        )
    }
}

impl Host {
    pub(super) fn inspect_slot(&mut self, slot: Slot) -> Result<(), String> {
        let locale = self.ui_locale();
        if self.is_preview() || self.active.is_none() {
            return Err(locale.cannot_save_session_error());
        }
        let storage = self.storage()?;
        self.save.clear_session();
        self.spawn(move || {
            let target = storage
                .inspect(slot)
                .map_err(|error| locale.storage_error(&error))?;
            Ok(Loaded::SaveInspected(SaveConfirmation {
                slot,
                target,
                mode: None,
            }))
        })
    }

    pub(super) fn confirm_save(&mut self) -> Result<(), String> {
        let locale = self.ui_locale();
        let storage = self.storage()?;
        let active = self
            .active
            .as_ref()
            .ok_or_else(|| locale.no_active_session_error())?;
        let confirmation = self
            .save
            .confirmation
            .take()
            .ok_or_else(|| locale.no_pending_save_error())?;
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
        let checkpoint = active.session.checkpoint();
        let session_id = active.session_id.clone();
        let source_hint = active.source_hint.clone();
        let identity = SaveIdentity {
            id: active.scenario.id.clone(),
            version: active.scenario.version.clone(),
            scene: active.scenario.scene_id.clone(),
            digest: active.scenario.content_digest().to_owned(),
        };
        self.spawn(move || {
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
            Ok(Loaded::Saved {
                slot,
                summary,
                archive,
            })
        })
    }

    pub(super) fn restore_slot(&mut self, slot: Slot) -> Result<Page, String> {
        let locale = self.ui_locale();
        let storage = self.storage()?;
        let source = self.source.clone();
        self.start(move || {
            let saved = storage
                .load(slot)
                .map_err(|error| locale.storage_error(&error))?
                .ok_or_else(|| locale.empty_save_slot_error(slot))?;
            let (scenario, source_hint) = load_saved_scenario(&source, &saved.summary, locale)?;
            Ok(Loaded::Restored {
                scenario: Arc::new(scenario),
                saved: Box::new(saved),
                source_hint: Some(source_hint),
            })
        })
    }

    pub(super) fn publish_restore(
        &mut self,
        scenario: Arc<Scenario>,
        saved: LoadedSave,
        source_hint: Option<PathBuf>,
    ) -> Result<Page, String> {
        let locale = self.ui_locale();
        let script = Script::new(&scenario).map_err(|error| {
            tracing::warn!(%error, scenario = %scenario.id, "saved scenario script could not be initialized");
            locale.script_error(&ScriptDiagnostic::from(&error))
        })?;
        let session = scenario
            .restore_session(saved.checkpoint)
            .map_err(|error| {
                tracing::warn!(%error, scenario = %scenario.id, "session could not be restored");
                locale.domain_error(&error)
            })?;
        self.active = Some(Active {
            scenario,
            script,
            session,
            session_id: Some(saved.summary.session_id),
            source_hint,
        });
        self.started();
        self.clock.stop_and_clear();
        Ok(Page::InSession)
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
