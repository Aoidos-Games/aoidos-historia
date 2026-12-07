//! 在工坊编辑期间合并来源变更并后台校验最新候选。

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use historia_core::Id;
use historia_luau::Scenario;
use historia_workshop::{
    Draft, SourceCheck, SourceFingerprint, VerifiedSource, WorkshopError, check_source,
    source_fingerprint,
};

const POLL_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum SourceStatus {
    Checking,
    Valid,
    Invalid(SourceIssue),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum SourceIssue {
    Validation(String),
    WorkerExited,
    WorkerStart(String),
}

pub(super) struct SourceWatch {
    pub(super) path: PathBuf,
    scene: Option<Id>,
    pub(super) opened: Option<Draft>,
    pub(super) status: SourceStatus,
    fingerprint: Option<SourceFingerprint>,
    verified: Option<Arc<VerifiedSource>>,
    pending: Option<Mutex<Receiver<SourceCheck>>>,
    requested: bool,
    check_after: Instant,
    poll_interval: Duration,
}

impl SourceWatch {
    pub(super) fn new(path: PathBuf, scene: Option<Id>) -> Self {
        Self {
            path,
            scene,
            opened: None,
            status: SourceStatus::Checking,
            fingerprint: None,
            verified: None,
            pending: None,
            requested: true,
            check_after: Instant::now(),
            poll_interval: POLL_INTERVAL,
        }
    }

    #[cfg(test)]
    pub(super) fn set_poll_interval(&mut self, interval: Duration) {
        self.poll_interval = interval;
        self.check_after = Instant::now();
    }

    pub(super) fn request_check(&mut self) {
        self.requested = true;
        self.check_after = Instant::now();
        self.status = SourceStatus::Checking;
    }

    pub(super) fn watch_on_resume(&mut self) {
        if self.watches_files() {
            if self.pending.is_some() {
                self.request_check();
            } else {
                self.check_after = Instant::now();
            }
        }
    }

    pub(super) fn has_fallback(&self) -> bool {
        self.verified.is_some()
    }

    fn watches_files(&self) -> bool {
        self.opened
            .as_ref()
            .is_none_or(|draft| !draft.can_edit_story())
            || self
                .verified
                .as_ref()
                .is_none_or(|verified| !verified.draft().can_edit_story())
    }

    // 只有当前请求的稳定结果可结束显式检查或解除发布与试玩等待。
    pub(super) fn poll(&mut self) -> bool {
        if let Some(changed) = self.poll_pending() {
            return changed;
        }
        if Instant::now() < self.check_after || (!self.requested && !self.watches_files()) {
            return false;
        }
        self.spawn_check()
    }

    fn poll_pending(&mut self) -> Option<bool> {
        let receiver = self.pending.as_mut()?;
        let received = match receiver.get_mut() {
            Ok(receiver) => receiver.try_recv(),
            Err(_) => Err(TryRecvError::Disconnected),
        };
        if matches!(received, Err(TryRecvError::Empty)) {
            return Some(false);
        }
        self.pending = None;
        if self.requested {
            return None;
        }
        Some(self.handle_check_result(received))
    }

    fn handle_check_result(&mut self, received: Result<SourceCheck, TryRecvError>) -> bool {
        self.check_after = Instant::now() + self.poll_interval;
        match received {
            Ok(SourceCheck::Unchanged) => false,
            Ok(SourceCheck::ChangedDuringCheck) => {
                self.requested = true;
                self.status = SourceStatus::Checking;
                false
            }
            Ok(SourceCheck::Complete {
                fingerprint,
                result,
            }) => {
                self.fingerprint = Some(fingerprint);
                match result {
                    Ok(verified) => {
                        self.opened.get_or_insert_with(|| verified.draft().clone());
                        self.verified = Some(verified);
                        self.status = SourceStatus::Valid;
                    }
                    Err(error) => {
                        self.status = SourceStatus::Invalid(SourceIssue::Validation(error))
                    }
                }
                true
            }
            Err(_) => {
                tracing::warn!(path = %self.path.display(), "workshop validation worker exited");
                self.fingerprint = None;
                self.status = SourceStatus::Invalid(SourceIssue::WorkerExited);
                true
            }
        }
    }

    fn spawn_check(&mut self) -> bool {
        let force = std::mem::take(&mut self.requested);
        let path = self.path.clone();
        let scene = self.scene.clone();
        let previous = self.fingerprint.clone();
        let (sender, receiver) = mpsc::channel();
        match thread::Builder::new()
            .name("historia-workshop-validate".to_owned())
            .spawn(move || {
                let result = check_source(&path, scene.as_ref(), previous.as_ref(), force);
                let _ = sender.send(result);
            }) {
            Ok(_) => {
                self.pending = Some(Mutex::new(receiver));
                false
            }
            Err(error) => {
                tracing::warn!(%error, path = %self.path.display(), "could not start workshop validation");
                self.fingerprint = None;
                self.check_after = Instant::now() + self.poll_interval;
                self.status = SourceStatus::Invalid(SourceIssue::WorkerStart(error.to_string()));
                true
            }
        }
    }

    pub(super) fn candidate(&self) -> Option<SourceCandidate> {
        Some(SourceCandidate {
            path: self.path.clone(),
            scene: self.scene.clone(),
            fingerprint: self.fingerprint.clone()?,
            opened: self.opened.clone()?,
            verified: Arc::clone(self.verified.as_ref()?),
        })
    }
}

pub(super) struct SourceCandidate {
    path: PathBuf,
    scene: Option<Id>,
    fingerprint: SourceFingerprint,
    opened: Draft,
    verified: Arc<VerifiedSource>,
}

pub(super) enum WorkResult<T> {
    Complete(Result<T, WorkFailure>),
    SourceChanged,
}

pub(super) enum WorkFailure {
    DestinationExists(PathBuf),
    Detail(String),
}

impl From<WorkshopError> for WorkFailure {
    fn from(error: WorkshopError) -> Self {
        match error {
            WorkshopError::Exists(path) => Self::DestinationExists(path),
            error => Self::Detail(error.technical_detail()),
        }
    }
}

impl SourceCandidate {
    pub(super) fn preview(self, draft: &Draft) -> WorkResult<Arc<Scenario>> {
        let result = self
            .verified
            .prepare_preview(&self.opened, draft)
            .map_err(WorkFailure::from);
        if source_fingerprint(&self.path, self.scene.as_ref()) != self.fingerprint {
            WorkResult::SourceChanged
        } else {
            WorkResult::Complete(result)
        }
    }

    pub(super) fn publish(
        self,
        draft: &Draft,
        catalog: &Path,
        official: Option<&Path>,
    ) -> WorkResult<PathBuf> {
        match self
            .verified
            .publish(&self.opened, draft, catalog, official, &self.path)
        {
            Err(WorkshopError::SourceChanged(_)) => WorkResult::SourceChanged,
            result => WorkResult::Complete(result.map_err(WorkFailure::from)),
        }
    }
}
