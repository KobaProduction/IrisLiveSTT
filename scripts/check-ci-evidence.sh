#!/usr/bin/env bash
# Pure, offline verifier for the exact cross-platform CI candidate result.
# Input JSON is obtained from the GitHub Actions API by verify-ci-candidate.sh.
set -euo pipefail

branch=${1:?expected validation branch}
sha=${2:?expected full commit SHA}
run_id=${3:?expected workflow run ID}
runs=${4:?workflow-runs JSON file}
jobs=${5:?workflow-jobs JSON file}

[[ "$branch" =~ ^ci/(main|stable)/[a-f0-9]{40}$ ]]
[[ "$sha" =~ ^[a-f0-9]{40}$ ]]
[[ "$branch" == */"$sha" ]]
[[ "$run_id" =~ ^[1-9][0-9]*$ ]]

jq -e --arg branch "$branch" --arg sha "$sha" --argjson id "$run_id" '
  any(.workflow_runs[];
    .id == $id
    and .name == "Iris Live Nightly and Stable"
    and .event == "push"
    and .head_branch == $branch
    and .head_sha == $sha
    and .status == "completed"
    and .conclusion == "success")
' "$runs" >/dev/null || {
  echo "CI candidate run is missing, incomplete, failed or belongs to another SHA." >&2
  exit 1
}

jq -e '
  ([.jobs[] | select(
    .name == "preflight" or .name == "windows"
    or .name == "android" or .name == "publish"
  )] | length) == 4
  and all(.jobs[] | select(
    .name == "preflight" or .name == "windows"
    or .name == "android" or .name == "publish"
  ); .status == "completed" and .conclusion == "success")
  and any(.jobs[] | select(.name == "publish") | .steps[]?;
    .name == "Verify combined Windows and Android release bytes"
    and .conclusion == "success")
  and any(.jobs[] | select(.name == "publish") | .steps[]?;
    .name == "Publish only the validated channel and branch head"
    and .conclusion == "skipped")
' "$jobs" >/dev/null || {
  echo "CI candidate did not pass all platform/manifest jobs without publishing." >&2
  exit 1
}

echo "Verified full Windows + Android + combined release-candidate CI for $sha"
