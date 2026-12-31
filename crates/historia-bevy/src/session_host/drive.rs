//! 将界面指令交给当前会话，每帧只尝试接收一次已提交的结果。
use std::time::Duration;

use historia_core::{Intent, Minute, Phase};

use super::simulation::Work;
use super::{Action, Host, Operation};

impl Host {
    pub(super) fn advance(&mut self, action: &Action) -> Result<(), String> {
        let intent = match action {
            Action::Advance(_) => Intent::AdvanceToStoryPoint,
            Action::AdvanceTo(value) => {
                let minute = value.trim().parse().map_err(|_| {
                    self.ui_locale().label(
                        "请输入有效的模拟分钟",
                        "請輸入有效的模擬分鐘",
                        "Enter a valid simulation minute.",
                    )
                })?;
                self.clock.stop_and_clear();
                Intent::AdvanceTo(Minute(minute))
            }
            Action::Choose(instance, option) => Intent::Choose {
                instance: *instance,
                option: option.clone(),
            },
            _ => return Ok(()),
        };
        self.clock.clear_remainder();
        self.submit(Work::Intent(intent))
    }

    pub(super) fn history(&mut self, older: bool) -> Result<(), String> {
        let Some(active) = &self.active else {
            return Ok(());
        };
        let view = active.simulation.view();
        if !matches!(view.phase, Phase::Ended { .. }) {
            return Ok(());
        }
        let page = if older {
            view.page.saturating_add(1)
        } else {
            view.page.saturating_sub(1)
        };
        self.submit(Work::History(page))
    }

    fn submit(&mut self, work: Work) -> Result<(), String> {
        let locale = self.ui_locale();
        let active = self
            .active
            .as_mut()
            .ok_or_else(|| locale.no_active_session_error())?;
        active.simulation.submit(work, self.revision).map_err(|_| {
            self.clock.stop_and_clear();
            locale.simulation_stopped_error()
        })
    }

    pub fn advance_clock(&mut self, elapsed: Duration) {
        if self.smoke || !self.operation.idle() {
            return;
        }
        let Some(active) = &self.active else {
            return;
        };
        let simulation = &active.simulation;
        if simulation.view().phase != Phase::Running {
            self.clock.clear_remainder();
            return;
        }
        if !simulation.available() {
            // 手动推进和自动推进都可能跨帧。结果进入选择或结局时再丢弃余量。
            if !simulation.disconnected() {
                self.clock.record(elapsed);
            }
            return;
        }
        let due = self.clock.accumulate(elapsed);
        if due != 0
            && let Err(error) = self.submit(Work::Clock(due))
        {
            self.error = Some(error);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub(super) fn poll_simulation(&mut self) {
        let Some(active) = &mut self.active else {
            return;
        };
        let (changes, deferred) = match active.simulation.poll(self.revision) {
            Ok(None) => return,
            Ok(Some(changes)) => changes,
            Err(_) => {
                // 断线后无法再索取检查点。检查和写入中的任务仍须接收回执。
                if matches!(self.operation, Operation::Confirming(_)) {
                    self.operation = Operation::Idle;
                }
                self.clock.stop_and_clear();
                self.error = Some(self.ui_locale().simulation_stopped_error());
                self.revision = self.revision.wrapping_add(1);
                return;
            }
        };
        if changes.stop_clock {
            self.clock.stop_and_clear();
        } else if active.simulation.view().phase != Phase::Running {
            self.clock.clear_remainder();
        }
        #[cfg(feature = "workshop")]
        if self.preview.active {
            self.preview.append(changes.trace);
        }
        if changes.refresh {
            self.revision = self.revision.wrapping_add(1);
        }
        if let Some(error) = changes.error {
            self.error = Some(self.ui_locale().apply_error(&error));
        } else if let Some(action) = deferred {
            // 只有会话内动作可延后，退出和取消始终在输入当帧处理。
            self.handle(&action, crate::navigation::Page::InSession);
        }
    }
}

#[cfg(test)]
impl Host {
    pub(super) fn wait_for_simulation(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while let Some(active) = &self.active {
            if active.simulation.available() {
                break;
            }
            if active.simulation.disconnected() {
                return Err("模拟线程已断开".into());
            }
            if std::time::Instant::now() >= deadline {
                return Err("等待模拟结果超时".into());
            }
            self.poll_simulation();
            std::thread::yield_now();
        }
        Ok(())
    }

    pub(super) fn test_checkpoint(
        &self,
    ) -> Result<historia_core::SessionCheckpoint, Box<dyn std::error::Error>> {
        let active = self.active.as_ref().ok_or("缺少会话")?;
        if !active.simulation.available() {
            return Err("会话尚未空闲".into());
        }
        Ok(active
            .simulation
            .checkpoint_source()
            .request()
            .map_err(|_| "模拟线程断开")?
            .recv_timeout(Duration::from_secs(10))?)
    }
}
