//! 解析无窗口试跑参数并输出可复验的 JSON 结果。

use std::ffi::OsString;
use std::path::Path;

use historia_luau::{RunStop, load_scene_named, run_scenario};

pub(super) const USAGE: &str = "cargo scenario run <路径> [--scene <场景>] [--seed <整数>] [--choice <选项 ID>]... [--expect-ending <词条键>]";

pub(super) fn run(path: &Path, args: &[OsString]) -> crate::Result {
    let options = Options::parse(args)?;
    let scenario = load_scene_named(path, options.scene)?;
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
    scene: Option<&'a str>,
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
                Some("--scene") if options.scene.is_none() => options.scene = Some(value),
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

        let default_options = Options::parse(&[]).expect("empty options should use defaults");
        assert_eq!(default_options, Options::default());

        let duplicate_seed = ["--seed", "0", "--seed", "1"].map(OsString::from);
        let error = Options::parse(&duplicate_seed)
            .expect_err("duplicate --seed should fail")
            .to_string();
        assert!(error.contains("未知或重复的参数"), "实际错误：{error}");

        let duplicate_ending =
            ["--expect-ending", "ending.a", "--expect-ending", "ending.b"].map(OsString::from);
        let error = Options::parse(&duplicate_ending)
            .expect_err("duplicate --expect-ending should fail")
            .to_string();
        assert!(error.contains("未知或重复的参数"), "实际错误：{error}");
    }

    #[test]
    fn parse_rejects_missing_empty_flag_like_unknown_and_invalid_seed_values() {
        for (case, raw_args, expected_fragment) in [
            ("缺少 --seed 值", vec!["--seed"], "需要有效的值"),
            ("缺少 --choice 值", vec!["--choice"], "需要有效的值"),
            (
                "缺少 --expect-ending 值",
                vec!["--expect-ending"],
                "需要有效的值",
            ),
            ("空参数值", vec!["--choice", ""], "需要有效的值"),
            (
                "紧跟另一标志",
                vec!["--seed", "--choice", "ask"],
                "需要有效的值",
            ),
            ("未知标志", vec!["--unknown", "value"], "未知或重复的参数"),
        ] {
            let args: Vec<_> = raw_args.into_iter().map(OsString::from).collect();
            let error = Options::parse(&args)
                .expect_err(&format!("{case} 应报错"))
                .to_string();
            assert!(
                error.contains(expected_fragment),
                "{case} 的错误应包含 {expected_fragment:?}，实际为：{error}"
            );
        }

        for invalid_seed in ["abc", "-1", "999999999999999999999999"] {
            let args = ["--seed", invalid_seed].map(OsString::from);
            assert!(
                Options::parse(&args).is_err(),
                "非法 seed {invalid_seed:?} 应报错"
            );
        }
    }
}
