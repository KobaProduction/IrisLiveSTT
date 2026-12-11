# Local-only NSIS packaging for Iris Live on native Windows MSVC.
# Never signs, installs or publishes an installer. Reject dirty/fake release identities.
param(
  [ValidateSet('stable','nightly')][string]$Channel = 'nightly',
  [ValidatePattern('^[0-9]+\.[0-9]+\.[0-9]+$')][string]$Version = '0.1.1',
  [ValidateRange(1,2100000000)][int]$Sequence = 1,
  [ValidateRange(0,2100000000)][int]$Revision = 0,
  [ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
  [string]$NsisPath,
  [switch]$LocalFixture
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Windows packaging must run on Windows.' }
if ([string]::IsNullOrWhiteSpace($Commit)) { throw 'Explicit source Git SHA required.' }
if ($Channel -eq 'nightly' -and $Revision -lt 1) { throw 'Nightly requires a positive revision.' }
if ($Channel -eq 'stable' -and $Revision -ne 0) { throw 'Stable must not have a Nightly revision.' }
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$manifest = Join-Path $project 'rust\Cargo.toml'
$installer = Join-Path $project 'installer\windows\iris-live-stt.nsi'
$targetExe = Join-Path $project 'rust\target\x86_64-pc-windows-msvc\release\IrisLive.exe'
$managerExe = Join-Path $project 'rust\target\x86_64-pc-windows-msvc\release\iris-live-stt-windows-installer.exe'
if (-not (Test-Path -LiteralPath $targetExe -PathType Leaf) -or
    -not (Test-Path -LiteralPath $managerExe -PathType Leaf)) {
  throw 'Windows app or maintenance helper missing. Run scripts/build-windows.ps1 first.'
}
if ($LocalFixture) {
  if ($Commit -ne ('0' * 40)) { throw 'Local test fixtures must use an all-zero synthetic source commit.' }
  Write-Warning 'LOCAL TEST FIXTURE: synthetic release identity, not publishable.'
} else {
  $head = (& git -C $project rev-parse HEAD).Trim()
  if ($LASTEXITCODE -ne 0 -or $head -ne $Commit) {
    throw 'Packaging commit differs from the checked-out Git HEAD.'
  }
  $changes = & git -C $project status --porcelain
  if ($LASTEXITCODE -ne 0 -or $changes) {
    throw 'Release packaging refuses uncommitted or untracked source changes.'
  }
}
. (Join-Path $PSScriptRoot 'nsis-toolchain.ps1')
$nsisExe = Get-IrisNsisCompiler -Compiler $NsisPath
$staging = Join-Path $project ('rust\target\windows-staging\' + $Channel)
New-Item -ItemType Directory -Force -Path $staging | Out-Null
foreach ($file in @('app-installation.json','app-owned-files.json')) {
  if (Test-Path (Join-Path $staging $file)) { throw 'Refusing to overwrite previous installer metadata.' }
}
Copy-Item -LiteralPath $targetExe -Destination (Join-Path $staging 'IrisLive.exe')
Copy-Item -LiteralPath $managerExe -Destination (Join-Path $staging 'IrisMaintenance.exe')
Copy-Item -LiteralPath (Join-Path $project 'third_party\tinyasr\LICENSE') -Destination (Join-Path $staging 'LICENSE')
Copy-Item -LiteralPath (Join-Path $project 'NOTICE') -Destination (Join-Path $staging 'THIRD_PARTY_NOTICES.md')
# Only package the exact pinned offline models, never arbitrary user imports.
# These are release-owned, read-only defaults under Program Files/models.
$catalog = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'pinned-models.json') -Raw | ConvertFrom-Json
$modelPins = @($catalog.models | Where-Object { $_.name -in @('en-ru-uk.tzf','silero_vad.onnx') })
if ($modelPins.Count -ne 2) { throw 'Pinned model catalogue is missing Windows defaults.' }
$modelSource = Join-Path $project 'rust\target\model-staging\verified'
$modelTarget = Join-Path $staging 'models'
New-Item -ItemType Directory -Force -Path $modelTarget | Out-Null
foreach ($pin in $modelPins) {
  $source = Join-Path $modelSource $pin.name
  if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
    throw "Pinned Windows model is absent: $($pin.name). Stage verified models before packaging."
  }
  $sourceInfo = Get-Item -LiteralPath $source
  if ($sourceInfo.Length -ne $pin.size -or
      (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash.ToLowerInvariant() -ne $pin.sha256) {
    throw "Pinned Windows model bytes differ from the approved release: $($pin.name)"
  }
  $dest = Join-Path $modelTarget $pin.name
  Copy-Item -LiteralPath $source -Destination $dest
  if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash.ToLowerInvariant() -ne $pin.sha256) {
    throw "Staged Windows model checksum differs: $($pin.name)"
  }
}
& cargo run --quiet --locked --offline --manifest-path $manifest `
    -p iris-live-stt-windows-installer -- stage $staging $Channel $Version $Sequence $Revision $Commit
if ($LASTEXITCODE -ne 0) { throw 'Windows installation manifest generation failed.' }
& cargo run --quiet --locked --offline --manifest-path $manifest `
    -p iris-live-stt-windows-installer -- verify $staging
if ($LASTEXITCODE -ne 0) { throw 'Windows staging hash verification failed.' }
$releaseStem = if ($Channel -eq 'nightly') { "IrisLive-nightly-$Version" } else { "IrisLive-$Version" }
$setupName = "$releaseStem-windows-x64-setup.exe"
$destination = Join-Path $staging $setupName
if (Test-Path -LiteralPath $destination) { throw 'Refusing to overwrite existing installer.' }
$closeHelper = Join-Path $project 'installer\windows\close-iris.ps1'
if (-not (Test-Path -LiteralPath $closeHelper -PathType Leaf)) { throw 'Iris shutdown helper is missing.' }
$startupHelper = Join-Path $project 'installer\windows\autostart.ps1'
if (-not (Test-Path -LiteralPath $startupHelper -PathType Leaf)) { throw 'Iris logon-task helper is missing.' }
# NSIS 3 on Windows defaults BOM-less .nsi input to ACP. Without an explicit
# UTF-8 input codepage, all Russian LangString labels become mojibake.
$nsisArgs = @('-INPUTCHARSET', 'UTF8', "/DSTAGE=$staging", "/DCHANNEL=$Channel",
    "/DVERSION=$Version", "/DREVISION=$Revision", "/DCLOSE_HELPER=$closeHelper",
    "/DSTARTUP_HELPER=$startupHelper", "/DSETUP_OUT=$destination")
# Decode the script through makensis itself and verify both Russian controls.
# This is a compilation acceptance gate, not a check of the source file encoding.
$preprocessed = & $nsisExe -INPUTCHARSET UTF8 -OUTPUTCHARSET UTF8 -PPO `
    "/DSTAGE=$staging" "/DCHANNEL=$Channel" "/DVERSION=$Version" "/DREVISION=$Revision" `
    "/DCLOSE_HELPER=$closeHelper" "/DSTARTUP_HELPER=$startupHelper" `
    "/DSETUP_OUT=$destination" $installer
if ($LASTEXITCODE -ne 0) { throw 'NSIS UTF-8 preprocessor verification failed.' }
$decoded = $preprocessed -join "`n"
foreach ($phrase in @('Автозапуск Iris Live в трее', 'Запустить Iris Live в трее',
    'Автозапуск и первый запуск')) {
  if (-not $decoded.Contains($phrase)) {
    throw "NSIS produced corrupted Russian localization: $phrase"
  }
}
& $nsisExe @nsisArgs $installer
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $destination -PathType Leaf)) {
  throw 'NSIS packaging failed; no installer was accepted.'
}
& cargo run --quiet --locked --offline --manifest-path $manifest `
    -p iris-live-stt-windows-installer -- feed $staging $destination
if ($LASTEXITCODE -ne 0) { throw 'Windows update manifest creation failed.' }
& cargo run --quiet --locked --offline --manifest-path $manifest `
    -p iris-live-stt-windows-installer -- verify-feed $staging $destination
if ($LASTEXITCODE -ne 0) { throw 'Windows installer integrity check failed.' }
if ($LocalFixture) {
  'LOCAL TEST ONLY - source identity is synthetic; do not install or publish.' |
    Set-Content -LiteralPath (Join-Path $staging 'LOCAL-FIXTURE-DO-NOT-PUBLISH.txt')
}
Write-Output "Windows installer staged locally: $destination"
Write-Output 'NOT published or signed. Code-signing and update acceptance are outstanding.'
