//! 解析无窗口试跑参数并输出可复验的 JSON 结果。

use std::ffi::OsString;
use std::path::Path;

use historia_luau::{RunStop, load, run_scenario};

pub(super) const USAGE: &str =
    "cargo scenario run <路径> [--seed <整数>] [--choice <选项 ID>]... [--expect-ending <词条键>]";

pub(super) fn run(path: &Path, args: &[OsString]) -> crate::Result {
    let options = Options::parse(args)?;
    let scenario = load(path)?;
    let report = run_scenario(&scenario, options.seed, &options.choices);
    println!("{}", serde_json::to_string_pretty(&report)?);
    match report.stop {
        RunStop::Ended { key } => {
            if let Some(expected) = options.ending
                && key != expected
            {
                return Err(format!("预期结局 {expected:?}，实际为 {key:?}").into());
            }
            Ok(())
        }
        RunStop::Exhausted => Err("排程已耗尽，剧本尚未到达结局".into()),
        RunStop::Failed { diagnostic } => Err(diagnostic.into()),
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Options<'a> {
    seed: u64,
    choices: Vec<&'a str>,
    ending: Option<&'a str>,
}

impl<'a> Options<'a> {
    fn parse(args: &'a [OsString]) -> crate::Result<Self> {
        let mut options = Self::default();
        let mut seed = None;
        let mut tokens = args.iter();
        while let Some(flag) = tokens.next() {
            let value = tokens
                .next()
                .and_then(|value| value.to_str())
                .filter(|value| !value.is_empty() && !value.starts_with("--"))
                .ok_or_else(|| format!("参数 {flag:?} 需要有效的值\n{USAGE}"))?;
            match flag.to_str() {
                Some("--seed") if seed.is_none() => seed = Some(value.parse()?),
                Some("--choice") => options.choices.push(value),
                Some("--expect-ending") if options.ending.is_none() => options.ending = Some(value),
                _ => return Err(format!("未知或重复的参数 {flag:?}\n{USAGE}").into()),
            }
        }
        options.seed = seed.unwrap_or_default();
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    #[test]
    fn parse_preserves_choice_order_and_rejects_duplicates() {
        let args = [
            "--choice",
            "ask",
            "--seed",
            "42",
            "--choice",
            "keep",
            "--expect-ending",
            "ending.good",
        ]
        .map(OsString::from);
        let options = Options::parse(&args).expect("valid options");
        assert_eq!(options.seed, 42);
        assert_eq!(options.choices, ["ask", "keep"]);
        assert_eq!(options.ending, Some("ending.good"));
        let duplicate = ["--seed", "0", "--seed", "1"].map(OsString::from);
        assert!(Options::parse(&duplicate).is_err());
    }
}
