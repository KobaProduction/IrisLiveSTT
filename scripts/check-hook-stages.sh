#!/usr/bin/env bash
# Regression contract for the user-selected fast commit / strict push split.
# Kept in the full source gate, without making pre-commit run tests.
set -euo pipefail
cd "$(dirname "$0")/.."

commit=.githooks/pre-commit
push=.githooks/pre-push
lint=scripts/verify-lint.sh
rust=scripts/verify-rust.sh
full=scripts/verify-local.sh
workflow=.github/workflows/releases.yml

for file in "$commit" "$push" "$lint" "$rust" "$full"; do
  test -s "$file" || { echo "Missing required verification script: $file" >&2; exit 1; }
  bash -n "$file"
done
test -x "$commit" && test -x "$push" || {
  echo 'Git hooks must be executable in a fresh checkout' >&2
  exit 1
}

grep -Fq 'bash scripts/verify-lint.sh' "$commit"
grep -Fq 'git diff --cached --check' "$commit"
grep -Fq 'git show ":$path" | bash -n' "$commit"
if grep -Eq 'verify-rust\.sh|verify-local\.sh|cargo test|check-rust-jni-abi\.sh' "$commit"; then
  echo 'Pre-commit must remain lint/syntax-only, without unit/integration tests' >&2
  exit 1
fi

grep -Fq 'bash scripts/verify-local.sh' "$push"
grep -Fq 'bash scripts/verify-lint.sh' "$rust"
grep -Fq 'cargo test --manifest-path' "$rust"
grep -Fq 'bash scripts/check-rust-jni-abi.sh' "$rust"
grep -Fq 'bash scripts/verify-rust.sh' "$full"
grep -Fq 'bash scripts/verify-local.sh' "$workflow"

echo 'Git hook stages: fast lint on commit, shared strict host/release gate on push'
