//! 解析基准命令，避免同一组覆盖值使两个对照档位混淆。

use std::collections::BTreeMap;

use crate::Result;

pub(super) const USAGE: &str =
    "cargo performance [--samples 1..=1000] [--scale both|none|small|medium]
默认测量 20 轮，先运行原剧本，再运行 small 和 medium 两档。--scale none 只运行原剧本。
明确选择 small 或 medium 时可覆盖任意维度
  --facts 1..=10000  --relationships 0..=10000  --rules 0..=10000
  --pool 0..=10000   --timeline 0..=100000";

const DEFAULT_SAMPLES: usize = 20;
const MAX_SAMPLES: usize = 1_000;

#[derive(Debug)]
pub(super) struct Options {
    pub samples: usize,
    pub scales: Vec<Scale>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Scale {
    pub name: &'static str,
    pub facts: usize,
    pub relationships: usize,
    pub rules: usize,
    pub pool: usize,
    pub timeline: usize,
}

const SMALL: Scale = Scale {
    name: "small",
    facts: 1_000,
    relationships: 100,
    rules: 1_000,
    pool: 100,
    timeline: 10_000,
};

const MEDIUM: Scale = Scale {
    name: "medium",
    facts: 10_000,
    relationships: 1_000,
    rules: 10_000,
    pool: 1_000,
    timeline: 100_000,
};

pub(super) fn parse(args: &[&str]) -> Result<Options> {
    let mut values = BTreeMap::new();
    for pair in args.chunks(2) {
        let flag = pair[0];
        if !matches!(
            flag,
            "--samples"
                | "--scale"
                | "--facts"
                | "--relationships"
                | "--rules"
                | "--pool"
                | "--timeline"
        ) {
            return Err(format!("未知参数 {flag:?}\n{USAGE}").into());
        }
        let value = *pair
            .get(1)
            .ok_or_else(|| format!("参数 {flag} 缺少值\n{USAGE}"))?;
        if values.insert(flag, value).is_some() {
            return Err(format!("参数 {flag} 重复指定").into());
        }
    }
    let samples = values
        .remove("--samples")
        .map(|value| parse_range(value, "--samples", 1, MAX_SAMPLES))
        .transpose()?
        .unwrap_or(DEFAULT_SAMPLES);
    let mut scales = match values.remove("--scale").unwrap_or("both") {
        "both" => vec![SMALL, MEDIUM],
        "none" => Vec::new(),
        "small" => vec![SMALL],
        "medium" => vec![MEDIUM],
        value => {
            return Err(format!("--scale 应为 both、none、small 或 medium，收到 {value:?}").into());
        }
    };
    if let [scale] = scales.as_mut_slice() {
        for (flag, field, min, max) in [
            ("--facts", &mut scale.facts, 1, 10_000),
            ("--relationships", &mut scale.relationships, 0, 10_000),
            ("--rules", &mut scale.rules, 0, 10_000),
            ("--pool", &mut scale.pool, 0, 10_000),
            ("--timeline", &mut scale.timeline, 0, 100_000),
        ] {
            if let Some(value) = values.get(flag) {
                *field = parse_range(value, flag, min, max)?;
            }
        }
    } else if !values.is_empty() {
        return Err("自定义规模参数要求明确指定单档 --scale small 或 --scale medium".into());
    }
    Ok(Options { samples, scales })
}

fn parse_range(value: &str, option: &str, min: usize, max: usize) -> Result<usize> {
    value
        .parse::<usize>()
        .ok()
        .filter(|parsed| (min..=max).contains(parsed))
        .ok_or_else(|| format!("{option} 应为 {min} 到 {max} 的整数，收到 {value:?}").into())
}

#[cfg(test)]
mod tests;
