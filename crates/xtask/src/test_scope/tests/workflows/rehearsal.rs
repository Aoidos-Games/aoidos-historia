//! 手动演练只回读同轮产物。静态检查串联各入口，Unix 直接执行来源和轮次检查。

use super::{CANDIDATE, CI, REHEARSAL, job_bodies};

#[test]
fn rehearsal_is_manual_and_read_only() {
    let policy = REHEARSAL
        .lines()
        .skip_while(|line| *line != "on:")
        .take_while(|line| *line != "env:")
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    assert_eq!(
        policy,
        [
            "on:",
            "  workflow_dispatch:",
            "permissions:",
            "  contents: read"
        ],
        "手动演练不接受外部输入，限定只读仓库权限"
    );
    assert_eq!(REHEARSAL.matches("permissions:").count(), 1);
    assert!(!CI.contains("desktop-rehearsal"), "普通 CI 不触发演练");
    assert!(!CI.contains("macos-"), "普通 CI 只用 Ubuntu");
    for source in [REHEARSAL, CANDIDATE] {
        for forbidden in [
            "secrets.",
            "contents: write",
            "gh release",
            "cargo performance",
            "--ignored",
            "--smoke",
            "restore-downloads: \"true\"",
        ] {
            assert!(!source.contains(forbidden), "演练中发现 {forbidden}");
        }
        for action in source
            .lines()
            .filter_map(|line| line.split_once("uses: actions/"))
        {
            let pin = action
                .1
                .split_once('@')
                .and_then(|(_, value)| value.split_whitespace().next());
            assert!(
                pin.is_some_and(|rev| rev.len() == 40 && rev.bytes().all(|b| b.is_ascii_hexdigit())),
                "外部 Action 未固定到提交，{}", action.1
            );
        }
    }
    let sections = job_bodies(REHEARSAL);
    for name in ["quality", "linux", "windows", "macos", "collect"] {
        let job = &sections[name];
        for check in [
            "actions/checkout@",
            "ref: ${{ github.sha }}",
            "persist-credentials: false",
        ] {
            assert!(job.contains(check), "{name} 检出缺少 {check}");
        }
    }
    assert!(
        sections["quality"].contains("cargo quality"),
        "先运行全仓检查"
    );
}

#[test]
fn collection_uses_one_receipt_per_native_job() {
    let sections = job_bodies(REHEARSAL);
    let mut steps = sections["collect"].split("\n      - ");
    let mut require = |expected: &[&str]| {
        assert!(
            steps.any(|step| expected.iter().all(|item| step.contains(item))),
            "汇总步骤缺失或顺序不符 {expected:?}"
        );
    };
    require(&["handoff.sh check"]);
    for (name, runner, target) in [
        ("linux", "ubuntu-24.04", "x86_64-unknown-linux-gnu"),
        ("windows", "windows-2025", "x86_64-pc-windows-msvc"),
        ("macos", "macos-26", "aarch64-apple-darwin"),
    ] {
        let job = &sections[name];
        for line in [
            "needs: quality",
            &format!("runs-on: {runner}"),
            "fetch-depth: 0",
            "uses: ./.github/actions/desktop-candidate",
            &format!("target: {target}"),
            "quality-attempt: ${{ needs.quality.outputs.attempt }}",
        ] {
            assert!(job.lines().any(|s| s.trim() == line), "{name} 缺少 {line}");
        }
        require(&[
            "actions/download-artifact@",
            "digest-mismatch: error",
            &"artifact-ids: ${{ needs.JOB.outputs.artifact-id }}".replace("JOB", name),
            &format!("path: target/incoming/{target}"),
        ]);
    }
    require(&["cargo historia-package collect"]);
    require(&["actions/upload-artifact@", "path: target/delivery.json"]);
    require(&[
        "artifact-ids: ${{ steps.delivery.outputs.artifact-id }}",
        "path: target/received",
        "digest-mismatch: error",
    ]);
    require(&["cargo historia-package verify-set", "handoff.sh summary"]);
}

#[cfg(all(unix, not(miri)))]
#[test]
fn dispatch_requires_a_matching_main_workflow_and_attempt() -> crate::Result {
    let block = |source: &str, indent: &str| -> crate::Result<String> {
        Ok(source
            .split_once("run: |")
            .ok_or("缺少前置检查")?
            .1
            .lines()
            .skip(1)
            .map_while(|line| line.strip_prefix(indent))
            .collect::<Vec<_>>()
            .join("\n"))
    };
    let gate = block(&job_bodies(REHEARSAL)["quality"], "          ")?;
    let native = block(CANDIDATE, "        ")?;
    let sha = "a".repeat(64);
    let run = |script: &str, change: (&str, &str)| {
        std::process::Command::new("/bin/bash")
            .args(["-c", script])
            .env_clear()
            .env("GITHUB_REPOSITORY", "Aoidos-Games/aoidos-historia")
            .env("GITHUB_REPOSITORY_ID", "1481956881")
            .env("GITHUB_EVENT_NAME", "workflow_dispatch")
            .env("GITHUB_REF", "refs/heads/main")
            .env("GITHUB_WORKFLOW_REF", "Aoidos-Games/aoidos-historia/.github/workflows/desktop-rehearsal.yml@refs/heads/main")
            .env("GITHUB_SHA", &sha)
            .env("GITHUB_WORKFLOW_SHA", &sha)
            .env("GITHUB_RUN_ID", "17")
            .env("GITHUB_RUN_ATTEMPT", "2")
            .env("QUALITY_ATTEMPT", "2")
            .env("TARGET", "x86_64-unknown-linux-gnu")
            .env("RUNNER_OS", "Linux")
            .env(change.0, change.1)
            .output()
    };
    let same = ("GITHUB_RUN_ATTEMPT", "2");
    let passed = run(&gate, same)?;
    assert!(passed.status.success(), "主分支检查失败，{passed:?}");
    for change in [
        ("GITHUB_EVENT_NAME", "pull_request"),
        ("GITHUB_REF", "refs/heads/topic"),
        ("GITHUB_WORKFLOW_REF", "another"),
        ("GITHUB_WORKFLOW_SHA", &"b".repeat(64)),
        ("GITHUB_REPOSITORY_ID", "12"),
        ("GITHUB_RUN_ATTEMPT", "0"),
    ] {
        assert_eq!(run(&gate, change)?.status.code(), Some(1), "{change:?}");
    }
    // 隔离仓库状态，原生作业的 HEAD 由当前样本提供。
    let script = format!("git() {{ echo {sha}; }}\n{native}");
    let passed = run(&script, same)?;
    assert!(passed.status.success(), "原生构建检查失败，{passed:?}");
    for change in [
        ("QUALITY_ATTEMPT", "1"),
        ("QUALITY_ATTEMPT", ""),
        ("GITHUB_SHA", &"b".repeat(64)),
        ("RUNNER_OS", "Windows"),
    ] {
        assert_eq!(run(&script, change)?.status.code(), Some(1), "{change:?}");
    }
    Ok(())
}

/// GitHub 汇总作业提供 jq。本地显式运行，避免给开发者的普通 Cargo 测试增加宿主要求。
#[cfg(all(target_os = "linux", not(miri)))]
#[test]
#[ignore = "本地复核演练产物回执，需要 Bash 和 jq"]
fn rehearsal_receipts_reject_mixed_attempts_and_empty_artifact_ids() -> crate::Result {
    use serde_json::json;
    let script = include_str!("../../../../../../.github/actions/desktop-candidate/handoff.sh");
    let job = |id: &str| {
        json!({
            "result": "success",
            "outputs": {
                "attempt": "2", "artifact-id": id,
                "artifact-digest": "a".repeat(64), "manifest-sha256": "b".repeat(64)
            }
        })
    };
    let jobs = json!({
        "quality": {"result": "success", "outputs": {"attempt": "2", "tag": "v1.0.0"}},
        "linux": job("11"), "windows": job("12"), "macos": job("13")
    });
    let run = |input: &serde_json::Value| {
        std::process::Command::new("/bin/bash")
            .args(["-c", script, "handoff.sh", "check"])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("JOBS_JSON", input.to_string())
            .env("GITHUB_RUN_ATTEMPT", "2")
            .env("TAG", "v1.0.0")
            .output()
    };
    let ok = run(&jobs)?;
    assert!(ok.status.success(), "有效回执应允许下载，{ok:?}");
    for (key, bad_value) in [
        ("attempt", "1"),
        ("artifact-id", ""),
        ("artifact-id", "11"),
        ("artifact-id", "13\n"),
        ("artifact-digest", "invalid"),
        ("manifest-sha256", ""),
    ] {
        let mut bad = jobs.clone();
        bad["macos"]["outputs"][key] = json!(bad_value);
        let output = run(&bad)?;
        assert!(!output.status.success(), "意外接受 {key}={bad_value:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(if key == "attempt" {
                "轮次"
            } else {
                "产物 ID"
            }),
            "未报告回执错误，{output:?}"
        );
    }
    Ok(())
}
