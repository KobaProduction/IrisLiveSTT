# Iris Live STT — mandatory project map

The product is **Iris Live STT**, published by **Koba Production**.
The GitHub organization remains `KobaProduction`, and the repository rename
to `KobaProduction/IrisLiveSTT` has been verified through GitHub.
Android Preview 9 still enforces the historical `KobaProduction/tinyasr`
release URL, tag pattern and APK filenames. The rename has already happened,
so its old in-app updater may no longer locate valid packages. Manual
installation of a signed APK with the original package ID is the fallback
until the device migration path is accepted.
The current Android app is a working Java/JNI integration; the Rust migration
must retain existing features and signing identity until device acceptance.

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
- Lint, complexity and local validation commands: [`docs/development.md`](docs/development.md).
- IME/capture and Editor focus correctness: [`docs/VOICE_INPUT.md`](docs/VOICE_INPUT.md).
- Android Gradle/JNI and model provisioning: `app/`, `third_party/tinyasr/`.
- Rust domain and quality gate: `rust/src/domain/`, `rust/tools/quality/`.

Do **not** copy Blazer's VPN domain or its privileged Android VPN contracts.
Use Blazer's layered architecture, egui patterns and verified release identity;
Android `InputMethodService`, `InputConnection` and `AudioRecord` stay thin OS
adapters. Changes to desktop/Android must each be tested on their platform.

## Implementation language

New Iris Live STT core, use cases, quality tools, release tools and test harnesses
are written in **Rust**, with thin Java/JNI for required Android OS APIs and
Bash for orchestration. Do **not** add Python implementation, generators or
release-quality scripts. Historical pre-migration Python tools under `docs/`
remain unchanged until a separately validated Rust replacement exists.

## Quality policy — blocking

- Rust Clippy: `-D warnings -W clippy::pedantic -W clippy::nursery`,
  `clippy::cognitive_complexity` **deny**, threshold **20** (Iris Live STT
  adaptation aligned with V1 AST score; V1 does not set a Clippy threshold).
  No blanket allows.
- Structural AST gate derived solely from Briareus V1: production
  branch/nesting score ≤20, body ≤80 lines, nesting ≤4, arguments ≤7;
  tests score ≤35, body ≤160 lines, nesting ≤5, arguments ≤7.
  This is *not* Clippy's cognitive metric; both gates must pass.
- Rustfmt, Clippy, AST structure, architecture dependency checks and Rust unit
  tests are mandatory before any committed migration step. Android UI/engine
  tests are separate from physical-device acceptance.
- No baseline exception list or weakened rules to make gates pass. Reduce
  complexity by extracting meaningful units with one owner each.

## Current delivery policy

**Branch policy (operator decision 2026-12-11):** develop directly on `main`
and maintain a separate `stable` promotion branch. A validated push to
`main` is intended to publish one rolling Nightly; promotion of an accepted
new `X.Y` on `stable` publishes immutable Stable `vX.Y`. Do not create
short-lived feature branches for ordinary solo development. An existing
`fix/offline-voice-input` branch remains a recovery pointer until its
unpublished work is safely incorporated.
**Updated operator authorization (2026-12-11): publish now.** Push on
`main` directly builds and publishes the rolling Nightly; promotion on
`stable` builds and publishes immutable Stable releases. No separate
`IRIS_RELEASES_ENABLED`, `publish`, or manual approval flag is needed.
Correct concrete build and packaging failures from GitHub Actions. Keep
original signing identities and ensure new Stable versions are not overwritten. Preserve the original Android
signing certificate (the active release secret is
`ANDROID_RELEASE_SIGNING_BUNDLE`, reported configured by the operator).
Do not regenerate the keystore, rename its internal `tinyasr` alias or
change the installed Android application IDs. The historical
`KOBA_SPEECH_ANDROID_SIGNING_KEY` must not be required by new releases.

Adopt Blazer-style `Nightly X.Y.N` on a single rolling `nightly` release
and immutable Stable `vX.Y` from `stable`. Every cross-platform release
must contain verified Windows x64 Setup, two originally signed Android APKs
and a common `release-manifest.json`. `build.yml` is manual debug-only.
The historic `koba-v*` releases remain migration dependencies and must not
be removed until compatibility and data preservation are accepted. Public
Nightly assets necessarily appear as a GitHub Release; GitHub does not offer
a hidden, publicly downloadable release channel.
