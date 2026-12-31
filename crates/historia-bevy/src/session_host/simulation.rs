//! 每次会话独占一组有界通道。界面只能读取已经发布的投影。
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};

use historia_core::{ApplyError, Intent, Minute, Moment, Phase, Session, SessionCheckpoint};

use super::{Action, HISTORY_PAGE_SIZE, ScriptDiagnostic};

#[cfg(test)]
mod tests;
mod worker;
pub(super) use worker::{Initial, Worker};

/// 选择界面和纪事分页只需要当前可见的记录。
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Projection {
    pub minute: Minute,
    pub phase: Phase,
    pub next_event: Option<Minute>,
    pub timeline: Vec<Moment>,
    pub total: usize,
    pub page: usize,
}

impl Projection {
    fn capture(session: &Session, page: usize) -> Self {
        let snapshot = session.snapshot();
        let total = snapshot.timeline.len();
        let (size, page) = if matches!(snapshot.phase, Phase::Ended { .. }) {
            (
                HISTORY_PAGE_SIZE,
                page.min(total.saturating_sub(1) / HISTORY_PAGE_SIZE),
            )
        } else {
            (7, 0)
        };
        let end = total - page * size;
        Self {
            minute: snapshot.minute,
            phase: snapshot.phase.clone(),
            next_event: session.next_event_minute(),
            timeline: snapshot.timeline[end.saturating_sub(size)..end].to_vec(),
            total,
            page,
        }
    }
}

pub(super) enum Work {
    Intent(Intent),
    Clock(u32),
    History(usize),
}

enum Request {
    Run(Work),
    Checkpoint(SyncSender<SessionCheckpoint>),
}

struct Reply {
    view: Projection,
    changes: Changes,
}

#[derive(Default)]
pub(super) struct Changes {
    pub refresh: bool,
    pub stop_clock: bool,
    pub error: Option<Box<ApplyError<ScriptDiagnostic>>>,
    #[cfg(feature = "workshop")]
    pub trace: super::preview::TraceBatch,
}

enum Flight {
    Idle,
    Manual,
    Clock {
        revision: u64,
        deferred: Option<Action>,
    },
    History,
    Disconnected,
}

#[derive(Debug)]
pub(super) struct Disconnected;

pub(super) struct Simulation {
    view: Projection,
    requests: SyncSender<Request>,
    replies: Receiver<Reply>,
    flight: Flight,
}

impl Simulation {
    pub fn view(&self) -> &Projection {
        &self.view
    }

    pub fn available(&self) -> bool {
        matches!(self.flight, Flight::Idle)
    }

    pub fn disconnected(&self) -> bool {
        matches!(self.flight, Flight::Disconnected)
    }

    /// 先按已发布阶段过滤过期按钮。自动时钟先于本帧输入提交，延后首个仍有效的点击。
    pub fn handle_now(&mut self, action: &Action) -> bool {
        let view = &self.view;
        let valid = match action {
            Action::Advance(minute) => {
                view.phase == Phase::Running && view.next_event == Some(*minute)
            }
            Action::Choose(instance, _) => matches!(
                view.phase,
                Phase::AwaitingChoice { instance: current, .. } if current == *instance
            ),
            Action::OlderHistory | Action::NewerHistory => {
                matches!(view.phase, Phase::Ended { .. })
            }
            Action::AdvanceTo(_) | Action::InspectSave(_) => true,
            _ => return true,
        };
        if !valid {
            return false;
        }
        if let Flight::Clock { deferred, .. } = &mut self.flight
            && deferred.is_none()
        {
            *deferred = Some(action.clone());
        }
        self.available()
    }

    /// 一次只允许一个请求。通道跟随当前会话销毁，下一会话无法收到旧回包。
    pub fn submit(&mut self, work: Work, revision: u64) -> Result<(), Disconnected> {
        if self.disconnected() {
            return Err(Disconnected);
        }
        if !self.available() {
            return Ok(());
        }
        let flight = match work {
            Work::Intent(_) => Flight::Manual,
            Work::Clock(_) => Flight::Clock {
                revision,
                deferred: None,
            },
            Work::History(_) => Flight::History,
        };
        if self.requests.try_send(Request::Run(work)).is_err() {
            self.flight = Flight::Disconnected;
            return Err(Disconnected);
        }
        self.flight = flight;
        Ok(())
    }

    pub fn poll(
        &mut self,
        revision: u64,
    ) -> Result<Option<(Changes, Option<Action>)>, Disconnected> {
        if self.disconnected() {
            return Ok(None);
        }
        let Reply { view, mut changes } = match self.replies.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return Ok(None),
            Err(TryRecvError::Disconnected) => {
                self.flight = Flight::Disconnected;
                return Err(Disconnected);
            }
        };
        // 空转通常只更新时钟。如果等待期间界面因切换语言等原因重绘，还需恢复操作入口。
        let deferred = match std::mem::replace(&mut self.flight, Flight::Idle) {
            Flight::Clock {
                revision: start,
                deferred,
            } => {
                changes.refresh |= start != revision;
                // 时钟期间排队的推进只适用于仍能继续的会话。保存可使用刚到达的选择或结局。
                deferred.filter(|action| {
                    matches!(action, Action::InspectSave(_))
                        || (!changes.stop_clock && view.phase == Phase::Running)
                })
            }
            _ => {
                changes.refresh = true;
                None
            }
        };
        self.view = view;
        Ok(Some((changes, deferred)))
    }

    pub fn checkpoint_source(&self) -> CheckpointSource {
        CheckpointSource(self.requests.clone())
    }
}

/// 保存确认后才由后台存档任务索取检查点。该请求只能访问绑定时的会话。
pub(super) struct CheckpointSource(SyncSender<Request>);

impl CheckpointSource {
    pub fn request(self) -> Result<Receiver<SessionCheckpoint>, Disconnected> {
        let (sender, receiver) = mpsc::sync_channel(1);
        self.0
            .send(Request::Checkpoint(sender))
            .map_err(|_| Disconnected)?;
        Ok(receiver)
    }
}
