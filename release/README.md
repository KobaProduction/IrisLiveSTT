# Iris Live STT release pipeline

The clean release baseline is **`0.1`**, with automatic third build number
from first-parent Git history. First source commit publishes `0.1.1`; every
subsequent `main` commit publishes `0.1.2`, `0.1.3`, etc.

- `main`: one rolling public Nightly release under tag `nightly`; the four
  files are Windows x64 Setup, Android Full APK, Android Core APK and the
  checked `release-manifest.json`. All older Nightly assets are removed.
- `stable`: each promoted source commit gets permanent `v0.1.N`, with the
  same four validated binary assets. Published Stable tags are immutable.

Both branches build Windows and sign Android using the configured original
`ANDROID_RELEASE_SIGNING_BUNDLE` secret and its pinned certificate fingerprint.
No additional publishing switch is required. There is no old-Preview
migration mode; install the new packages cleanly.

## Implementations

```
release/sign-android-apks.sh   # sign and verify release APKs
release/prepare-candidate.sh  # combined signed APK / Windows manifest
release/publish-github.sh     # Nightly rolling publication
release/nightly-assets.sh     # remove every superseded Nightly asset
release/publish-stable.sh     # immutable draft-to-published Stable releases
scripts/release-identity.sh   # Git-derived X.Y.N and Android versionCode
```

The published APKs and Windows installer are bound to the exact source SHA,
channel, three-component version, bytes and SHA-256. Temporary GitHub Actions
archives are deleted after successful publication. An installer's model
inventory comes from `scripts/pinned-models.json` and user data is not part
of the installer-owned file set.

See [the binding release contract](../docs/releases.md).
