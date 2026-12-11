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
