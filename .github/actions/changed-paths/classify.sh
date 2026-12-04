#!/usr/bin/env bash
set -euo pipefail

run_quality=true
run_audit=true

classify_changes() {
  # 只有取得非空且可信的路径差异后才允许跳过检查。
  if [[ ! "${PR_BASE_SHA:-}" =~ ^[0-9a-f]{40}$ || ! "${MERGE_SHA:-}" =~ ^[0-9a-f]{40}$ ]]; then
    return 0
  fi

  local merge_parent
  if ! merge_parent="$(git rev-parse --verify "${MERGE_SHA}^1" 2>/dev/null)" ||
    [[ "$merge_parent" != "$PR_BASE_SHA" ]]; then
    return 0
  fi

  if git diff --quiet --no-ext-diff --no-renames "$PR_BASE_SHA" "$MERGE_SHA" --; then
    return 0
  elif [[ $? -ne 1 ]]; then
    return 0
  fi

  if git diff --quiet --no-ext-diff --no-renames "$PR_BASE_SHA" "$MERGE_SHA" -- . ':(top,exclude,glob)ai-docs/**/*.md'; then
    run_quality=false
  fi

  if git diff --quiet --no-ext-diff --no-renames "$PR_BASE_SHA" "$MERGE_SHA" -- \
    ':(top,glob)**/Cargo.toml' Cargo.lock deny.toml rust-toolchain.toml .cargo/config.toml \
    .github/workflows/ci.yml .github/workflows/dependency-audit.yml \
    ':(top,glob).github/actions/changed-paths/**' \
    ':(top,glob).github/actions/project-toolchain/**' \
    ':(top,glob)crates/xtask/src/**'; then
    run_audit=false
  fi
}

classify_changes
printf 'run_quality=%s\nrun_audit=%s\n' "$run_quality" "$run_audit" >> "$GITHUB_OUTPUT"
