//! 使用固定 Rust 工具链运行 Miri、AddressSanitizer 和行覆盖率。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::tools::{NIGHTLY, Tool, install_lock};
use crate::{Result, command, paths::Project};

const TOOLCHAIN_INSTALL_TIME: Duration = Duration::from_secs(900);
const LINE_BASELINE: f64 = 85.0;
const TEST_SOURCES: &str = r"(^|[/\\])(tests[/\\]|tests?\.rs$)";

pub(crate) fn dependency_audit(project: &Project) -> Result {
    let tool = Tool::CargoDeny.install(project)?;
    command::run(project.command(tool).args([
        "--locked",
        "--config",
        "deny.toml",
        "check",
        "--hide-inclusion-graph",
    ]))
}

pub(crate) fn miri(project: &Project) -> Result {
    ensure_components(project, NIGHTLY, &["miri", "rust-src"])?;
    let sysroot = project.cache().join("miri-sysroot").join(NIGHTLY);
    let miri_command = || {
        let mut command = cargo_on(project, NIGHTLY);
        command
            .arg("miri")
            .env("CARGO_TARGET_DIR", project.root().join("target/miri"))
            .env("MIRI_SYSROOT", &sysroot)
            .env_remove("MIRIFLAGS")
            .env_remove("MIRI")
            .env_remove("MIRI_LIB_SRC")
            .env_remove("MIRI_NO_STD");
        command
    };

    // 指定 MIRI_SYSROOT 后 Miri 的 test 会跳过自动构建，须先执行 setup。
    {
        let _lock = install_lock(project, "miri-sysroot")?;
        command::run(miri_command().arg("setup"))?;
    }
    // 这里执行领域和工具单测，嵌入 Luau VM 的测试由 AddressSanitizer 原生执行。
    command::run(miri_command().args([
        "test",
        "--locked",
        "-p",
        "historia-core",
        "--lib",
        "-p",
        "xtask",
        "--bin",
        "xtask",
    ]))
}

pub(crate) fn sanitize(project: &Project) -> Result {
    let output = command::output(
        project
            .command("rustc")
            .env_remove("RUSTUP_TOOLCHAIN")
            .arg("-vV"),
    )?;
    let version = String::from_utf8(output.stdout)?;
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .ok_or("rustc -vV 缺少 host 字段")?;
    if !matches!(host, "x86_64-unknown-linux-gnu" | "aarch64-apple-darwin") {
        return Err(format!("当前未接入 {host} 的 Rust AddressSanitizer").into());
    }

    ensure_components(project, NIGHTLY, &["rust-src"])?;
    // 指定目标三元组，令 Cargo 只为目标 crate 应用 sanitizer 参数。
    command::run(
        cargo_on(project, NIGHTLY)
            .env("CARGO_TARGET_DIR", project.root().join("target/asan"))
            .env("CARGO_ENCODED_RUSTFLAGS", "-Zsanitizer=address")
            .env("CARGO_ENCODED_RUSTDOCFLAGS", "-Zsanitizer=address")
            .args([
                "test",
                "--locked",
                "-p",
                "historia-core",
                "-p",
                "historia-luau",
                "-p",
                "xtask",
                "-Zbuild-std",
                "--target",
                host,
            ]),
    )
}

pub(crate) fn coverage(project: &Project) -> Result {
    let toolchain = project.rust_toolchain()?;
    let toolchain = toolchain.as_str();
    let _lock = install_lock(project, "coverage")?;
    let directory = project.root().join("target/rust-coverage");
    let report_path = directory.join("coverage.json");
    let summary_path = directory.join("summary.txt");
    fs::create_dir_all(&directory)?;
    // 先清理两个已知报告路径，检查失败时不会把上一次的报告当成新结果。
    for path in [&report_path, &summary_path] {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    ensure_components(project, toolchain, &["llvm-tools"])?;
    let tool = Tool::LlvmCov.install(project)?;
    let output = command::output(cargo_on(project, toolchain).args([
        "metadata",
        "--locked",
        "--no-deps",
        "--format-version",
        "1",
    ]))?;
    let metadata = serde_json::from_slice(&output.stdout)?;
    let packages = coverage_packages(&metadata)?;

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
                "--json",
                "--summary-only",
            ])
            .args(["--ignore-filename-regex", TEST_SOURCES, "--output-path"])
            .arg(&report_path),
    )?;

    let llvm_report = serde_json::from_slice(&fs::read(report_path)?)?;
    let summary = coverage_summary(&llvm_report, project.root(), &packages)?;
    fs::write(&summary_path, &summary)?;
    print!("{summary}");
    println!("报告目录：{}", directory.display());
    Ok(())
}

fn cargo_on(project: &Project, toolchain: &str) -> Command {
    let mut command = project.command("rustup");
    command
        .args(["run", toolchain, "cargo"])
        .env_remove("CARGO");
    command
}

fn ensure_components(project: &Project, toolchain: &str, components: &[&str]) -> Result {
    let _lock = install_lock(project, "rustup-components")?;
    let installed = command::output(project.command("rustup").args([
        "component",
        "list",
        "--installed",
        "--toolchain",
        toolchain,
    ]));
    if let Ok(output) = installed {
        let available = String::from_utf8(output.stdout)?;
        if components.iter().all(|component| {
            available.lines().any(|line| {
                line.strip_prefix(component)
                    .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('-'))
            })
        }) {
            return Ok(());
        }
    }

    let mut install = project.command("rustup");
    install.args([
        "toolchain",
        "install",
        toolchain,
        "--profile",
        "minimal",
        "--no-self-update",
    ]);
    for component in components {
        install.args(["--component", component]);
    }
    command::timed(&mut install, TOOLCHAIN_INSTALL_TIME)
}

fn coverage_packages(metadata: &Value) -> Result<BTreeMap<PathBuf, &str>> {
    let members = metadata["workspace_members"]
        .as_array()
        .ok_or("Cargo metadata 缺少 workspace_members")?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("Cargo metadata 缺少 packages")?;
    let mut roots = BTreeMap::new();
    for package in packages
        .iter()
        .filter(|package| members.contains(&package["id"]))
    {
        let name = package["name"].as_str().ok_or("Cargo metadata 缺少包名")?;
        let manifest = package["manifest_path"]
            .as_str()
            .ok_or("Cargo metadata 缺少包 manifest")?;
        let directory = Path::new(manifest)
            .parent()
            .ok_or("包 manifest 缺少父目录")?;
        roots.insert(directory.canonicalize()?, name);
        let targets = package["targets"]
            .as_array()
            .ok_or("Cargo metadata 缺少包的 targets")?;
        for target in targets {
            // Cargo 允许 bin 入口位于 crate 目录外，例如 .githooks/hooks.rs。
            let source = target["src_path"]
                .as_str()
                .ok_or("Cargo metadata 缺少构建目标的源码路径")?;
            roots.insert(Path::new(source).canonicalize()?, name);
        }
    }
    if roots.is_empty() {
        return Err("没有可统计覆盖率的 workspace 成员".into());
    }
    Ok(roots)
}

#[derive(Default)]
struct Lines {
    covered: u64,
    count: u64,
}

impl Lines {
    fn add(&mut self, fields: &Value) -> Result {
        let count = fields["count"].as_u64().ok_or("LLVM coverage 缺少行总数")?;
        let covered = fields["covered"]
            .as_u64()
            .ok_or("LLVM coverage 缺少已覆盖行数")?;
        if covered > count {
            return Err("LLVM coverage 的已覆盖行数大于行总数".into());
        }
        self.covered = self.covered.checked_add(covered).ok_or("已覆盖行数溢出")?;
        self.count = self.count.checked_add(count).ok_or("行总数溢出")?;
        Ok(())
    }

    fn summary(&self) -> String {
        if self.count == 0 {
            return "无可执行行".to_owned();
        }
        let percent = self.covered as f64 * 100.0 / self.count as f64;
        format!(
            "{}/{} ({percent:.2}%，{:+.2} 个百分点)",
            self.covered,
            self.count,
            percent - LINE_BASELINE,
        )
    }
}

fn coverage_summary(
    report: &Value,
    root: &Path,
    packages: &BTreeMap<PathBuf, &str>,
) -> Result<String> {
    if report["type"] != "llvm.coverage.json.export" {
        return Err("不支持的 LLVM coverage JSON 格式".into());
    }
    let data = report["data"].as_array().ok_or("LLVM coverage 缺少结果")?;
    let [merged] = data.as_slice() else {
        return Err("LLVM coverage 必须包含一个合并结果".into());
    };
    let files = merged["files"]
        .as_array()
        .ok_or("LLVM coverage 缺少文件数据")?;
    let mut crates: BTreeMap<&str, Lines> = packages
        .values()
        .map(|&name| (name, Lines::default()))
        .collect();
    let mut total = Lines::default();
    for file in files {
        let filename = file["filename"]
            .as_str()
            .ok_or("LLVM coverage 缺少文件名")?;
        let absolute = root.join(filename);
        let absolute = absolute.canonicalize().unwrap_or(absolute);
        if let Some(name) = absolute
            .ancestors()
            .find_map(|directory| packages.get(directory))
        {
            let counts = &file["summary"]["lines"];
            crates.entry(name).or_default().add(counts)?;
            total.add(counts)?;
        }
    }
    if total.count == 0 {
        return Err("LLVM coverage 没有第一方可执行行统计".into());
    }

    let mut summary = format!("Rust 行覆盖率（基准 {LINE_BASELINE:.0}%）\n");
    writeln!(summary, "workspace  {}", total.summary())?;
    for (name, lines) in crates {
        writeln!(summary, "{name}  {}", lines.summary())?;
    }
    summary.push_str("统计排除独立测试源码、生成文件和第三方依赖。同文件内的测试计入统计。\n");
    Ok(summary)
}
