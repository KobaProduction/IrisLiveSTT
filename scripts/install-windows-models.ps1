# Local-only installation of SHA-256 verified tinyasr language packs for Windows.
# No overwrite, no audio upload, no APK signing and no GitHub release.
param([ValidateSet('stable','nightly')][string]$Channel = 'stable')
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Windows model installation requires Windows.' }
if ([string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) { throw 'LOCALAPPDATA unavailable.' }
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$source = Join-Path $project 'rust\target\model-staging\verified'
$subdir = if ($Channel -eq 'nightly') { 'Iris Live STT Nightly' } else { 'Iris Live STT' }
$target = Join-Path $env:LOCALAPPDATA ('Koba Production\' + $subdir + '\models')
$catalog = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'pinned-models.json') -Raw | ConvertFrom-Json
$packs = @($catalog.models)
function Confirm-Model([string]$path, [psobject]$info) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Missing required model: $($info.name)"
    }
    if ((Get-Item -LiteralPath $path).Length -ne $info.size) {
        throw "Unexpected model length: $($info.name)"
    }
    $stream = [IO.File]::OpenRead($path)
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $hash = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
        $stream.Dispose()
    }
    if ($hash -ne $info.sha256) { throw "Pinned model digest mismatch: $($info.name)" }
}
# Complete preflight before writing into the user's data directory.
foreach ($pack in $packs) {
    Confirm-Model (Join-Path $source $pack.name) $pack
    $dest = Join-Path $target $pack.name
    if (Test-Path -LiteralPath $dest) { Confirm-Model $dest $pack }
}
New-Item -ItemType Directory -Force -Path $target | Out-Null
foreach ($pack in $packs) {
    $dest = Join-Path $target $pack.name
    if (Test-Path -LiteralPath $dest) {
        Write-Output "Verified existing model: $($pack.name)"
        continue
    }
    $temp = Join-Path $target ($pack.name + '.part-' + [guid]::NewGuid().ToString('N'))
    try {
        Copy-Item -LiteralPath (Join-Path $source $pack.name) -Destination $temp -ErrorAction Stop
        Confirm-Model $temp $pack
        [IO.File]::Move($temp, $dest)
    } finally {
        if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp -Force }
    }
    Write-Output "Installed verified model: $($pack.name)"
}
Write-Output "Iris Live STT $Channel models ready: $target"
