//! 复用 `aoidos-xtask::diagnostics` 运行 Miri、AddressSanitizer、依赖审计与行覆盖率。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use aoidos_xtask::diagnostics::{self as kit, MiriSpec};
use serde_json::Value;

use crate::paths::{self, ASAN_PACKAGES, Project};
use crate::tools::{LLVM_COV, install_lock};
use crate::{Result, command};

const LINE_BASELINE: f64 = 85.0;
const TEST_SOURCES: &str = r"(^|[/\\])(tests[/\\]|tests?\.rs$)";

const MIRI_SPEC: MiriSpec<'_> = MiriSpec {
    lib_packages: &["historia-core"],
    bin_targets: &[("xtask", "xtask")],
};

pub(crate) fn dependency_audit(project: &Project) -> Result {
    kit::dependency_audit_locked(project.kit(), "deny.toml")
}

pub(crate) fn miri(project: &Project) -> Result {
    // 执行领域和工具单测，嵌入 Luau VM 的测试由 AddressSanitizer 原生执行。
    kit::miri_locked(project.kit(), &MIRI_SPEC)
}

pub(crate) fn sanitize(project: &Project) -> Result {
    kit::sanitize(project.kit(), &ASAN_PACKAGES, true)
}

pub(crate) fn coverage(project: &Project) -> Result {
    let toolchain = project.rust_toolchain()?;
    let toolchain = toolchain.as_str();
    let _lock = install_lock(project, "coverage")?;
    let (directory, report_path, summary_path) = prepare_coverage_paths(project)?;

    kit::ensure_rustup_components(project.kit(), toolchain, &["llvm-tools"])?;
    let tool = LLVM_COV.install(project.kit())?;
    let mut cargo = cargo_on(project, toolchain);
    let metadata = crate::metadata::load_no_deps_with(&mut cargo)?;

    run_llvm_cov(project, toolchain, &tool, &report_path)?;

    let llvm_report: Value = serde_json::from_slice(&fs::read(&report_path)?)?;
    validate_coverage_report(&llvm_report)?;
    let summary = kit::format_coverage_summary(&llvm_report, &metadata, LINE_BASELINE)?;
    if summary
        .lines()
        .any(|line| line.trim_start().starts_with("TOTAL") && line.contains("无可执行行"))
    {
        return Err("LLVM coverage 没有第一方可执行行统计".into());
    }
    fs::write(&summary_path, &summary)?;
    print!("{summary}");
    println!("报告目录：{}", directory.display());
    Ok(())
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

    use super::{MIRI_SPEC, validate_coverage_report};
    use crate::Result;
    use crate::paths::MIRI_PACKAGES;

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
