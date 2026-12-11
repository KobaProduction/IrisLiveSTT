# Pinned NSIS compiler acquisition, adapted from the MIT-licensed Blazer build path.
# No installation, product files, or GitHub releases are modified.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Get-IrisNsisCompiler {
    param([string]$Compiler)
    $version = '3.13'
    $expected = 'ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8'
    if ($Compiler) {
        $Compiler = (Resolve-Path -LiteralPath $Compiler -ErrorAction Stop).Path
    } else {
        $cache = if ($env:RUNNER_TEMP) { Join-Path $env:RUNNER_TEMP 'iris-build-tools' }
            else { Join-Path $env:TEMP 'iris-build-tools' }
        $folder = 'nsis-' + $version
        $Compiler = Join-Path $cache "$folder/makensis.exe"
        if (-not (Test-Path -LiteralPath $Compiler -PathType Leaf)) {
            [IO.Directory]::CreateDirectory($cache) | Out-Null
            $archive = Join-Path $cache "$folder.zip"
            if (-not (Test-Path -LiteralPath $archive -PathType Leaf)) {
                $temporary = Join-Path $cache ([Guid]::NewGuid().ToString('N') + '.download')
                try {
                    # SourceForge sometimes serves an HTML mirror-selection page
                    # to Invoke-WebRequest. curl.exe follows actual file redirects.
                    # Never accept a mirror response until its SHA-256 matches.
                    $sources = @(
                        "https://downloads.sourceforge.net/project/nsis/NSIS%203/$version/$folder.zip",
                        "https://master.dl.sourceforge.net/project/nsis/NSIS%203/$version/$folder.zip",
                        "https://sourceforge.net/projects/nsis/files/NSIS%203/$version/$folder.zip/download"
                    )
                    $verified = $false
                    foreach ($url in $sources) {
                        & curl.exe --fail --location --silent --show-error --retry 2 --max-time 120 --output $temporary $url
                        if ($LASTEXITCODE -eq 0 -and
                            (Test-Path -LiteralPath $temporary -PathType Leaf) -and
                            (Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash -ieq $expected) {
                            $verified = $true
                            break
                        }
                        if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) }
                    }
                    if (-not $verified) {
                        throw 'Could not download an NSIS archive matching the pinned SHA-256.'
                    }
                    [IO.File]::Move($temporary, $archive)
                } finally {
                    if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) }
                }
            }
            if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ine $expected) {
                throw 'Cached NSIS archive does not match the pinned SHA-256.'
            }
            Expand-Archive -LiteralPath $archive -DestinationPath $cache -ErrorAction Stop
        }
    }
    if (-not (Test-Path -LiteralPath $Compiler -PathType Leaf)) { throw 'NSIS compiler was not found.' }
    $actualVersion = & $Compiler /VERSION
    if ($LASTEXITCODE -ne 0 -or $actualVersion -cne "v$version") {
        throw "NSIS $version is required."
    }
    [IO.Path]::GetFullPath($Compiler)
}

# Fixed upstream NSIS StdUtils release. Build-time only: the SHA-256-pinned
# native plug-in is embedded inside Setup; no PowerShell runs during install.
function Get-IrisNsisUserShellPlugin {
    param([string]$CacheRoot)
    $version = '2026-12-10'
    $url = 'https://github.com/lordmulder/stdutils/releases/download/1.15-1/StdUtils.2026-12-10.zip'
    $expected = 'f74f6d2deb9d5f4cc6dd36e96372b5f1557d59625be7aab8c90df24da32a50e6'
    if (-not (Test-Path -LiteralPath $CacheRoot -PathType Container)) {
        [IO.Directory]::CreateDirectory($CacheRoot) | Out-Null
    }
    $archive = Join-Path $CacheRoot "StdUtils.$version.zip"
    if (-not (Test-Path -LiteralPath $archive -PathType Leaf)) {
        $temporary = Join-Path $CacheRoot ([Guid]::NewGuid().ToString('N') + '.download')
        try {
            & curl.exe --fail --location --silent --show-error --retry 2 --max-time 120 --output $temporary $url
            if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $temporary -PathType Leaf)) {
                throw 'Could not retrieve pinned StdUtils native NSIS plug-in.'
            }
            if ((Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash -ine $expected) {
                throw 'Downloaded StdUtils plug-in archive failed SHA-256 verification.'
            }
            [IO.File]::Move($temporary, $archive)
        } finally {
            if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) }
        }
    }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ine $expected) {
        throw 'Cached StdUtils NSIS archive differs from the pinned release.'
    }
    $folder = Join-Path $CacheRoot "stdutils-$version"
    $plugin = Join-Path $folder 'Plugins\Unicode\StdUtils.dll'
    $header = Join-Path $folder 'Include\StdUtils.nsh'
    if (-not (Test-Path -LiteralPath $plugin -PathType Leaf)) {
        Expand-Archive -LiteralPath $archive -DestinationPath $folder -ErrorAction Stop
    }
    if (-not (Test-Path -LiteralPath $header -PathType Leaf) -or
        -not (Test-Path -LiteralPath (Join-Path $folder 'LGPL.txt') -PathType Leaf) -or
        -not (Test-Path -LiteralPath (Join-Path $folder 'LGPL_CLARIFICATION.txt') -PathType Leaf) -or
        (Get-FileHash -LiteralPath $header -Algorithm SHA256).Hash -ine '9015fa7f281973dcd18620bdcf80f4508ddf43b2aff24bbbc45bf647516c8226' -or
        (Get-FileHash -LiteralPath $plugin -Algorithm SHA256).Hash -ine '07e7c8b63a2b9b91ef00b20404d42b14560101e6ee72e7711c48d07999832a02') {
        throw 'The extracted StdUtils plug-in or license is missing or modified.'
    }
    $folder
}
