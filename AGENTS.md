# Iris Live — mandatory project map

The product is **Iris Live**, published by **Koba Production**.
The GitHub repository is `KobaProduction/IrisLiveSTT`.
The release history and compatibility bridge were reset by operator decision.
Only fresh Stable/Nightly installations are supported. Android signing remains
the configured original release certificate, without any Preview updater path.

## Mandatory engineering authority

**Clean Architecture / DDD is required for every new or migrated component.**
Read this map and `README.md` first; before editing architecture read
[`docs/architecture.md`](docs/architecture.md) and
[`docs/RUST_MIGRATION.md`](docs/RUST_MIGRATION.md).
Use the shared project-neutral [Software Engineering and Clean Architecture / DDD](https://github.com/ArthurKoba/ai-agent-workflow/tree/main/skills/software-engineering)
reference. The universal reference is methodology; this repository owns the
actual Rust boundaries, Android interfaces, versioning and quality thresholds.

The dependency direction is **domain ← application ← infrastructure / presentation
← platform**. No OS, JNI, networking, graphics or filesystem inside domain.
Domain types and application ports must use explicit Rust types and
well-defined ownership. No one-off frameworks/patterns without an invariant
or an owner.

## Owner documents and paths

- Architecture/layers and module ownership: [`docs/architecture.md`](docs/architecture.md).
- Rust migration boundaries and known Android constraints: [`docs/RUST_MIGRATION.md`](docs/RUST_MIGRATION.md).
- Release channels, immutable stable tags, Android signing and update manifest:
  [`docs/releases.md`](docs/releases.md).
- Windows Setup/Uninstall parity with Blazer and native-acceptance differences:
  [`docs/windows-installer-parity.md`](docs/windows-installer-parity.md).
- Lint, complexity and local validation commands: [`docs/development.md`](docs/development.md).
- Shared UI visual system, Windows caption, compact layout and OSD:
  [`docs/interface.md`](docs/interface.md).
- Native Linux developer GUI, deterministic audio injection and screenshot
  evidence: [`docs/linux-development.md`](docs/linux-development.md).
- IME/capture and Editor focus correctness: [`docs/VOICE_INPUT.md`](docs/VOICE_INPUT.md).
- Android Gradle/JNI and model provisioning: `app/`, `third_party/tinyasr/`.
- Rust domain and quality gate: `rust/src/domain/`, `rust/tools/quality/`.

Do **not** copy Blazer's VPN domain or its privileged Android VPN contracts.
Use Blazer's layered architecture, egui patterns and verified release identity;
Android `InputMethodService`, `InputConnection` and `AudioRecord` stay thin OS
adapters. Changes to desktop/Android must each be tested on their platform.

## Implementation language

New Iris Live core, use cases, quality tools, release tools and test harnesses
are written in **Rust**, with thin Java/JNI for required Android OS APIs and
Bash for orchestration. Do **not** add Python implementation, generators or
release-quality scripts. Historical pre-migration Python tools under `docs/`
remain unchanged until a separately validated Rust replacement exists.

## Quality policy — blocking

- Rust Clippy: `-D warnings -W clippy::pedantic -W clippy::nursery`,
  `clippy::cognitive_complexity` **deny**, threshold **20** (Iris Live
  adaptation aligned with V1 AST score; V1 does not set a Clippy threshold).
  No blanket allows.
- Structural AST gate derived solely from Briareus V1: production
  branch/nesting score ≤20, body ≤80 lines, nesting ≤4, arguments ≤7;
  tests score ≤35, body ≤160 lines, nesting ≤5, arguments ≤7.
  This is *not* Clippy's cognitive metric; both gates must pass.
- Before commit, run fast first-party Rustfmt, strict Clippy and AST/architecture
  lint plus staged Bash syntax checks. Before push, run the full Rust/JNI/Android
  host-test and release-contract suite; native Windows and Android candidates
  must also pass the existing SHA-bound CI gate before main/stable publication.
  Android UI/engine tests are separate from physical-device acceptance.
- No baseline exception list or weakened rules to make gates pass. Reduce
  complexity by extracting meaningful units with one owner each.

## Current delivery policy — operator decision, 2026-12-11

Develop directly on `main`. Promote a chosen tested commit to `stable`.
Before either release branch is pushed, the exact commit must pass the shared
Windows/Android candidate pipeline on the immutable `ci/main/<SHA>` or
`ci/stable/<SHA>` validation ref. The pre-push hook checks GitHub's successful
results for that SHA. These are testing refs, not feature branches; they never
publish releases. No approvals or release publication switches are needed.

Canonical Rust Cargo baseline is `0.1.0`: the first release build after
introducing the baseline is `0.1.1`, then `0.1.2`, `0.1.3`, etc. The
third component is the first-parent Git commit count since the baseline,
starting at 1. Every release has exactly THREE dot-separated numbers.

- Pushing to `main` builds and publishes the latest rolling Nightly under
  GitHub release/tag `nightly`. That release has exactly four current assets:
  Windows x64 Setup, two signed Android APKs and `release-manifest.json`.
  Older Nightly assets and staging files are deleted after promotion.
  No previous Nightly packages should be retained in GitHub Releases.
- Pushing a selected commit to `stable` builds both platforms and publishes
  one permanent Stable release/tag `vX.Y.N`; each Stable has its own binary
  downloads and never gets replaced.
- Release `0.1.N` always uses `sequence=N` and `revision=N` for Nightly
  (Stable has revision 0 internally). Android signed `versionCode` is
  `2*N` for Nightly, `2*N+1` for Stable; these counts were deliberately
  reset for fresh installs. Stable and Nightly Android app IDs are separate.
- Remove old Preview and old test release tags. Do not retain or restore
  legacy update bridges. Reinstallation is expected; no prior app version
  migration or downgrade exceptions are supported.
- Preserve the original configured signing certificate
  `ANDROID_RELEASE_SIGNING_BUNDLE`; do not generate or replace its key,
  certificate, or internal alias. The original signer fingerprint is pinned.
- The release workflow compiles and publishes after successful push without
  manual flags. The default local test workflow never publishes.

GitHub Actions build archives are transient and deleted after successful
publication; the intended durable downloads are Stable releases and the
single most recent Nightly release.

Windows GUI is a non-console subsystem app. Its user-session tray owns the
background lifetime: closing the window hides it, tray Exit terminates it,
and Ctrl+Alt+Space remains active while hidden. The NSIS wizard offers
autostart through the channel-specific HKLM Run value and optional first launch
delegated through Explorer. The installer executes **no PowerShell scripts**.
Before upgrades/removal, the existing Rust maintenance helper verifies the
exact installed process (including hidden tray mode) and session, sends a
shutdown marker and waits without killing. See
[`docs/windows-installer-parity.md`](docs/windows-installer-parity.md).
