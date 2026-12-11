# Windows-hosted cross-compilation of the opt-in Android ARM64 Rust renderer.
# Only stages the JNI library. No APK signing, installation or publishing.
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Android Rust Windows build requires Windows.' }
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$manifest = Join-Path $project 'rust\Cargo.toml'
$target = 'aarch64-linux-android'
$ndk = $env:ANDROID_NDK_HOME
if ([string]::IsNullOrWhiteSpace($ndk)) {
    if ([string]::IsNullOrWhiteSpace($env:ANDROID_HOME)) {
        throw 'Set ANDROID_NDK_HOME or ANDROID_HOME to an installed Android SDK/NDK.'
    }
    $ndk = Join-Path $env:ANDROID_HOME 'ndk\27.0.12077973'
}
$compiler = Join-Path $ndk 'toolchains\llvm\prebuilt\windows-x86_64\bin\aarch64-linux-android23-clang.cmd'
if (-not (Test-Path -LiteralPath $compiler -PathType Leaf)) {
    throw 'Android NDK API23 ARM64 linker is missing.'
}
$installed = & rustup target list --installed
if ($LASTEXITCODE -ne 0 -or $installed -notcontains $target) {
    throw 'Rust aarch64-linux-android target is missing.'
}
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $compiler
$env:CARGO_TARGET_DIR = Join-Path $project 'rust\target'
& cargo fetch --manifest-path $manifest --locked --target $target
if ($LASTEXITCODE -ne 0) { throw 'Android Rust dependencies are unavailable.' }
& cargo build --manifest-path $manifest --locked --offline --release `
    -p iris-live-stt-android --target $target
if ($LASTEXITCODE -ne 0) { throw 'Android ARM64 Rust compilation failed.' }
$source = Join-Path $env:CARGO_TARGET_DIR 'aarch64-linux-android\release\libiris_live_stt_android.so'
if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
    throw 'Compiled Android Rust library does not exist.'
}
$staging = Join-Path $env:CARGO_TARGET_DIR 'android-jnilibs\arm64-v8a'
New-Item -ItemType Directory -Force -Path $staging | Out-Null
Copy-Item -LiteralPath $source -Destination (Join-Path $staging 'libiris_live_stt_android.so') -Force
Write-Output 'Iris Live STT Rust Android ARM64 library staged locally; no APK was signed or installed.'
