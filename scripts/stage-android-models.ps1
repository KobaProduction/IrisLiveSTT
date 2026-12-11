# Windows staging of pinned upstream TZF3 language packs and VAD for Android/Windows.
# The historic Telegram TZF2 hashes in docs/MODELS.md are intentionally different.
# This fetches pinned, auditable files; it never signs, installs or publishes.
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Android model staging requires Windows.' }
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$catalog = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'pinned-models.json') -Raw | ConvertFrom-Json
$revision = $catalog.source_revision
$work = Join-Path $project 'rust\target\model-staging\source'
$staged = Join-Path $project 'rust\target\model-staging\verified'
$assets = Join-Path $project 'app\src\full\assets\models'
if (Test-Path -LiteralPath $work) {
    throw 'Existing temporary model source checkout requires review; refusing overwrite.'
}
if (Test-Path -LiteralPath $staged) {
    throw 'Existing verified model staging folder requires review; refusing overwrite.'
}
if ((Test-Path -LiteralPath $assets) -and
    @(Get-ChildItem -LiteralPath $assets -Force).Count -gt 0) {
    throw 'Model destination already contains files; refusing overwrite.'
}
New-Item -ItemType Directory -Force -Path $work, $staged | Out-Null
& git -C $work init -q
if ($LASTEXITCODE -ne 0) { throw 'Could not initialize pinned model checkout.' }
& git -C $work remote add origin https://github.com/dkaraush/tinyasr.git
if ($LASTEXITCODE -ne 0) { throw 'Could not configure upstream model source.' }
& git -C $work fetch --depth 1 origin $revision
if ($LASTEXITCODE -ne 0) { throw 'Pinned model revision is unavailable.' }
& git -C $work checkout -q --detach FETCH_HEAD
if ($LASTEXITCODE -ne 0 -or (& git -C $work rev-parse HEAD).Trim() -ne $revision) {
    throw 'Downloaded model repository revision differs from pinned identity.'
}
$packs = @($catalog.models)
foreach ($pack in $packs) {
    $compressed = Join-Path (Join-Path $work 'models') $pack.compressed
    $output = Join-Path $staged $pack.name
    if (-not (Test-Path -LiteralPath $compressed -PathType Leaf)) {
        throw "Pinned upstream model archive absent: $($pack.compressed)"
    }
    $input = [IO.File]::OpenRead($compressed)
    $gzip = [IO.Compression.GZipStream]::new($input, [IO.Compression.CompressionMode]::Decompress)
    $result = [IO.File]::Create($output)
    try { $gzip.CopyTo($result) }
    finally { $result.Dispose(); $gzip.Dispose(); $input.Dispose() }
    $file = [IO.File]::OpenRead($output)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $actual = [BitConverter]::ToString($sha.ComputeHash($file)).Replace('-', '').ToLowerInvariant() }
    finally { $sha.Dispose(); $file.Dispose() }
    if ($actual -ne $pack.sha256) { throw "Pinned model digest mismatch: $($pack.name)" }
    if ((Get-Item -LiteralPath $output).Length -ne $pack.size) {
        throw "Pinned model file size differs: $($pack.name)"
    }
    Write-Output ("Verified model: $($pack.name), bytes=$(([IO.FileInfo]::new($output)).Length)")
}
New-Item -ItemType Directory -Force -Path $assets | Out-Null
foreach ($pack in $packs) {
    $source = Join-Path $staged $pack.name
    Copy-Item -LiteralPath $source -Destination (Join-Path $assets $pack.name)
}
Write-Output 'PINNED_ANDROID_FULL_MODELS_READY_LOCAL_ONLY'
