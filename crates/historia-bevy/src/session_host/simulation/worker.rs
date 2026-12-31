//! VM 和领域会话在模拟线程共同创建、求值和释放。
use historia_core::{ApplyError, Id, Intent, Minute, Phase, Session, SessionCheckpoint};
use historia_luau::{Scenario, Script, ScriptError};

use super::{Changes, Flight, Projection, Reply, Request, Simulation, Work, mpsc};
use crate::session_host::{ScriptDiagnostic, UiLocale};

pub(in crate::session_host) enum Initial {
    Fresh(u64),
    Restore(Box<SessionCheckpoint>),
}

pub(in crate::session_host) struct Worker {
    scenario: Id,
    script: Script,
    session: Session,
    #[cfg(feature = "workshop")]
    preview: bool,
}

impl Worker {
    pub fn new(scenario: &Scenario, initial: Initial, locale: UiLocale) -> Result<Self, String> {
        let script = Script::new(scenario).map_err(|error| {
            tracing::warn!(%error, scenario = %scenario.id, "scenario script could not be initialized");
            locale.script_error(&ScriptDiagnostic::from(&error))
        })?;
        let session = match initial {
            Initial::Fresh(seed) => scenario.new_session(seed),
            Initial::Restore(checkpoint) => scenario.restore_session(*checkpoint),
        }
        .map_err(|error| {
            tracing::warn!(%error, scenario = %scenario.id, "session could not be initialized");
            locale.domain_error(&error)
        })?;
        Ok(Self {
            scenario: scenario.id.clone(),
            script,
            session,
            #[cfg(feature = "workshop")]
            preview: false,
        })
    }

    #[cfg(feature = "workshop")]
    pub fn preview(mut self) -> Self {
        self.preview = true;
        self
    }

    pub fn smoke(&mut self, locale: UiLocale) -> Result<(), String> {
        if self.session.next_event_minute().is_none() {
            return Err(locale.no_pending_event_error());
        }
        self.apply(Intent::AdvanceToStoryPoint, &mut Changes::default())
            .map_err(|error| locale.apply_error(&error))
    }

    /// 发布成功才接收指令。宿主离开会话或取消发布后，通道关闭即退出。
    pub fn serve(mut self, publish: impl FnOnce(Simulation) -> bool) {
        let (requests, inbox) = mpsc::sync_channel(1);
        let (outbox, replies) = mpsc::sync_channel(1);
        if !publish(Simulation {
            view: Projection::capture(&self.session, 0),
            requests,
            replies,
            flight: Flight::Idle,
        }) {
            return;
        }
        while let Ok(request) = inbox.recv() {
            match request {
                Request::Run(work) => {
                    if outbox.send(self.execute(work)).is_err() {
                        return;
                    }
                }
                Request::Checkpoint(sender) => {
                    let _ = sender.send(self.session.checkpoint());
                }
            }
        }
    }

    fn execute(&mut self, work: Work) -> Reply {
        let mut changes = Changes::default();
        let mut page = 0;
        let result = match work {
            Work::Intent(intent) => self.apply(intent, &mut changes),
            Work::Clock(minutes) => self.tick(minutes, &mut changes),
            Work::History(requested) => {
                page = requested;
                Ok(())
            }
        };
        if let Err(error) = result {
            changes.error = Some(Box::new(error));
            changes.refresh = true;
        }
        Reply {
            view: Projection::capture(&self.session, page),
            changes,
        }
    }

    fn tick(
        &mut self,
        minutes: u32,
        changes: &mut Changes,
    ) -> Result<(), ApplyError<ScriptDiagnostic>> {
        // 每分钟仍是独立事务。后一步失败时发布此前成功的分钟，并让界面暂停。
        for _ in 0..minutes {
            let snapshot = self.session.snapshot();
            if snapshot.phase != Phase::Running {
                break;
            }
            let Some(next) = snapshot.minute.0.checked_add(1) else {
                changes.stop_clock = true;
                changes.refresh = true;
                break;
            };
            changes.refresh |= self
                .session
                .next_event_minute()
                .is_some_and(|minute| minute.0 <= next);
            if let Err(error) = self.apply(Intent::AdvanceTo(Minute(next)), changes) {
                changes.stop_clock = true;
                return Err(error);
            }
        }
        Ok(())
    }

    fn apply(
        &mut self,
        intent: Intent,
        changes: &mut Changes,
    ) -> Result<(), ApplyError<ScriptDiagnostic>> {
        #[cfg(feature = "workshop")]
        let result = if self.preview {
            let mut trace = Vec::new();
            let result = self
                .session
                .apply_traced(intent, &mut self.script, &mut trace);
            changes
                .trace
                .record(&trace, result.as_ref().err().map(ToString::to_string));
            result
        } else {
            self.session.apply(intent, &mut self.script)
        };
        #[cfg(not(feature = "workshop"))]
        let result = {
            let _ = changes;
            self.session.apply(intent, &mut self.script)
        };
        result.map_err(|error| {
            tracing::warn!(%error, scenario = %self.scenario, "session intent failed");
            diagnostic(error)
        })
    }
}

// ScriptError 可能持有 VM 内部对象。线程间只传递可按当前界面语言渲染的诊断。
fn diagnostic(error: ApplyError<ScriptError>) -> ApplyError<ScriptDiagnostic> {
    match error {
        ApplyError::Rules { event, error } => ApplyError::Rules {
            event,
            error: ScriptDiagnostic::from(&error),
        },
        ApplyError::Domain(error) => ApplyError::Domain(error),
        ApplyError::InvalidCommand {
            event,
            position,
            error,
        } => ApplyError::InvalidCommand {
            event,
            position,
            error,
        },
        ApplyError::InvalidCallback { event, callback } => {
            ApplyError::InvalidCallback { event, callback }
        }
        ApplyError::CommandLimitExceeded {
            event,
            count,
            limit,
        } => ApplyError::CommandLimitExceeded {
            event,
            count,
            limit,
        },
    }
}
