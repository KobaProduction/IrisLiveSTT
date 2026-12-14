#!/usr/bin/env bash
# Pre-push guard: require GitHub's exact Windows + Android candidate run before
# the *same* commit may enter main/stable. This never triggers or publishes CI.
set -euo pipefail
cd "$(dirname "$0")/.."

target=${1:?main or stable}
case "$target" in main|stable);; *) echo 'Only main/stable can be promoted' >&2; exit 2;; esac
sha=$(git rev-parse --verify HEAD)
[[ "$sha" =~ ^[a-f0-9]{40}$ ]]
branch="ci/$target/$sha"
remote=$(git ls-remote --exit-code origin "refs/heads/$branch" | awk 'NR == 1 {print $1}') || {
  echo "Missing CI candidate ref: $branch" >&2
  echo "Push HEAD to refs/heads/$branch and validate the full GitHub Actions run first." >&2
  exit 1
}
if [[ "$remote" != "$sha" ]]; then
  echo "CI candidate ref does not match local HEAD: $branch" >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
base='https://api.github.com/repos/KobaProduction/IrisLiveSTT'
curl_args=(--fail --silent --show-error --location --retry 2
  --connect-timeout 10 --max-time 40
  --header 'Accept: application/vnd.github+json'
  --header 'X-GitHub-Api-Version: 2022-11-28')
# A public repository needs no token. Private mirrors may supply GH_TOKEN,
# but never put credentials in the repository or hook output.
if [[ -n ${GH_TOKEN:-} ]]; then
  curl_args+=(--header "Authorization: Bearer $GH_TOKEN")
fi
curl "${curl_args[@]}" --get \
  --data-urlencode "branch=$branch" \
  --data-urlencode "head_sha=$sha" \
  --data-urlencode 'per_page=30' \
  "$base/actions/runs" -o "$work/runs.json" || {
    echo 'Cannot verify candidate CI through GitHub. Refusing unverified push.' >&2
    exit 1
  }
run_id=$(jq -er --arg branch "$branch" --arg sha "$sha" '
  [.workflow_runs[] | select(
    .name == "Iris Live Nightly and Stable"
    and .event == "push"
    and .head_branch == $branch
    and .head_sha == $sha
  )] | sort_by(.run_number) | last | .id
' "$work/runs.json") || {
  echo "No GitHub Actions run for candidate $branch" >&2
  exit 1
}
curl "${curl_args[@]}" "$base/actions/runs/$run_id/jobs?per_page=100" \
  -o "$work/jobs.json" || {
    echo "Cannot verify candidate CI jobs for run $run_id" >&2
    exit 1
  }
bash scripts/check-ci-evidence.sh "$branch" "$sha" "$run_id" \
  "$work/runs.json" "$work/jobs.json"
