//! 验证工作流的诊断范围、缓存步骤和脚本工具的键。通用发布策略由 yuki-kit 自测。

use crate::Result;

mod rehearsal;

const CI: &str = include_str!("../../../../../.github/workflows/ci.yml");
const WEEKLY: &str = include_str!("../../../../../.github/workflows/weekly.yml");
const COLD_START: &str = include_str!("../../../../../.github/workflows/cold-start.yml");
const REHEARSAL: &str = include_str!("../../../../../.github/workflows/desktop-rehearsal.yml");
const CANDIDATE: &str = include_str!("../../../../../.github/actions/desktop-candidate/action.yml");
const PREREQS: &str =
    include_str!("../../../../../.github/actions/linux-desktop-prereqs/action.yml");
const LUAU_CACHE: &str = include_str!("../../../../../.github/actions/luau-tool-cache/action.yml");
const CACHE: &str = "uses: Yuki-Nagori/yuki-kit/.github/actions/rust-sccache@";
const DEPS_CACHE: &str = "uses: Yuki-Nagori/yuki-kit/.github/actions/rust-deps-cache@";

/// 当前工作流用两格缩进声明作业。按行切分可同时处理 LF 和 CRLF。
fn job_bodies(workflow: &str) -> std::collections::BTreeMap<&str, String> {
    let lines: Vec<_> = workflow
        .lines()
        .skip_while(|line| *line != "jobs:")
        .collect();
    lines
        .chunk_by(|_, next| next.is_empty() || next.starts_with("    "))
        .filter_map(|chunk| {
            let (heading, body) = chunk.split_first()?;
            let name = heading.strip_prefix("  ")?.strip_suffix(':')?;
            Some((name, body.join("\n")))
        })
        .collect()
}

#[test]
fn diagnostics_limit_packages_only_on_pull_requests() {
    let sections = job_bodies(CI);
    for (name, gate, key, selected, full) in [
        (
            "miri",
            "miri",
            "miri_packages",
            r#"cargo ub-check --isolated --quick --packages="$PACKAGES""#,
            "cargo ub-check --isolated",
        ),
        (
            "sanitize-asan",
            "sanitize_asan",
            "asan_packages",
            r#"cargo sanitize --packages="$PACKAGES""#,
            "cargo sanitize",
        ),
    ] {
        let job = &sections[name];
        let lines: Vec<_> = job.lines().map(str::trim).collect();
        let condition = format!("if: needs.changes.outputs.{gate} == 'true'");
        let packages =
            "PACKAGES: ${{ join(fromJSON(needs.changes.outputs.KEY), ',') }}".replace("KEY", key);
        assert!(
            lines.contains(&condition.as_str()),
            "{name} 缺少 {condition}"
        );
        assert!(lines.contains(&packages.as_str()), "{name} 缺少 {packages}");
        let branches = [
            r#"if [[ "$GITHUB_EVENT_NAME" == "pull_request" ]]; then"#,
            selected,
            "else",
            full,
            "fi",
        ];
        assert!(
            lines.windows(branches.len()).any(|block| block == branches),
            "{name} 应在 PR 中选择包，在主分支执行全部目标"
        );
    }
}

#[test]
fn shared_actions_match_direct_kit_dependencies() -> Result {
    let manifest = include_str!("../../../../../Cargo.toml");
    let revision = |name: &str| {
        manifest
            .lines()
            .find(|line| line.starts_with(name))?
            .split_once("rev = \"")?
            .1
            .split_once('"')
            .map(|(rev, _)| rev)
    };
    let rev = revision("yuki-xtask =").ok_or("缺少 yuki-xtask 的固定提交")?;
    assert_eq!(rev.len(), 40);
    assert!(rev.bytes().all(|byte| byte.is_ascii_hexdigit()), "{rev}");
    assert_eq!(revision("yuki-platform ="), Some(rev));
    for source in [
        CI, WEEKLY, COLD_START, REHEARSAL, CANDIDATE, PREREQS, LUAU_CACHE,
    ] {
        for (_, action) in source.lines().filter_map(|line| line.split_once("uses: ")) {
            let Some((repo, target)) = action.split_once("/.github/actions/") else {
                continue;
            };
            if !repo.ends_with("-kit") {
                continue;
            }
            assert_eq!(repo, "Yuki-Nagori/yuki-kit", "共享 Action {target}");
            assert_eq!(
                target.split_once('@').map(|(_, pin)| pin),
                Some(rev),
                "{target}"
            );
        }
    }
    Ok(())
}

#[test]
fn ci_dependency_cache_profiles_and_publication_order() -> Result {
    const BY_PACKAGE: &str = "${{ matrix.package == 'historia-bevy' && 'ci-check' || 'ci-tools' }}";
    const DESKTOP: &str = "if: success() && needs.changes.outputs.full_tests == 'true' && matrix.package == 'historia-bevy'";
    const MAIN: &str =
        "if: success() && github.event_name == 'push' && github.ref == 'refs/heads/main'";
    let jobs = [
        ("changes", "ci-tools", Some(MAIN)),
        ("format", "ci-tools", None),
        ("lint-luau", "ci-tools", None),
        ("dependency-audit", "ci-tools", None),
        ("runner-tests", "ci-tools", None),
        ("git-hooks", "ci-tools", None),
        ("miri", "ci-tools", None),
        ("sanitize-asan", "ci-tools", None),
        ("test-l1", BY_PACKAGE, Some(DESKTOP)),
        ("test-l2", BY_PACKAGE, Some(DESKTOP)),
        ("main-full-tests", "ci-check", Some("if: success()")),
        (
            "lint-clippy",
            "ci-clippy",
            Some("if: success() && matrix.package == 'historia-bevy'"),
        ),
    ];
    let has = |step: &str, field: &str| step.lines().any(|line| line.trim_ascii() == field);
    let matches_cache = |step: &str, profile: &str| {
        has(step, &format!("profile: {profile}"))
            && step
                .lines()
                .map(str::trim_ascii)
                .all(|line| !line.starts_with("cargo-profile:") || line == "cargo-profile: debug")
    };
    let sections = job_bodies(CI);
    let mut expected_calls = 0;
    for (name, profile, publish) in jobs {
        let body = &sections[name];
        let steps: Vec<_> = body.split("\n      - ").collect();
        let find = |needle: &str| {
            steps
                .iter()
                .position(|step| step.contains(needle))
                .ok_or_else(|| format!("{name} 缺少 {needle}"))
        };
        let toolchain = find("/project-toolchain@")?;
        let restore = find(DEPS_CACHE)?;
        let work = find(if name == "changes" {
            "./.github/actions/changed-paths"
        } else {
            "cargo "
        })?;
        assert!(toolchain < restore && restore < work, "{name} 恢复顺序");
        assert!(
            matches_cache(steps[restore], profile),
            "{name} 恢复分组或构建目录"
        );
        assert!(
            steps[restore].lines().map(str::trim_ascii).all(|line| {
                !line.starts_with("if:") && (!line.starts_with("mode:") || line == "mode: restore")
            }),
            "{name} 必须无条件恢复缓存"
        );
        expected_calls += 1;
        let Some(guard) = publish else { continue };

        let save = steps[work + 1..]
            .iter()
            .find(|step| step.contains(DEPS_CACHE) && has(step, "mode: save"))
            .ok_or_else(|| format!("{name} 缺少保存步骤"))?;
        assert!(has(save, guard), "{name} 保存条件");
        assert!(has(steps[restore], "id: deps-cache"), "{name} 缺少恢复标识");
        assert!(
            has(save, "cache-hit: ${{ steps.deps-cache.outputs.cache-hit }}"),
            "{name} 未传递命中状态"
        );
        let target = if profile == BY_PACKAGE {
            "ci-check"
        } else {
            profile
        };
        assert!(matches_cache(save, target), "{name} 保存分组或构建目录");
        if target == "ci-check" {
            assert!(has(save, "save-downloads: \"true\""), "{name} 未共享下载");
            assert!(
                has(
                    save,
                    "downloads-hit: ${{ steps.toolchain.outputs.download-cache-hit }}"
                ),
                "{name} 下载命中状态"
            );
        } else {
            assert!(!save.contains("save-downloads:"), "{name} 不应发布共享下载");
        }
        expected_calls += 1;
    }
    assert_eq!(
        CI.matches(DEPS_CACHE).count(),
        expected_calls,
        "额外的依赖缓存调用"
    );
    Ok(())
}

#[test]
fn rust_cache_wraps_only_the_selected_test_jobs() -> Result {
    let ci_jobs = [
        ("runner-tests", "xtask"),
        ("test-l1", "${{ matrix.package }}"),
        ("test-l2", "${{ matrix.package }}"),
        ("main-full-tests", "workspace"),
    ];
    let weekly_jobs = [("full-tests", "workspace")];
    for (workflow, jobs) in [
        (CI, &ci_jobs[..]),
        (WEEKLY, &weekly_jobs),
        (COLD_START, &[]),
        (REHEARSAL, &[]),
        (CANDIDATE, &[]),
    ] {
        assert_eq!(workflow.matches(CACHE).count(), jobs.len() * 2);
        for line in workflow.lines() {
            if let Some(flag) = line.trim().strip_prefix("compiler-cache:") {
                assert_eq!(flag.trim().trim_matches(['\'', '"']), "false", "包装器冲突");
            }
        }
        if jobs.is_empty() {
            continue;
        }
        let sections = job_bodies(workflow);
        for (name, selection) in jobs {
            let job = &sections[*name];
            let mut steps = job.split("\n      - ");
            let mut next = |needle: &str| {
                steps
                    .find(|step| step.contains(needle))
                    .ok_or_else(|| format!("{name} 缺少步骤或顺序错误：{needle}"))
            };
            next("/rust-deps-cache@")?;
            let restore = next(CACHE)?;
            assert!(restore.starts_with("id: sccache\n"), "{name} 恢复步骤");
            let (pool, size) = match *selection {
                "xtask" => ("headless", "128M"),
                "workspace" => ("desktop", "256M"),
                _ => (
                    "${{ matrix.package == 'historia-bevy' && 'desktop' || 'headless' }}",
                    "${{ matrix.package == 'historia-bevy' && '256M' || '128M' }}",
                ),
            };
            for (key, value) in [("selection", *selection), ("pool", pool), ("size", size)] {
                let expected = format!("{key}: {value}");
                assert!(
                    restore.lines().any(|line| line.trim() == expected),
                    "{name} 恢复步骤缺少 {expected}"
                );
            }
            next(if *name == "runner-tests" {
                "cargo test --locked --package xtask"
            } else {
                "-- test-rust "
            })?;
            let save = next(CACHE)?;
            for input in [
                "if: success()",
                "mode: save",
                "key: ${{ steps.sccache.outputs.key }}",
                "cache-hit: ${{ steps.sccache.outputs.cache-hit }}",
            ] {
                assert!(save.contains(input), "{name} 保存步骤缺少 {input}");
            }
        }
    }
    Ok(())
}

#[test]
fn weekly_luau_cache_wraps_the_coverage_command() -> Result {
    let sections = job_bodies(WEEKLY);
    let job = &sections["diagnostics"];
    let action = "uses: ./.github/actions/luau-tool-cache";
    assert_eq!(job.matches(action).count(), 2, "每周 Luau 缓存步骤数");
    let mut steps = job.split("\n      - ");
    let restore = steps
        .find(|step| step.contains(action))
        .ok_or("缺少恢复步骤")?;
    assert!(restore.starts_with("id: luau-cache\n"), "{restore}");
    let run = steps
        .find(|step| step.contains("id: diagnostic\n"))
        .ok_or("缺少诊断步骤")?;
    assert!(run.contains("run: cargo \"$CARGO_COMMAND\""), "{run}");
    let save = steps
        .find(|step| step.contains(action))
        .ok_or("缺少保存步骤")?;
    for step in [restore, save] {
        assert!(step.contains("matrix.command == 'luau-coverage'"), "{step}");
        assert!(
            step.lines().any(|line| line.trim() == "tool: luau"),
            "{step}"
        );
    }
    for field in [
        "steps.diagnostic.outcome == 'success'",
        "mode: save",
        "cache-hit: ${{ steps.luau-cache.outputs.cache-hit }}",
    ] {
        assert!(save.contains(field), "每周 Luau 缓存缺少 {field}");
    }
    Ok(())
}

#[cfg(all(unix, not(miri)))]
#[test]
fn luau_cache_keys_cover_all_tools_and_reject_unknown_inputs() -> Result {
    let dir = crate::tools::Staging::create(&std::env::temp_dir(), "historia luau cache")?;
    let published = dir.path().join("output");
    let (_, body) = LUAU_CACHE
        .split_once("run: |")
        .ok_or("缺少脚本工具缓存键脚本")?;
    let script = body
        .lines()
        .skip(1)
        .map_while(|line| line.strip_prefix("        "))
        .collect::<Vec<_>>()
        .join("\n");
    // 固定 Ubuntu 的发行版字段，宿主系统与 CI 镜像可以不同。
    let os_release = r#"
source() {
    [[ "$1" == /etc/os-release ]] || return 1
    ID=ubuntu
    VERSION_ID=24.04
}
"#;
    let script = format!("{os_release}{script}");
    let run = |tool: &str, lock: &str, os: &str| -> std::io::Result<_> {
        std::fs::write(&published, "")?;
        std::process::Command::new("/bin/bash")
            .args(["-c", &script])
            .current_dir(dir.path())
            .env_clear()
            .env("GITHUB_OUTPUT", "output")
            .env("RUNNER_OS", os)
            .env("RUNNER_ARCH", "X64")
            .env("TOOL", tool)
            .env("LOCK", lock)
            .output()
    };
    for tool in ["stylua", "luau-lsp", "luau"] {
        let output = run(tool, "digest", "Linux")?;
        assert!(
            output.status.success(),
            "{tool} 缓存键生成失败，{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            std::fs::read_to_string(&published)?,
            format!("key=historia-luau-v1-Linux-X64-ubuntu-24.04-{tool}-digest\n")
        );
    }
    let windows = run("luau", "digest", "Windows")?;
    assert!(windows.status.success(), "Windows 缓存键生成失败");
    assert_eq!(
        std::fs::read_to_string(&published)?,
        "key=historia-luau-v1-Windows-X64-luau-digest\n"
    );
    for (tool, lock) in [("unknown", "digest"), ("luau", "")] {
        let output = run(tool, lock, "Linux")?;
        assert_eq!(output.status.code(), Some(1), "{tool} / {lock}");
        assert_eq!(std::fs::read_to_string(&published)?, "", "{tool} / {lock}");
    }
    Ok(())
}
