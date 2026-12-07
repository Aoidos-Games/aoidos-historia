//! 验证外部剧本来源并把工坊改动叠加到已验证的内容快照。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use historia_core::Id;
use historia_luau::{PackageSources, Scenario, load_with_sources, source_digest};

use super::{Draft, WorkshopError, validate_entry_and_session};

/// 当前来源文件的内容摘要或阻止读取的诊断。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceFingerprint(Result<String, String>);

/// 读取指定场景加载所用文件的摘要。`scene` 为空时读取 `default_scene`。
/// 保存、替换和删除均可改变摘要。
pub fn source_fingerprint(path: &Path, scene: Option<&Id>) -> SourceFingerprint {
    SourceFingerprint(source_digest(path, scene).map_err(|error| error.to_string()))
}

/// 一次外部来源检查的结果。
pub enum SourceCheck {
    Unchanged,
    ChangedDuringCheck,
    Complete {
        fingerprint: SourceFingerprint,
        // Luau 错误留在创建 VM 的线程，向工坊返回可显示的诊断。
        result: Result<Arc<VerifiedSource>, String>,
    },
}

/// 检查外部来源，仅在内容变化或手动请求时验证完整剧本。
pub fn check_source(
    path: &Path,
    scene: Option<&Id>,
    previous: Option<&SourceFingerprint>,
    force: bool,
) -> SourceCheck {
    let before = source_fingerprint(path, scene);
    if !force && previous == Some(&before) {
        return SourceCheck::Unchanged;
    }
    let loaded = load_with_sources(path, scene);
    let result = match loaded.as_ref() {
        Ok((scenario, _)) => {
            validate_entry_and_session(scenario, path).map_err(|error| error.technical_detail())
        }
        Err(error) => Err(error.to_string()),
    };
    let after = source_fingerprint(path, scene);
    if before != after
        || loaded
            .as_ref()
            .is_ok_and(|(scenario, _)| after.0.as_deref().ok() != Some(scenario.content_digest()))
    {
        return SourceCheck::ChangedDuringCheck;
    }
    SourceCheck::Complete {
        fingerprint: after,
        result: result
            .and_then(|()| loaded.map_err(|error| error.to_string()))
            .map(|(scenario, sources)| Arc::new(VerifiedSource::new(scenario, sources))),
    }
}

/// 经正式包、脚本和会话入口验证的只读内容。
pub struct VerifiedSource {
    scenario: Arc<Scenario>,
    draft: Draft,
}

impl VerifiedSource {
    fn new(scenario: Scenario, sources: PackageSources) -> Self {
        let scenario = Arc::new(scenario);
        let draft = Draft::from_scenario(Arc::clone(&scenario), sources);
        Self { scenario, draft }
    }

    /// 返回从本次来源内容读取的初始表单。
    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    /// 将作者相对于打开时草稿所做的改动应用到当前来源，并准备独立的试玩内容。
    ///
    /// # Errors
    /// 合成后的包或 Luau 入口无法加载时返回错误。
    pub fn prepare_preview(
        &self,
        opened: &Draft,
        edited: &Draft,
    ) -> Result<Arc<Scenario>, WorkshopError> {
        let (merged, changed) = self.merge_draft(opened, edited);
        if changed {
            merged.prepare_preview()
        } else {
            Ok(Arc::clone(&self.scenario))
        }
    }

    /// 发布最新来源与表单改动，并在提交前检查来源是否仍是本次校验的内容。
    ///
    /// # Errors
    /// 来源在发布期间变化、目标冲突或合成包无法通过校验时返回错误。
    pub fn publish(
        &self,
        opened: &Draft,
        edited: &Draft,
        catalog: &Path,
        official: Option<&Path>,
        path: &Path,
    ) -> Result<PathBuf, WorkshopError> {
        let (merged, _) = self.merge_draft(opened, edited);
        merged.publish_candidate(catalog, official, || {
            if source_fingerprint(path, Some(&self.scenario.scene_id))
                .0
                .as_deref()
                .ok()
                == Some(self.scenario.content_digest())
            {
                Ok(())
            } else {
                Err(WorkshopError::SourceChanged(path.to_path_buf()))
            }
        })
    }

    fn merge_draft(&self, opened: &Draft, edited: &Draft) -> (Draft, bool) {
        let mut merged = self.draft.clone();
        let mut changed = false;
        macro_rules! overlay {
            ($($field:ident),+ $(,)?) => {$(
                if edited.$field != opened.$field && edited.$field != merged.$field {
                    merged.$field = edited.$field.clone();
                    changed = true;
                }
            )+};
        }
        overlay!(id, version, title, scene);
        if merged.can_edit_story() {
            overlay!(
                opening,
                left_option,
                right_option,
                left_ending,
                right_ending
            );
        }
        (merged, changed)
    }
}
