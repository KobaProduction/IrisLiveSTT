# Windows installer: Blazer reference and Iris Live parity

Reference checked on 2026-12-11: `blazer/scripts/installer/blazer.nsi`,
`service.ps1`, `paths.ps1`, `provider.ps1`, `transaction.ps1`,
`maintenance.ps1`, `security.nsh`, `uninstaller-branding.nsh`,
`uninstall-user-data.ps1`, `test-installer.ps1`.
Iris owns `installer/windows/iris-live-stt.nsi` and the native Rust
`IrisMaintenance.exe` transaction and shutdown helper in
`rust/tools/windows-installer`. The shipped setup/uninstaller run
**no PowerShell scripts**. Both the main app and `IrisMaintenance.exe` use the
Windows GUI subsystem, so normal maintenance does not open a console window.

| Behavior | Blazer reference | Iris decision / implementation |
| --- | --- | --- |
| Setup pages | Welcome, license, progress, finish | Same pages **plus explicit directory selection** before file copy. |
| Default path | Fixed `Program Files\Blazer` | Channel-specific `Program Files\Koba Production\Iris Live` or `Iris Live Nightly`; operator may select a different folder. |
| Remember installation directory | Fixed product path and protected registration | The actually selected `InstallLocation` is stored in HKLM and reused on upgrades. The directory cannot be silently changed during an upgrade. |
| Uninstaller target | Product-owned fixed path | NSIS `$INSTDIR` from the installed uninstaller, compared with registered `InstallLocation`. No forced default path in `un.onInit`. |
| Running application | Filter by full path, session, and creation time; send `CloseMainWindow` | Native Rust helper enumerates Windows processes, verifies canonical full path and Windows session, writes short-lived owner-specific close marker, waits without killing. |
| Concurrent operations | One globally named maintenance mutex | Named per-channel NSIS mutex held by setup/uninstall for its lifetime. |
| Platform checks | x64 Windows 10+ | x64 Windows 10+. |
| Start Menu | Common Start Menu | Common Start Menu for both channels, distinct shortcuts. |
| Installed file ownership | Product inventory, checked file hashes, no symlink traversal | Rust product-owned manifest, SHA-256, path checks; untracked files cannot be overwritten. |
| Interrupted operation | Protected journal with rollback / recovery | Rust transaction stages, backs up and restores managed product files. NSIS registers after file stage, then commits. |
| Windows registration | HKLM uninstall key, display, version, path, icon and silent uninstaller | HKLM uninstall key with chosen path, display version/icon, normal and silent uninstall commands. |
| Source/certificate identity | Verified release metadata and pinned toolchain | Exact commit, three-component version, SHA-256, pinned installer toolchain/model bytes. |
| Native CI | Blazer has an isolated installer fixture | Iris checks GUI subsystem, native shutdown helper, HKLM Run autostart, silent setup/uninstall and removal of the registry value in a custom nested folder on a disposable Windows runner. |

## Intentional product differences

- Blazer manages a VPN tunnel service and Wintun; Iris has no VPN service.
- Blazer's installer never asks for a destination because its privileged
  tunnel service assumes the fixed directory. Iris is a standalone speech
  client and explicitly allows the user to select a directory.
- Blazer has a consent-based optional removal of its local VPN data. Iris
  currently **preserves** user models, recordings and settings on uninstall,
  because data deletion was not requested. No implicit profile deletion.
- Iris offers separate **Start with Windows** and **Launch after installation**
  options. NSIS itself manages a channel-specific HKLM Run value for
  `IrisLive.exe --background`, running on normal user sign-in. An optional
  initial run invokes Explorer's unelevated ShellDispatch COM via a native
  LGPL-2.1 StdUtils NSIS plug-in (source, license and SHA-256 pinned during
  packaging). The NSIS UTF-8 `-PPO` localization check excludes only the
  plug-in call because the preprocessor cannot resolve external plug-ins;
  the real compiler invocation embeds it and verifies its presence.
  The installer accepts **only** the `ok` result, and the native
  Rust helper confirms the exact Iris process appears in the same Windows
  session. The installer warns if either step fails. Regardless of the
  plug-in's own fallback, the Iris GUI itself refuses to initialize with
  an administrator token. The helper also requires the process to survive
  for at least 500 ms, rejecting a transient failed launch. This user-token/tray behavior still requires
  acceptance in a real interactive Windows session, not a headless CI runner.
  Users can uncheck either option. An in-app upgrade passes `/S /UPDATE /RESTART`:
  the installer reuses the saved path, and after commit requests a new user
  tray instance. Ordinary unattended `/S` installs never start the GUI.
  No PowerShell process is launched by setup.

## Remaining architecture/security differences

These are not claimed as equivalent to Blazer:

- Blazer has a dual-process original-user / elevated-child bootstrap, with
  operator SID validation. Iris still runs the NSIS wizard with
  `RequestExecutionLevel admin`. Do not auto-launch the GUI using that token.
- Blazer has a specially ACL-protected ProgramData staging directory,
  registry ACL validation and comprehensive journal recovery for registry,
  service state, shortcuts and executable files. Iris has strong owned-file
  verification and a Rust journal **for managed files**, but still stages its
  elevated maintenance executable in the NSIS plugin temporary directory.
  Iris's NSIS registry/shortcut rollback is narrower than Blazer's.
- Blazer supports local data removal with explicit user consent; Iris does not.

## Validation scope

- Source audit checks the selected destination, registry, undo policy,
  directory page, graceful close and OS/session/identity matching.
- Offline NSIS 3.08 mock-payload compilation checks both Stable and Nightly.
  This is **syntax/packaging verification**, not user-visible runtime behavior.
- The release workflow's Windows 2025 runner checks compiled NSIS 3.13,
  exercises the native shutdown helper and performs real silent install,
  in-place `/S /UPDATE` and uninstall with a directory containing spaces and a
  missing intermediate parent; it checks both binaries have the GUI subsystem.
  Do not report that as passing until the workflow run actually succeeds.
- Native GUI acceptance on the operator's Windows machine is distinct:
  visible directory selection and browsing, existing-path reuse, process
  shutdown during live dictation, cancellation and UAC prompt behavior.

Do not copy Blazer's service lifecycle or its VPN-specific privilege policies
into Iris as placeholder code. Close remaining security gaps through a
separate verified design rather than pretending file-hash checks alone are
an equivalent protected installation bootstrap.
