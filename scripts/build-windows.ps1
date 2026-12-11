# Local native Windows desktop build. No upload, installer or release.
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') {
    throw 'Iris Live STT desktop builds are supported on Windows only.'
}
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$manifest = Join-Path $project 'rust\Cargo.toml'
$target = 'x86_64-pc-windows-msvc'
# Download only lockfile-pinned Rust dependencies; no GitHub release/push.
& cargo fetch --manifest-path $manifest --locked --target $target
if ($LASTEXITCODE -ne 0) { throw 'Windows Rust dependency fetch failed.' }
& cargo build --manifest-path $manifest --locked --release --offline `
    --target $target -p iris-live-stt-windows --features desktop
if ($LASTEXITCODE -ne 0) {
    throw "Windows Cargo build failed (exit $LASTEXITCODE)."
}
# Rust-only service-free setup maintenance is a separate binary bundled
# inside NSIS, not left running as a service after installation.
& cargo build --manifest-path $manifest --locked --release --offline `
    --target $target -p iris-live-stt-windows-installer --bin iris-live-stt-windows-installer
if ($LASTEXITCODE -ne 0) { throw 'Windows maintenance helper build failed.' }
Write-Output 'Iris Live STT Windows app and installer-maintenance binaries built locally.'
