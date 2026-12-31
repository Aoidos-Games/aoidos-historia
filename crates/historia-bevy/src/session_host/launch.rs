//! 在工作线程内完成装配。只有宿主接受启动结果后，界面才会看到新会话。
use super::simulation::{Initial, Worker};
use super::{Active, CatalogDiagnostic, Host, Loaded, UiLocale};
use crate::navigation::Page;
use crate::session_clock::SessionClock;
use crate::storage::SessionId;
use historia_core::SessionCheckpoint;
use historia_luau::Scenario;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread::JoinHandle;

pub(super) enum Launch {
    Scenario {
        path: PathBuf,
        source_hint: Option<PathBuf>,
        candidate: Result<Arc<Scenario>, CatalogDiagnostic>,
        previous: Option<Arc<Scenario>>,
    },
    Restored {
        scenario: Arc<Scenario>,
        checkpoint: Box<SessionCheckpoint>,
        session_id: SessionId,
        source_hint: PathBuf,
    },
    #[cfg(feature = "workshop")]
    Preview(Arc<Scenario>),
}

enum Origin {
    New {
        path: PathBuf,
        warning: Option<String>,
    },
    Restored,
    #[cfg(feature = "workshop")]
    Preview,
}

pub(super) struct Ready {
    active: Active,
    origin: Origin,
    seed: u64,
}

impl Launch {
    fn run(
        self,
        seed: u64,
        smoke: bool,
        locale: UiLocale,
        sender: &SyncSender<Result<Loaded, String>>,
    ) -> Result<(), String> {
        let start = |scenario: &Scenario| Worker::new(scenario, Initial::Fresh(seed), locale);
        let (scenario, mut worker, source_hint, session_id, origin) = match self {
            Self::Scenario {
                path,
                source_hint,
                candidate,
                previous,
            } => {
                let result = candidate
                    .map_err(|error| error.render(locale))
                    .and_then(|scenario| start(&scenario).map(|worker| (scenario, worker)));
                let (scenario, worker, warning) = match result {
                    Ok((scenario, worker)) => (scenario, worker, None),
                    Err(error) => {
                        let Some(previous) = previous else {
                            return Err(error);
                        };
                        let worker = start(&previous)?;
                        (previous, worker, Some(error))
                    }
                };
                (
                    scenario,
                    worker,
                    source_hint,
                    None,
                    Origin::New { path, warning },
                )
            }
            Self::Restored {
                scenario,
                checkpoint,
                session_id,
                source_hint,
            } => {
                let worker = Worker::new(&scenario, Initial::Restore(checkpoint), locale)?;
                (
                    scenario,
                    worker,
                    Some(source_hint),
                    Some(session_id),
                    Origin::Restored,
                )
            }
            #[cfg(feature = "workshop")]
            Self::Preview(scenario) => {
                let worker = start(&scenario)?.preview();
                (scenario, worker, None, None, Origin::Preview)
            }
        };
        if smoke && matches!(origin, Origin::New { .. }) {
            worker.smoke(locale)?;
        }
        worker.serve(move |simulation| {
            let active = Active {
                scenario,
                simulation,
                session_id,
                source_hint,
            };
            sender
                .send(Ok(Loaded::Ready(Box::new(Ready {
                    active,
                    origin,
                    seed,
                }))))
                .is_ok()
        });
        Ok(())
    }
}

impl Host {
    pub(super) fn start_session(
        &mut self,
        load: impl FnOnce() -> Result<Launch, String> + Send + 'static,
    ) -> Result<Page, String> {
        let locale = self.ui_locale();
        if self.active.is_some() {
            return Err(locale.busy_loading_error());
        }
        let (handoff, predecessor) = sync_channel::<JoinHandle<()>>(1);
        let smoke = self.smoke;
        let seed = if smoke { 0 } else { self.seed.wrapping_add(1) };
        let current = self.spawn_job("historia-simulation", move |sender| {
            // 上一代可能正提交最后一个意图。只在新的后台线程中等待其释放 VM。
            if let Ok(previous) = predecessor.recv() {
                let _ = previous.join();
            }
            if let Err(error) = load().and_then(|launch| launch.run(seed, smoke, locale, &sender)) {
                let _ = sender.send(Err(error));
            }
        })?;
        // 工作位被占用或系统创建线程失败时保留旧句柄。首次启动直接关闭交接通道。
        if let Some(previous) = self.simulation_thread.replace(current) {
            let _ = handoff.try_send(previous);
        }
        Ok(Page::Loading)
    }

    pub(super) fn publish_ready(&mut self, ready: Ready) -> Page {
        let Ready {
            active,
            origin,
            seed,
        } = ready;
        self.clock = SessionClock::default();
        self.save.clear_session();
        self.error = None;
        match origin {
            Origin::New { path, warning } => {
                self.seed = seed;
                if let Some(entry) = self.catalog.find_mut(&path, &active.scenario.scene_id) {
                    entry.verified = Some(active.scenario.clone());
                }
                self.error = warning;
            }
            Origin::Restored => self.clock.stop_and_clear(),
            #[cfg(feature = "workshop")]
            Origin::Preview => {
                self.seed = seed;
                self.preview.start_run(seed);
            }
        }
        self.active = Some(active);
        Page::InSession
    }
}
