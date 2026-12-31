//! 一次只占用一个后台工作位。接收端限定该操作能发布的结果类型。
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::thread::{self, JoinHandle};

use super::storage_flow::Saved;
use super::{Host, Loaded, SaveConfirmation, UiLocale};
use crate::navigation::Page;

type Reply<T> = Receiver<Result<T, String>>;

#[derive(Default)]
pub(super) enum Operation {
    #[default]
    Idle,
    Loading(Reply<Loaded>),
    /// 取消后继续占位直到收到原结果或断开。旧结果不得改变页面和诊断。
    Discarding(Reply<Loaded>),
    Inspecting(Reply<SaveConfirmation>),
    Confirming(Box<SaveConfirmation>),
    Writing(Reply<Saved>),
}

impl Operation {
    pub(super) fn idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    pub(super) fn waiting(&self) -> bool {
        !matches!(self, Self::Idle | Self::Confirming(_))
    }

    pub(super) fn confirmation(&self) -> Option<&SaveConfirmation> {
        match self {
            Self::Confirming(confirmation) => Some(confirmation),
            _ => None,
        }
    }

    pub(super) fn cancel_loading(&mut self) -> bool {
        match std::mem::take(self) {
            Self::Loading(receiver) => {
                *self = Self::Discarding(receiver);
                true
            }
            other => {
                *self = other;
                false
            }
        }
    }

    pub(super) fn inspect(
        locale: UiLocale,
        work: impl FnOnce() -> Result<SaveConfirmation, String> + Send + 'static,
    ) -> Result<Self, String> {
        let (receiver, _) = spawn("historia-inspect", locale, move |sender| {
            let _ = sender.send(work());
        })?;
        Ok(Self::Inspecting(receiver))
    }

    pub(super) fn write(
        locale: UiLocale,
        work: impl FnOnce() -> Result<Saved, String> + Send + 'static,
    ) -> Result<Self, String> {
        let (receiver, _) = spawn("historia-save", locale, move |sender| {
            let _ = sender.send(work());
        })?;
        Ok(Self::Writing(receiver))
    }
}

fn spawn<T: Send + 'static>(
    name: &'static str,
    locale: UiLocale,
    work: impl FnOnce(SyncSender<Result<T, String>>) + Send + 'static,
) -> Result<(Reply<T>, JoinHandle<()>), String> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let handle = thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || work(sender))
        .map_err(|error| {
            tracing::warn!(%error, name, "could not start background host task");
            locale.label(
                "无法启动后台任务",
                "無法啟動背景工作",
                "Could not start the background task.",
            )
        })?;
    Ok((receiver, handle))
}

fn receive<T>(
    receiver: &Reply<T>,
    disconnected: impl FnOnce() -> String,
) -> Option<Result<T, String>> {
    match receiver.try_recv() {
        Ok(reply) => Some(reply),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(disconnected())),
    }
}

impl Host {
    pub(super) fn start(
        &mut self,
        work: impl FnOnce() -> Result<Loaded, String> + Send + 'static,
    ) -> Result<Page, String> {
        self.start_loading("historia-package", move |sender| {
            let _ = sender.send(work());
        })?;
        Ok(Page::Loading)
    }

    pub(super) fn start_loading(
        &mut self,
        name: &'static str,
        work: impl FnOnce(SyncSender<Result<Loaded, String>>) + Send + 'static,
    ) -> Result<JoinHandle<()>, String> {
        let locale = self.ui_locale();
        if !self.operation.idle() || self.active.is_some() {
            return Err(locale.busy_loading_error());
        }
        let (receiver, handle) = spawn(name, locale, work)?;
        self.operation = Operation::Loading(receiver);
        Ok(handle)
    }

    /// 输入先于轮询。取消与结果同帧到达时，先进入丢弃态。写入一旦开始就必须接收回执。
    pub(crate) fn finish_pending(&mut self) -> Option<Page> {
        self.poll_simulation();
        let result = match &self.operation {
            Operation::Idle | Operation::Confirming(_) => return None,
            Operation::Discarding(receiver) => {
                if !matches!(receiver.try_recv(), Err(TryRecvError::Empty)) {
                    self.operation = Operation::Idle;
                    self.revision = self.revision.wrapping_add(1);
                }
                return None;
            }
            Operation::Loading(receiver) => {
                let result = receive(receiver, || self.ui_locale().scenario_loader_exited_error())?;
                self.operation = Operation::Idle;
                result.map(|loaded| self.publish(loaded))
            }
            Operation::Inspecting(receiver) => {
                let result = receive(receiver, || {
                    self.ui_locale().label(
                        "存档检查任务意外退出",
                        "存檔檢查工作意外結束",
                        "The save inspection stopped unexpectedly.",
                    )
                })?;
                self.operation = Operation::Idle;
                result.map(|confirmation| {
                    if self
                        .active
                        .as_ref()
                        .is_some_and(|a| a.simulation.available())
                    {
                        self.operation = Operation::Confirming(Box::new(confirmation));
                    }
                    Page::InSession
                })
            }
            Operation::Writing(receiver) => {
                let result = receive(receiver, || {
                    self.ui_locale().label(
                        "存档写入任务意外退出，请重新检查槽位",
                        "存檔寫入工作意外結束，請重新檢查欄位",
                        "The save task stopped unexpectedly. Check the slot again.",
                    )
                })?;
                self.operation = Operation::Idle;
                result.map(|saved| self.publish_saved(saved))
            }
        };
        self.revision = self.revision.wrapping_add(1);
        Some(match result {
            Ok(page) => page,
            Err(error) => {
                self.error = Some(error);
                if self.active.is_some() {
                    Page::InSession
                } else {
                    self.after_preview()
                }
            }
        })
    }
}
