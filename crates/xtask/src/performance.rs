//! 对同一内置剧本分别测量校验、VM 装配和会话推进的墙钟耗时。

use std::env::consts::{ARCH, OS};
use std::path::Path;
use std::time::{Duration, Instant};

use historia_luau::{
    RunStop, Scenario, Script, drive_scenario, load_all, load_scene_named, run_scenario,
};

use crate::{Result, paths::Project};

const USAGE: &str = "cargo performance [--samples 1..=1000]";
const DEFAULT_SAMPLES: usize = 20;
const MAX_SAMPLES: usize = 1_000;
const FIXTURE: &str = "scenarios/verification";
const FIXTURE_SCENE: &str = "letter";

struct Route {
    seed: u64,
    choices: &'static [&'static str],
    events: &'static [&'static str],
    ending: &'static str,
}

const ROUTES: &[Route] = &[
    Route {
        seed: 0,
        choices: &["deliver"],
        events: &[
            "morning",
            "morning",
            "flood",
            "ferry_tip",
            "ferry_departure",
            "evening",
        ],
        ending: "ending.ferry",
    },
    Route {
        seed: 0,
        choices: &["ask-neighbor"],
        events: &[
            "morning",
            "morning",
            "neighbor_offer",
            "flood",
            "ferry_departure",
            "evening",
        ],
        ending: "ending.ford",
    },
];

struct Samples {
    batch_validation: Vec<Duration>,
    validation: Vec<Duration>,
    assembly: Vec<Duration>,
    cached_assembly: Vec<Duration>,
    execution: Vec<Vec<Duration>>,
}

pub(super) fn run(project: &Project, args: &[&str]) -> Result {
    if matches!(args, ["-h" | "--help"]) {
        println!("{USAGE}（默认 {DEFAULT_SAMPLES} 次）");
        return Ok(());
    }
    let count = sample_count(args)?;
    let path = project.root().join(FIXTURE);
    let scenario = load_scene_named(&path, Some(FIXTURE_SCENE))?;
    let digest = scenario.content_digest();

    warmup_and_verify_routes(&scenario)?;
    let mut samples = collect_samples(&path, &scenario, digest, count)?;
    print_report(&scenario, digest, &mut samples);
    Ok(())
}

fn warmup_and_verify_routes(scenario: &Scenario) -> Result {
    // 先预热并用正式轨迹核对计时所用的固定走法。
    for route in ROUTES {
        let report = run_scenario(scenario, route.seed, route.choices);
        check_ending(route, &report.stop)?;
        if report.events.iter().any(|event| !event.committed)
            || !report
                .events
                .iter()
                .map(|event| event.event.as_str())
                .eq(route.events.iter().copied())
        {
            return Err(format!("基准走法 {:?} 的事件顺序与预期不同", route.choices).into());
        }
    }
    Ok(())
}

fn collect_samples(
    path: &Path,
    scenario: &Scenario,
    digest: &str,
    count: usize,
) -> Result<Samples> {
    let reference = load_all(path)?;
    let mut batch_validation = Vec::with_capacity(count);
    let mut validation = Vec::with_capacity(count);
    let mut assembly = Vec::with_capacity(count);
    let mut cached_assembly = Vec::with_capacity(count);
    let mut execution: Vec<_> = ROUTES.iter().map(|_| Vec::with_capacity(count)).collect();
    for _ in 0..count {
        let start = Instant::now();
        let batch = load_all(path)?;
        batch_validation.push(start.elapsed());
        if batch.len() != reference.len()
            || batch.iter().zip(&reference).any(|(current, baseline)| {
                current.scene_id != baseline.scene_id
                    || current.content_digest() != baseline.content_digest()
            })
        {
            return Err(format!("测量期间场景顺序或内容已变更 {FIXTURE}").into());
        }

        let start = Instant::now();
        let loaded = load_scene_named(path, Some(FIXTURE_SCENE))?;
        validation.push(start.elapsed());
        if loaded.content_digest() != digest {
            return Err(format!("测量期间剧本内容已变更 {FIXTURE}").into());
        }

        // 同一轮使用刚加载的场景创建两台独立 VM，分开记录首次编译和复用。
        for times in [&mut assembly, &mut cached_assembly] {
            let start = Instant::now();
            let script = Script::new(&loaded)?;
            times.push(start.elapsed());
            drop(script);
        }

        for (route, times) in ROUTES.iter().zip(&mut execution) {
            let mut session = scenario.new_session(route.seed)?;
            let mut script = Script::new(scenario)?;
            let start = Instant::now();
            let stop = drive_scenario(&mut session, &mut script, route.choices)?;
            times.push(start.elapsed());
            check_ending(route, &stop)?;
        }
    }
    Ok(Samples {
        batch_validation,
        validation,
        assembly,
        cached_assembly,
        execution,
    })
}

fn print_report(scenario: &Scenario, digest: &str, samples: &mut Samples) {
    println!("墙钟耗时（纳秒），用于性能基线");
    println!(
        "平台={OS}/{ARCH} debug_assertions={}",
        cfg!(debug_assertions)
    );
    println!(
        "路径={FIXTURE} 剧本={} 场景={FIXTURE_SCENE} 版本={} 内容摘要={digest}",
        scenario.id, scenario.version
    );
    print_stats("整包全部场景读取与校验", &mut samples.batch_validation);
    print_stats("指定场景读取与校验", &mut samples.validation);
    print_stats("Luau VM 首次装配（含编译）", &mut samples.assembly);
    print_stats(
        "Luau VM 再次装配（复用字节码）",
        &mut samples.cached_assembly,
    );
    for (route, times) in ROUTES.iter().zip(&mut samples.execution) {
        println!(
            "种子={} 选择={:?} 回调次数={} 结局={}",
            route.seed,
            route.choices,
            route.events.len(),
            route.ending
        );
        print_stats("会话推进与 Luau 回调", times);
    }
}

fn sample_count(args: &[&str]) -> Result<usize> {
    match args {
        [] => Ok(DEFAULT_SAMPLES),
        ["--samples", count] => count
            .parse::<usize>()
            .ok()
            .filter(|count| (1..=MAX_SAMPLES).contains(count))
            .ok_or_else(|| {
                format!("样本次数应为 1 到 {MAX_SAMPLES} 的整数，收到 {count:?}").into()
            }),
        _ => Err(format!("用法 {USAGE}，收到 {args:?}").into()),
    }
}

fn check_ending(route: &Route, stop: &RunStop) -> Result {
    if matches!(stop, RunStop::Ended { key } if key == route.ending) {
        return Ok(());
    }
    Err(format!(
        "基准走法 {:?} 应到达结局 {}，实际为 {stop:?}",
        route.choices, route.ending
    )
    .into())
}

fn print_stats(label: &str, samples: &mut [Duration]) {
    let (min, median, p95) = statistics(samples);
    println!(
        "{label} count={} min={min} median={median} p95={p95}",
        samples.len()
    );
}

fn statistics(samples: &mut [Duration]) -> (u128, u128, u128) {
    samples.sort_unstable();
    let count = samples.len();
    let min = samples[0].as_nanos();
    let median = samples[(count - 1) / 2]
        .as_nanos()
        .midpoint(samples[count / 2].as_nanos());
    // P95 取最近秩的实测样本，偶数样本的中位数取居中两项的平均值。
    let p95 = samples[(95 * count).div_ceil(100) - 1].as_nanos();
    (min, median, p95)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_count_accepts_default_and_boundaries() -> Result {
        assert_eq!(sample_count(&[])?, 20);
        assert_eq!(sample_count(&["--samples", "1"])?, 1);
        assert_eq!(sample_count(&["--samples", "1000"])?, 1000);
        for (args, expected_fragment) in [
            (["--samples", "0"], "样本次数应为 1 到 1000"),
            (["--samples", "1001"], "样本次数应为 1 到 1000"),
            (["--samples", "missing"], "样本次数应为 1 到 1000"),
            (["--unknown", "5"], "用法"),
        ] {
            let error = sample_count(&args)
                .err()
                .ok_or_else(|| format!("参数 {args:?} 应被拒绝"))?
                .to_string();
            assert!(
                error.contains(expected_fragment),
                "参数 {args:?} 的错误应包含 {expected_fragment:?}，实际为：{error}"
            );
        }
        Ok(())
    }

    #[test]
    fn statistics_use_sorted_samples_and_nearest_rank_p95() {
        assert_eq!(statistics(&mut [Duration::from_nanos(7)]), (7, 7, 7));
        let mut samples: Vec<_> = (1..=20)
            .rev()
            .map(|index| Duration::from_nanos(index * 2))
            .collect();
        assert_eq!(statistics(&mut samples), (2, 21, 38));
    }
}
