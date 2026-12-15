#!/usr/bin/env bash
# Complete source-only local gate: Rust + host-side Android logic.
# No Android SDK, GitHub token, network request, tag, or signing key required.
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/verify-rust.sh
bash scripts/check-hook-stages.sh
bash scripts/check-model-pin-contract.sh
bash scripts/check-release-contract.sh
bash scripts/check-release-git-identity.sh
bash scripts/check-release-workflows.sh
bash scripts/check-ci-candidate-contract.sh
bash scripts/check-nightly-assets.sh
bash scripts/check-product-identity.sh
bash scripts/check-windows-installer-parity.sh
bash scripts/check-tray-startup-contract.sh
scripts/check-language-policy.sh
scripts/check-dictation-draft.sh
scripts/check-incremental-dictation.sh
scripts/check-live-timing.sh
scripts/check-live-queue.sh
scripts/check-update-rules.sh
scripts/check-layout.sh
scripts/check-voice-panel-ui.sh
scripts/check-voice-pause.sh
scripts/check-audio-sharing.sh
scripts/check-ime-focus.sh
scripts/check-main-ui.sh
scripts/check-screen-awake.sh

bash scripts/check-rust-android-variant.sh
