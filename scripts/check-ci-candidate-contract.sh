#!/usr/bin/env bash
# No network or GitHub writes. Detect drift between hooks and release workflow,
# and prove that missing/failed/skipped jobs are rejected before push.
set -euo pipefail
cd "$(dirname "$0")/.."

workflow=.github/workflows/releases.yml
hook=.githooks/pre-push
for required in "'ci/**'" 'source scripts/release-ref.sh' \
  'publish: ${{ steps.branch.outputs.publish }}' \
  "if: needs.preflight.outputs.publish == 'true'" \
  'name: Verify combined Windows and Android release bytes'; do
  grep -Fq -- "$required" "$workflow" || {
    echo "CI candidate contract missing from release workflow: $required" >&2
    exit 1
  }
done
grep -Fq 'scripts/verify-ci-candidate.sh' "$hook" || {
  echo 'Git pre-push does not enforce the GitHub candidate acceptance gate' >&2
  exit 1
}
grep -Fq 'scripts/check-ci-candidate-contract.sh' scripts/verify-local.sh || {
  echo 'Local verification does not exercise the CI gate contract' >&2
  exit 1
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sha=1111111111111111111111111111111111111111
bash -c 'set -euo pipefail; source scripts/release-ref.sh; resolve_release_ref "refs/heads/ci/main/$1" "$1"; [[ "$channel" == nightly && "$branch" == "ci/main/$1" && "$publish" == false ]]' _ "$sha"
bash -c 'set -euo pipefail; source scripts/release-ref.sh; resolve_release_ref "refs/heads/ci/stable/$1" "$1"; [[ "$channel" == stable && "$branch" == "ci/stable/$1" && "$publish" == false ]]' _ "$sha"
bash -c 'set -euo pipefail; source scripts/release-ref.sh; resolve_release_ref refs/heads/main "$1"; [[ "$channel" == nightly && "$branch" == main && "$publish" == true ]]' _ "$sha"
if bash -c 'source scripts/release-ref.sh; resolve_release_ref "refs/heads/ci/main/$1" ffffffffffffffffffffffffffffffffffffffff' _ "$sha" >/dev/null 2>&1; then
  echo 'CI ref router accepted a mismatched candidate SHA' >&2; exit 1
fi
branch=ci/main/$sha
jq -n --arg sha "$sha" --arg branch "$branch" '{
  workflow_runs: [{
    id: 987, run_number: 1, name: "Iris Live Nightly and Stable",
    event: "push", head_branch: $branch, head_sha: $sha,
    status: "completed", conclusion: "success"
  }]
}' > "$work/runs.json"
jq -n '{
  jobs: ((
    ["preflight", "windows", "android"] |
    map({name: ., status: "completed", conclusion: "success"})
  ) + [{
    name: "publish", status: "completed", conclusion: "success",
    steps: [
      {name: "Verify combined Windows and Android release bytes", conclusion: "success"},
      {name: "Publish only the validated channel and branch head", conclusion: "skipped"}
    ]
  }])
}' > "$work/jobs.json"
bash scripts/check-ci-evidence.sh "$branch" "$sha" 987 "$work/runs.json" "$work/jobs.json" >/dev/null

if bash scripts/check-ci-evidence.sh "$branch" 2222222222222222222222222222222222222222 \
  987 "$work/runs.json" "$work/jobs.json" >/dev/null 2>&1; then
  echo 'Candidate verification accepted another source SHA' >&2; exit 1
fi
jq '(.jobs[] | select(.name == "windows") | .conclusion) = "failure"' \
  "$work/jobs.json" > "$work/failed.json"
if bash scripts/check-ci-evidence.sh "$branch" "$sha" 987 \
  "$work/runs.json" "$work/failed.json" >/dev/null 2>&1; then
  echo 'Candidate verification accepted a failed Windows job' >&2; exit 1
fi
jq '(.jobs[] | select(.name == "publish") | .steps[0].conclusion) = "skipped"' \
  "$work/jobs.json" > "$work/skipped.json"
if bash scripts/check-ci-evidence.sh "$branch" "$sha" 987 \
  "$work/runs.json" "$work/skipped.json" >/dev/null 2>&1; then
  echo 'Candidate verification accepted skipped combined release validation' >&2; exit 1
fi
jq '(.jobs[] | select(.name == "publish") | .steps[1].conclusion) = "success"' \
  "$work/jobs.json" > "$work/published.json"
if bash scripts/check-ci-evidence.sh "$branch" "$sha" 987 \
  "$work/runs.json" "$work/published.json" >/dev/null 2>&1; then
  echo 'Candidate verification accepted a validation branch that published' >&2; exit 1
fi
echo 'CI candidate contract: all platform jobs and publish barrier are fail-closed'
