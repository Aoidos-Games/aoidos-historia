//! 用真实 VM 和会话执行相同的十六个意图。恢复、校验和独立克隆均在推进计时之外。

mod fixture;

use std::hint::black_box;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

use historia_core::{
    Context, ContextUpdate, Event, Intent, Minute, RuleEvaluation, Rules, Session,
    SessionCheckpoint,
};
use historia_luau::{Scenario, Script, ScriptError};
use yuki_perf::{Stats, Timer, bench};
use yuki_xtask::tools::sha256_bytes;

use super::{options::Scale, print_stats};
use crate::Result;
use fixture::Fixture;

const SEED: u64 = 7;
const INTENTS: u32 = 16;
const PER_FRAME: u32 = 8;
const FRAME_BUDGET: Duration = Duration::from_micros(16_700);

pub(super) fn run(base: &Scenario, scale: Scale, count: usize) -> Result {
    let fixture = Fixture::new(base, scale)?;
    verify_recovery(&fixture)?;
    let mut samples = Samples::default();
    for _ in 0..count {
        // 调用方准备检查点的复制不计入恢复。完整恢复包括声明校验和运行时索引构建。
        let checkpoint = fixture.initial.clone();
        let start = Instant::now();
        let mut session = fixture.scenario.restore_session(checkpoint)?;
        samples.restores.push(start.elapsed());
        let mut rules = TimedScript {
            script: Script::new(&fixture.scenario)?,
            callbacks: Timer::new(),
        };
        samples.measure(&mut session, &mut rules)?;
        verify_result(&fixture, &session.checkpoint())?;
    }

    println!(
        "规模={} facts={} relationships={} rules={} pool={} timeline={} 种子={SEED} 意图数={INTENTS} 夹具摘要={} 终态摘要={}",
        scale.name,
        scale.facts,
        scale.relationships,
        scale.rules,
        scale.pool,
        scale.timeline,
        fixture.digest,
        sha256_bytes(&serde_json::to_vec(&fixture.expected)?),
    );
    samples.report();
    let snapshot = &fixture.initial.snapshot;
    clone_cost("Snapshot", snapshot);
    clone_cost("时间线", &snapshot.timeline);
    Ok(())
}

fn clone_cost<T: Clone>(name: &str, value: &T) {
    let report = bench(NonZeroUsize::MIN, || T::clone(black_box(value)));
    println!(
        "{name} 克隆及释放（21 批，每批 1 次） median={:.0} p95={:.0}",
        report.median_ns, report.p95_ns,
    );
}

struct TimedScript {
    script: Script,
    callbacks: Timer,
}

impl Rules for TimedScript {
    type Error = ScriptError;

    fn evaluate(&mut self, event: &Event, context: Context<'_>) -> RuleEvaluation<Self::Error> {
        let _guard = self.callbacks.scope();
        self.script.evaluate(event, context)
    }

    fn evaluate_updated(
        &mut self,
        event: &Event,
        update: ContextUpdate<'_>,
    ) -> RuleEvaluation<Self::Error> {
        // 规模夹具的事件都直接进入 Luau，计时包含上下文装配和命令解码。
        let _guard = self.callbacks.scope();
        self.script.evaluate_updated(event, update)
    }
}

#[derive(Default)]
struct Samples {
    restores: Vec<Duration>,
    routes: Vec<Duration>,
    frames: Vec<Duration>,
    intents: Vec<Duration>,
    first: Vec<Duration>,
    callbacks: Stats,
}

impl Samples {
    fn measure(&mut self, session: &mut Session, rules: &mut TimedScript) -> Result {
        // 避免计时过程中因记录样本而扩容。
        self.intents.reserve(INTENTS as usize);
        self.frames.reserve((INTENTS / PER_FRAME) as usize);
        self.first.reserve(1);
        let route = Instant::now();
        for frame in 0..INTENTS / PER_FRAME {
            let batch = Instant::now();
            for offset in 1..=PER_FRAME {
                let minute = frame * PER_FRAME + offset;
                let start = Instant::now();
                session.apply(Intent::AdvanceTo(Minute(minute)), rules)?;
                let elapsed = start.elapsed();
                self.intents.push(elapsed);
                if minute == 1 {
                    self.first.push(elapsed);
                }
            }
            self.frames.push(batch.elapsed());
        }
        self.routes.push(route.elapsed());
        self.callbacks.merge(rules.callbacks.stats());
        Ok(())
    }

    fn report(&mut self) {
        let total = self.routes.iter().sum::<Duration>();
        let over = self
            .frames
            .iter()
            .filter(|&&time| time > FRAME_BUDGET)
            .count();
        print_stats("会话恢复", &mut self.restores);
        print_stats("整次推进", &mut self.routes);
        print_stats("单个意图", &mut self.intents);
        print_stats("每轮首个意图", &mut self.first);
        print_stats("连续八个意图", &mut self.frames);
        println!(
            "八意图超过 16.7 ms={over}/{} Luau 回调 count={} total={} mean={:.0} 占推进={:.2}%",
            self.frames.len(),
            self.callbacks.calls,
            self.callbacks.total.as_nanos(),
            self.callbacks.mean_ns().unwrap_or_default(),
            share(self.callbacks.total, total),
        );
    }
}

fn share(part: Duration, total: Duration) -> f64 {
    if total.is_zero() {
        0.0
    } else {
        100.0 * part.as_secs_f64() / total.as_secs_f64()
    }
}

fn verify_recovery(fixture: &Fixture) -> Result {
    let scenario = &fixture.scenario;
    let mut session = scenario.restore_session(fixture.initial.clone())?;
    let mut script = Script::new(scenario)?;
    let mut trace = Vec::new();
    for minute in 1..=INTENTS {
        session.apply_traced(Intent::AdvanceTo(Minute(minute)), &mut script, &mut trace)?;
        if minute == PER_FRAME {
            let bytes = serde_json::to_vec(&session.checkpoint())?;
            session = scenario.restore_session(serde_json::from_slice(&bytes)?)?;
            script = Script::new(scenario)?;
        }
    }
    let initial_len = fixture.initial.snapshot.timeline.len();
    let events = &fixture.expected.snapshot.timeline[initial_len..];
    if trace.len() != events.len()
        || trace.iter().zip(events).any(|(step, expected)| {
            step.host
                || !matches!(&step.event, Event::ScheduledEvent{event, minute, source}
            if event.as_str() == expected.key && *minute == expected.minute
            && source.as_ref().map(|id| id.as_str()) == (expected.key != "tick").then_some("tick"))
        })
    {
        return Err("规模走法恢复后的事件顺序、分钟或来源与预期不同".into());
    }
    verify_result(fixture, &session.checkpoint())
}

fn verify_result(fixture: &Fixture, actual: &SessionCheckpoint) -> Result {
    if actual != &fixture.expected {
        return Err(format!(
            "规模走法终态与预期不同，实际分钟 {}，阶段 {:?}，纪事数 {}，检查点摘要 {}，预期 {}",
            actual.snapshot.minute.0,
            actual.snapshot.phase,
            actual.snapshot.timeline.len(),
            sha256_bytes(&serde_json::to_vec(actual)?),
            sha256_bytes(&serde_json::to_vec(&fixture.expected)?),
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
