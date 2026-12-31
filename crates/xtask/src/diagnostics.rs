//! 复用 `yuki-xtask::diagnostics` 运行 Miri、AddressSanitizer、依赖审计与行覆盖率。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use yuki_xtask::diagnostics::{self as kit, MiriHome, MiriMode, MiriSpec};

use crate::paths::{self, ASAN_PACKAGES, MIRI_PACKAGES, Project};
use crate::tools::install_lock;
use crate::{Result, command};

const LINE_BASELINE: f64 = 85.0;
const TEST_SOURCES: &str = r"(^|[/\\])(tests[/\\]|tests?\.rs$)";

const MIRI_SPEC: MiriSpec<'_> = MiriSpec {
    lib_packages: &["historia-core"],
    bin_targets: &[("xtask", "xtask")],
};

pub(crate) fn dependency_audit(project: &Project) -> Result {
    kit::dependency_audit(project.kit(), "deny.toml")
}

pub(crate) fn miri(project: &Project, arguments: &[&str]) -> Result {
    let args = parse_diagnostic_args(arguments, Diagnostic::Miri)?;
    // 只执行已选的纯 Rust 目标，嵌入 Luau VM 的测试由 AddressSanitizer 原生执行。
    with_miri_targets(&args.packages, |spec| {
        args.home.run(project.kit(), args.mode, spec)
    })
}

fn with_miri_targets(packages: &[&str], run: impl FnOnce(&MiriSpec<'_>) -> Result) -> Result {
    let libraries = MIRI_SPEC
        .lib_packages
        .iter()
        .copied()
        .filter(|name| packages.contains(name))
        .collect::<Vec<_>>();
    let binaries = MIRI_SPEC
        .bin_targets
        .iter()
        .copied()
        .filter(|(owner, _)| packages.contains(owner))
        .collect::<Vec<_>>();
    if libraries.is_empty() && binaries.is_empty() {
        return Err("计划中没有 Miri 目标".into());
    }
    run(&MiriSpec {
        lib_packages: &libraries,
        bin_targets: &binaries,
    })
}

pub(crate) fn sanitize(project: &Project, arguments: &[&str]) -> Result {
    let args = parse_diagnostic_args(arguments, Diagnostic::Asan)?;
    kit::sanitize(project.kit(), &args.packages, true)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Diagnostic {
    Miri,
    Asan,
}

#[derive(Debug)]
struct DiagnosticArgs {
    packages: Vec<&'static str>,
    mode: MiriMode,
    home: MiriHome,
}

fn parse_diagnostic_args(arguments: &[&str], kind: Diagnostic) -> Result<DiagnosticArgs> {
    let registered: &[&'static str] = match kind {
        Diagnostic::Miri => &MIRI_PACKAGES,
        Diagnostic::Asan => &ASAN_PACKAGES,
    };
    let mut packages = None;
    let mut mode = MiriMode::Full;
    let mut home = MiriHome::Shared;
    for &flag in arguments {
        match flag {
            "--quick" if kind == Diagnostic::Miri && mode == MiriMode::Full => {
                mode = MiriMode::Quick
            }
            "--isolated" if kind == Diagnostic::Miri && home == MiriHome::Shared => {
                home = MiriHome::Isolated
            }
            _ if let Some(list) = flag.strip_prefix("--packages=")
                && packages.is_none() =>
            {
                let mut requested = Vec::new();
                for name in list.split(',') {
                    if name.is_empty() {
                        return Err("--packages= 包含空包名".into());
                    }
                    if !registered.contains(&name) {
                        return Err(format!(
                            "未注册的诊断包 {name}，可用包为 {}",
                            registered.join(", ")
                        )
                        .into());
                    }
                    if requested.contains(&name) {
                        return Err(format!("重复包名 {name}").into());
                    }
                    requested.push(name);
                }
                // 命令行只决定范围，执行顺序由仓库的目标登记表决定。
                packages = Some(
                    registered
                        .iter()
                        .copied()
                        .filter(|name| requested.contains(name))
                        .collect(),
                );
            }
            _ => return Err(format!("未知或重复诊断参数 {flag}").into()),
        }
    }
    Ok(DiagnosticArgs {
        packages: packages.unwrap_or_else(|| registered.to_vec()),
        mode,
        home,
    })
}

pub(crate) fn coverage(project: &Project) -> Result {
    let toolchain = project.rust_toolchain()?;
    let toolchain = toolchain.as_str();
    let _lock = install_lock(project, "coverage")?;
    let (directory, report_path, summary_path) = prepare_coverage_paths(project)?;

    let tool = kit::prepare_coverage(project.kit())?;
    let mut cargo = cargo_on(project, toolchain);
    let metadata = crate::metadata::load_no_deps_with(&mut cargo)?;

    run_llvm_cov(project, toolchain, &tool, &report_path)?;

    let llvm_report: Value = serde_json::from_slice(&fs::read(&report_path)?)?;
    let summary = workspace_coverage(&llvm_report, &metadata)?;
    fs::write(&summary_path, &summary)?;
    print!("{summary}");
    println!("报告目录：{}", directory.display());
    Ok(())
}

fn workspace_coverage(
    report: &Value,
    metadata: &crate::metadata::WorkspaceMetadata,
) -> Result<String> {
    validate_coverage_report(report)?;
    let summary = kit::format_coverage_summary(report, metadata, LINE_BASELINE)?;
    // 以 Kit 完成源码归属和测试文件过滤后的每包统计为准。允许未命中，拒绝整包漏计。
    if let Some(row) = summary
        .lines()
        .find(|row| row.split_whitespace().nth(1) == Some("0/0"))
    {
        return Err(format!("LLVM coverage 缺少可执行行统计：{}", row.trim()).into());
    }
    Ok(summary)
}

fn prepare_coverage_paths(project: &Project) -> Result<(PathBuf, PathBuf, PathBuf)> {
    let directory = project.root().join("target/rust-coverage");
    let report_path = directory.join("coverage.json");
    let summary_path = directory.join("summary.txt");
    fs::create_dir_all(&directory)?;
    // 先清理两个已知报告路径，检查失败时不会把上一次的报告当成新结果。
    for path in [&report_path, &summary_path] {
        paths::remove_file_if_exists(path)?;
    }
    Ok((directory, report_path, summary_path))
}

fn run_llvm_cov(project: &Project, toolchain: &str, tool: &Path, report_path: &Path) -> Result {
    command::run(
        project
            .command("rustup")
            .args(["run", toolchain])
            .arg(tool)
            .env_remove("CARGO")
            .env_remove("LLVM_COV")
            .env_remove("LLVM_PROFDATA")
            .env(
                "CARGO_TARGET_DIR",
                project.root().join("target/coverage-build"),
            )
            .args([
                "llvm-cov",
                "--locked",
                "--workspace",
                "--features",
                "historia-bevy/workshop",
                "--json",
                "--summary-only",
            ])
            // Windows 下桌面包的长编译命令可能改用响应文件，包装器无法据此识别包名。
            .args(cfg!(windows).then_some("--no-rustc-wrapper"))
            .args(["--ignore-filename-regex", TEST_SOURCES, "--output-path"])
            .arg(report_path),
    )
}

fn validate_coverage_report(report: &Value) -> Result {
    if report["type"] != "llvm.coverage.json.export" {
        return Err("不支持的 LLVM coverage JSON 格式".into());
    }
    let data = report["data"].as_array().ok_or("LLVM coverage 缺少结果")?;
    if data.len() != 1 {
        return Err("LLVM coverage 必须包含一个合并结果".into());
    }
    Ok(())
}

fn cargo_on(project: &Project, toolchain: &str) -> Command {
    let mut command = project.command("rustup");
    command
        .args(["run", toolchain, "cargo"])
        .env_remove("CARGO");
    command
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn miri_spec_matches_registered_miri_packages() {
        let configured: Vec<&str> = MIRI_SPEC
            .lib_packages
            .iter()
            .copied()
            .chain(MIRI_SPEC.bin_targets.iter().map(|(package, _)| *package))
            .collect();
        assert_eq!(configured, MIRI_PACKAGES);
    }

    #[test]
    fn miri_selection_maps_packages_to_real_library_and_binary_targets() -> Result {
        let defaults = parse_diagnostic_args(&[], Diagnostic::Miri)?;
        assert_eq!(defaults.packages, MIRI_PACKAGES);
        assert_eq!(defaults.mode, MiriMode::Full);
        assert_eq!(defaults.home, MiriHome::Shared);
        let core = parse_diagnostic_args(&["--packages=historia-core"], Diagnostic::Miri)?;
        with_miri_targets(&core.packages, |spec| {
            assert_eq!(spec.lib_packages, ["historia-core"]);
            assert!(spec.bin_targets.is_empty());
            Ok(())
        })?;
        let tools = parse_diagnostic_args(
            &["--quick", "--packages=xtask", "--isolated"],
            Diagnostic::Miri,
        )?;
        assert_eq!(tools.mode, MiriMode::Quick);
        assert_eq!(tools.home, MiriHome::Isolated);
        with_miri_targets(&tools.packages, |spec| {
            assert!(spec.lib_packages.is_empty());
            assert_eq!(spec.bin_targets, [("xtask", "xtask")]);
            Ok(())
        })?;
        let both = parse_diagnostic_args(&["--packages=xtask,historia-core"], Diagnostic::Miri)?;
        assert_eq!(both.packages, MIRI_PACKAGES);
        Ok(())
    }

    #[test]
    fn sanitizer_uses_registered_package_order() -> Result {
        let defaults = parse_diagnostic_args(&[], Diagnostic::Asan)?;
        assert_eq!(defaults.packages, ASAN_PACKAGES);
        let partial = parse_diagnostic_args(&["--packages=xtask,historia-luau"], Diagnostic::Asan)?;
        assert_eq!(partial.packages, ["historia-luau", "xtask"]);
        Ok(())
    }

    #[test]
    #[allow(clippy::expect_used, reason = "逐项检查参数拒绝原因")]
    fn diagnostics_reject_ineligible_or_duplicate_inputs_before_running_tools() {
        for kind in [Diagnostic::Miri, Diagnostic::Asan] {
            for (args, expected) in [
                (&["--packages="][..], "空包名"),
                (&["--packages=xtask,"], "空包名"),
                (&["--packages=xtask,xtask"], "重复包名 xtask"),
                (
                    &["--packages=historia-bevy"],
                    "未注册的诊断包 historia-bevy",
                ),
                (
                    &["--packages=historia-core", "--packages=xtask"],
                    "重复诊断参数",
                ),
                (&["--unknown"], "未知或重复"),
            ] {
                let error = parse_diagnostic_args(args, kind)
                    .expect_err("应拒绝无效参数")
                    .to_string();
                assert!(error.contains(expected), "{kind:?} {args:?} 诊断为 {error}");
            }
        }
        for flag in ["--quick", "--isolated"] {
            for (kind, args) in [
                (Diagnostic::Miri, &[flag, flag][..]),
                (Diagnostic::Asan, &[flag][..]),
            ] {
                let error = parse_diagnostic_args(args, kind)
                    .expect_err("选项仅可用于 Miri 一次")
                    .to_string();
                assert!(error.contains(flag), "{kind:?} {args:?} 诊断为 {error}");
            }
        }
        let error = parse_diagnostic_args(&["--packages=historia-luau"], Diagnostic::Miri)
            .expect_err("Miri 不接受依赖原生 VM 的包")
            .to_string();
        assert!(error.contains("historia-luau"), "{error}");
    }

    #[test]
    fn workspace_coverage_rejects_missing_members_but_accepts_zero_hits() -> Result {
        let members = ["core", "desktop"];
        let metadata = crate::metadata::parse_workspace_metadata(&json!({
            "workspace_members": members,
            "packages": members.map(|name| json!({
                "id": name,
                "name": name,
                "manifest_path": format!("/repo/{name}/Cargo.toml"),
                "dependencies": [],
            })),
        }))?;
        let report = |filename: &str, count: u64| {
            json!({
                "type": "llvm.coverage.json.export",
                "data": [{"files": [
                    {"filename": "/repo/core/src/lib.rs", "summary": {"lines": {"covered": 1, "count": 1}}},
                    {"filename": filename, "summary": {"lines": {"covered": 0, "count": count}}},
                ]}],
            })
        };
        for invalid in [
            report("/repo/other/src/main.rs", 1),
            report("/repo/desktop/src/tests.rs", 1),
            report("/repo/desktop/src/main.rs", 0),
        ] {
            let error = workspace_coverage(&invalid, &metadata)
                .err()
                .ok_or("已有核心统计时仍应拒绝缺少桌面包的报告")?
                .to_string();
            assert!(error.contains("desktop"), "{error}");
        }
        let summary = workspace_coverage(&report("/repo/desktop/src/main.rs", 1), &metadata)?;
        assert!(summary.contains("0/1"), "{summary}");
        assert!(summary.contains("1/2"), "{summary}");
        Ok(())
    }

    #[test]
    fn validate_coverage_report_rejects_bad_type_and_non_single_data() -> Result {
        validate_coverage_report(&json!({
            "type": "llvm.coverage.json.export",
            "data": [{}]
        }))?;
        let bad_type = validate_coverage_report(&json!({"type": "other", "data": [{}]}))
            .err()
            .ok_or("不支持的报告类型应报错")?
            .to_string();
        assert!(
            bad_type.contains("不支持的 LLVM coverage"),
            "实际：{bad_type}"
        );

        let empty_data = validate_coverage_report(&json!({
            "type": "llvm.coverage.json.export",
            "data": []
        }))
        .err()
        .ok_or("空 data 数组应报错")?
        .to_string();
        assert!(empty_data.contains("合并结果"), "实际：{empty_data}");
        Ok(())
    }
}
