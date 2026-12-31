//! 本地显式启用。用同一剧本、检查点和五个意图比较直接调用与桌面宿主。

use std::fmt::Write;
use std::time::Instant;

use historia_core::{Condition, ConditionalTrigger, Fact, Intent, Moment, SessionCheckpoint};
use sha2::{Digest, Sha256};

use super::*;

const SAMPLES: usize = 20;
type Check<T> = Result<T, Box<dyn Error>>;

struct Route {
    scenario: Arc<Scenario>,
    initial: SessionCheckpoint,
    steps: [(Intent, Action); 5],
}

impl Route {
    fn new(count: usize) -> Check<Self> {
        let mut scenario = load_scene(&catalog().join("verification"), Some(&Id::new("letter")?))?;
        // 保留原有选择、条件、随机池与抽取点。额外规则只读取未被剧情写入的事实。
        let facts = &mut scenario.world.facts;
        let first_extra = facts.len();
        for i in first_extra..count {
            facts.insert(Id::new(format!("history{i}"))?, Fact::Integer(0));
        }
        let triggers = &mut scenario.triggers.conditional;
        for i in triggers.len()..count {
            triggers.push(ConditionalTrigger {
                id: Id::new(format!("inactive{i}"))?,
                event: Id::new("morning")?,
                conditions: vec![Condition::FactAtLeast {
                    fact: Id::new(format!("history{}", i.max(first_extra)))?,
                    minimum: 1,
                }],
            });
        }
        assert_eq!(facts.len(), count);
        assert_eq!(triggers.len(), count);
        let mut initial = scenario.new_session(7)?.checkpoint();
        initial.snapshot.timeline = vec![
            Moment {
                minute: Minute(0),
                key: "event.morning".to_owned()
            };
            count * 10
        ];
        let advance = |minute| {
            (
                Intent::AdvanceTo(Minute(minute)),
                Action::AdvanceTo(minute.to_string()),
            )
        };
        let instance = initial.next_choice;
        let option = Id::new("deliver")?;
        let choose = (
            Intent::Choose {
                instance,
                option: option.clone(),
            },
            Action::Choose(instance, option),
        );
        Ok(Self {
            scenario: Arc::new(scenario),
            initial,
            steps: [
                advance(480),
                choose,
                advance(750),
                advance(960),
                advance(1080),
            ],
        })
    }

    fn direct(&self, samples: &mut Samples) -> Check<SessionCheckpoint> {
        let initial = self.initial.clone();
        let start = Instant::now();
        let mut rules = Script::new(&self.scenario)?;
        let mut session = self.scenario.restore_session(initial)?;
        samples.setup.push(start.elapsed());
        let route = Instant::now();
        for (intent, _) in &self.steps {
            let intent = intent.clone();
            let start = Instant::now();
            session.apply(intent, &mut rules)?;
            samples.elapsed.push(start.elapsed());
        }
        samples.routes.push(route.elapsed());
        let start = Instant::now();
        let checkpoint = session.checkpoint();
        samples.checkpoints.push(start.elapsed());
        Ok(checkpoint)
    }

    fn threaded(&self, samples: &mut Samples) -> Check<SessionCheckpoint> {
        let mut host = Host::new(LocalScenarios::new(None), "en".to_owned(), false);
        let launch = restore(self.scenario.clone(), self.initial.clone())?;
        let start = Instant::now();
        host.start_session(move || Ok(launch))?;
        samples.launch.push(start.elapsed());
        wait_for_host(&mut host, Page::InSession)?;
        samples.setup.push(start.elapsed());
        let route = Instant::now();
        for (_, action) in &self.steps {
            let start = Instant::now();
            host.handle(action, Page::InSession);
            let submit = start.elapsed();
            let active = host.active.as_ref().ok_or("启动后缺少会话")?;
            assert!(!active.simulation.available());
            // 只有收到了结果的那次轮询计入发布。往返时间包含所有空轮询和线程让出。
            let mut empty = Duration::ZERO;
            let publish = loop {
                let poll = Instant::now();
                host.poll_simulation();
                let cost = poll.elapsed();
                if host
                    .active
                    .as_ref()
                    .is_some_and(|active| active.simulation.available())
                {
                    break cost;
                }
                if start.elapsed() >= Duration::from_secs(10) || host.error.is_some() {
                    return Err(format!("等待模拟意图失败 {:?}", host.error).into());
                }
                samples.empty_count += 1;
                empty += cost;
                std::thread::yield_now();
            };
            samples.elapsed.push(start.elapsed());
            samples.submit.push(submit);
            samples.publish.push(publish);
            samples.foreground.push(submit + publish);
            samples.empty.push(empty);
            assert!(host.error.is_none());
        }
        samples.routes.push(route.elapsed());
        let start = Instant::now();
        let checkpoint = host.test_checkpoint()?;
        samples.checkpoints.push(start.elapsed());
        // 本地对照在计时结束后回收线程，避免这一轮释放 VM 与下一轮装配重叠。
        let worker = host.simulation_thread.take().ok_or("缺少模拟线程")?;
        drop(host);
        worker.join().map_err(|_| "模拟线程退出异常")?;
        Ok(checkpoint)
    }
}

#[derive(Default)]
struct Samples {
    launch: Vec<Duration>,
    setup: Vec<Duration>,
    routes: Vec<Duration>,
    elapsed: Vec<Duration>,
    submit: Vec<Duration>,
    publish: Vec<Duration>,
    foreground: Vec<Duration>,
    empty: Vec<Duration>,
    empty_count: u64,
    checkpoints: Vec<Duration>,
}

impl Samples {
    fn prepared() -> Self {
        let steps = SAMPLES * 5;
        Self {
            launch: Vec::with_capacity(SAMPLES),
            setup: Vec::with_capacity(SAMPLES),
            routes: Vec::with_capacity(SAMPLES),
            elapsed: Vec::with_capacity(steps),
            submit: Vec::with_capacity(steps),
            publish: Vec::with_capacity(steps),
            foreground: Vec::with_capacity(steps),
            empty: Vec::with_capacity(steps),
            empty_count: 0,
            checkpoints: Vec::with_capacity(SAMPLES),
        }
    }

    fn print(&mut self, mode: &str) {
        if !self.empty.is_empty() {
            let ns: u128 = self.empty.iter().map(Duration::as_nanos).sum();
            println!("{mode} empty_polls={} total_ns={ns}", self.empty_count);
        }
        for (name, values) in [
            ("launch", &mut self.launch),
            ("setup", &mut self.setup),
            ("route", &mut self.routes),
            ("intent", &mut self.elapsed),
            ("submit", &mut self.submit),
            ("publish", &mut self.publish),
            ("foreground", &mut self.foreground),
            ("empty_per_intent", &mut self.empty),
            ("checkpoint", &mut self.checkpoints),
        ] {
            let n = values.len();
            if n == 0 {
                continue;
            }
            values.sort_unstable();
            let median = (values[(n - 1) / 2] + values[n / 2]) / 2;
            println!(
                "{mode} {name} count={n} median={} p95={} max={}",
                median.as_nanos(),
                values[(95 * n).div_ceil(100) - 1].as_nanos(),
                values[n - 1].as_nanos()
            );
        }
    }
}

#[test]
#[ignore = "本地 release 模拟线程对照，按纳秒输出"]
fn perf_simulation_thread_local() -> Check<()> {
    println!(
        "线程对照 debug={} logical={}",
        cfg!(debug_assertions),
        std::thread::available_parallelism()?
    );
    for count in [1_000, 10_000] {
        let route = Route::new(count)?;
        let expected = route.direct(&mut Samples::default())?;
        assert_eq!(
            expected.snapshot.phase,
            Phase::Ended {
                key: "ending.ferry".to_owned()
            }
        );
        assert_eq!(expected.snapshot.minute, Minute(1080));
        assert!(route.threaded(&mut Samples::default())? == expected);
        let mut digest = String::with_capacity(64);
        for byte in Sha256::digest(serde_json::to_vec(&expected)?) {
            write!(digest, "{byte:02x}")?;
        }
        println!(
            "facts={count} rules={count} timeline={} seed=7 package={} final={digest}",
            route.initial.snapshot.timeline.len(),
            route.scenario.content_digest()
        );
        for threaded in [false, true, true, false] {
            let mut samples = Samples::prepared();
            for _ in 0..SAMPLES {
                let result = if threaded {
                    route.threaded(&mut samples)?
                } else {
                    route.direct(&mut samples)?
                };
                assert!(result == expected, "线程对照与直接运行的检查点不一致");
            }
            samples.print(if threaded { "thread" } else { "direct" });
        }
    }
    Ok(())
}
