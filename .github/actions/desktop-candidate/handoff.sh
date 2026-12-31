#!/usr/bin/env bash
# 仅在汇总作业中运行。下载前拒绝缺失的 ID，防止下载步骤退回到所有产物。
set -euo pipefail

case "$1" in
  check|summary) ;;
  *) echo '需要 check 或 summary' >&2; exit 1 ;;
esac

receipts="$(jq -en --argjson jobs "$JOBS_JSON" --arg attempt "$GITHUB_RUN_ATTEMPT" --arg tag "$TAG" '
  def positive: type == "string" and test("^[1-9][0-9]*\\z");
  def digest: type == "string" and test("^[0-9a-f]{64}\\z");
  def valid:
    .attempt == $attempt and (.["artifact-id"] | positive)
    and (.["artifact-digest"] | digest) and (.["manifest-sha256"] | digest);

  if ($attempt | positive) and $jobs.quality.outputs.tag == $tag and ($tag | length > 1)
     and all(($jobs.quality, $jobs.linux, $jobs.windows, $jobs.macos);
             .result == "success" and .outputs.attempt == $attempt)
  then [$jobs.linux.outputs, $jobs.windows.outputs, $jobs.macos.outputs]
  else error("作业未成功或轮次不一致，请重跑全部作业") end
  | if all(.[]; valid) and (map(.["artifact-id"]) | unique | length) == 3
    then . else error("三平台产物 ID 或摘要缺失、无效或重复") end
')"
if [[ "$1" == check ]]; then
  exit 0
fi

# verify-set 已将回读清单与三个原件逐字节复核。按固定目标顺序再核对构建端回执。
record="$(jq -e --argjson receipts "$receipts" '
  def artifact($suffix; $id; $digest):
    {name: ("historia-" + env.GITHUB_RUN_ID + "-" + env.GITHUB_RUN_ATTEMPT + "-" + $suffix),
     id: $id, sha256: $digest};

  if .commit != env.GITHUB_SHA or .tag != env.TAG or (.targets | length) != 3
     or [.targets[].manifest_sha256] != [$receipts[]["manifest-sha256"]]
     or any($receipts[]; .["artifact-id"] == env.DELIVERY_ID)
  then error("汇总清单与构建回执不符") else . end
  | {
      schema: 1, repository: env.GITHUB_REPOSITORY, repository_id: env.GITHUB_REPOSITORY_ID,
      workflow_ref: env.GITHUB_WORKFLOW_REF, workflow_sha: env.GITHUB_WORKFLOW_SHA,
      run_id: env.GITHUB_RUN_ID, run_attempt: env.GITHUB_RUN_ATTEMPT,
      commit, tag, platform_acceptance: "pending",
      delivery: {
        artifact: artifact("delivery"; env.DELIVERY_ID; env.DELIVERY_DIGEST),
        manifest: "delivery.json", manifest_sha256: env.DELIVERY_SHA256
      },
      targets: [.targets | to_entries[] | $receipts[.key] as $r
        | .value + {artifact: artifact(.value.target; $r["artifact-id"]; $r["artifact-digest"])}]
    }
' target/received/delivery.json)"

printf '### 同轮桌面候选待平台验收\n\n~~~json\n%s\n~~~\n' "$record" >> "$GITHUB_STEP_SUMMARY"
