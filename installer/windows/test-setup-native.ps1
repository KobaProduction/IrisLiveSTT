#Requires -Version 5.1
# Native Windows-only CI smoke for the real NSIS binary and custom install path.
# Never invoke against an end-user machine or an existing installation.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('stable','nightly')][string]$Channel,
    [Parameter(Mandatory)][ValidatePattern('^0\.1\.[1-9][0-9]{0,2}$')][string]$Version
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or
    -not $env:RUNNER_TEMP -or
    -not [Security.Principal.WindowsPrincipal]::new(
      [Security.Principal.WindowsIdentity]::GetCurrent()
    ).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'This native test requires a privileged disposable GitHub Windows runner.'
}

$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$stage = Join-Path $root "rust/target/windows-staging/$Channel"
$expectedName = if ($Channel -eq 'stable') {
    "IrisLive-$Version-windows-x64-setup.exe"
} else {
    "IrisLive-nightly-$Version-windows-x64-setup.exe"
}
$setup = Join-Path $stage $expectedName
if (-not [IO.File]::Exists($setup)) { throw "Missing built Windows Setup: $expectedName" }

$parent = Join-Path $env:RUNNER_TEMP ('IrisInstallerCI-' + [Guid]::NewGuid().ToString('N'))
$directory = Join-Path $parent 'Nested Apps\User Selected Folder'
$registryName = if ($Channel -eq 'stable') {
    'KobaProduction.IrisLive.Windows.Stable'
} else {
    'KobaProduction.IrisLive.Windows.Nightly'
}
$registryPath = "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$registryName"
$registry = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', 'Registry64')
try {
    [IO.Directory]::CreateDirectory($parent) | Out-Null
    # NSIS /D must be the LAST argument and must not be quoted.
    $installation = Start-Process -FilePath $setup -ArgumentList "/S /D=$directory" -Wait -PassThru
    if ($installation.ExitCode -ne 0) {
        $diagnostic = Join-Path $env:TEMP "IrisLive-$Channel-task-error.txt"
        if ([IO.File]::Exists($diagnostic)) {
            Write-Output ([IO.File]::ReadAllText($diagnostic))
        }
        Write-Output ('Installed files before failure: ' +
            ((Get-ChildItem -LiteralPath $parent -File -Recurse -ErrorAction SilentlyContinue |
              Select-Object -ExpandProperty FullName) -join ', '))
        throw "Silent install failed ($($installation.ExitCode))."
    }

    $helper = Join-Path $stage 'IrisMaintenance.exe'
    $closing = Start-Process -FilePath $helper -ArgumentList ('close "' + $directory + '"') -Wait -PassThru
    if ($closing.ExitCode -ne 0) { throw 'Native shutdown helper failed on a fresh install.' }
    $identityPath = Join-Path $directory 'app-installation.json'
    $exe = Join-Path $directory 'IrisLive.exe'
    $uninstaller = Join-Path $directory 'uninstall.exe'
    if (-not ([IO.File]::Exists($identityPath) -and [IO.File]::Exists($exe) -and
          [IO.File]::Exists($uninstaller))) {
        throw 'Setup did not write the application, identity and uninstaller to the chosen directory.'
    }
    $identity = Get-Content -Raw -LiteralPath $identityPath | ConvertFrom-Json
    if ($identity.channel -cne $Channel -or $identity.version -cne $Version) {
        throw 'Installed identity does not match the built setup channel/version.'
    }
    # PE32+ Subsystem=2 is a Windows GUI app; Subsystem=3 would flash a console.
    foreach ($program in @($exe, $helper)) {
        $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($program))
        try {
            $reader.BaseStream.Position = 0x3c
            $pe = $reader.ReadInt32()
            $reader.BaseStream.Position = $pe + 24 + 68
            if ($reader.ReadUInt16() -ne 2) {
                throw "Unexpected console subsystem: $program"
            }
        } finally { $reader.Dispose() }
    }

    # The embedded updater uses /S /UPDATE: UAC is the only confirmation.
    $upgrade = Start-Process -FilePath $setup -ArgumentList '/S /UPDATE' -Wait -PassThru
    if ($upgrade.ExitCode -ne 0) {
        throw "Silent in-place update failed ($($upgrade.ExitCode))."
    }

    # NSIS owns login via HKLM Run; Windows launches the value in the
    # signed-in user's ordinary session. No PowerShell or Task Scheduler.
    $runName = if ($Channel -eq 'stable') {
        'KobaProduction.IrisLive.stable'
    } else {
        'KobaProduction.IrisLive.nightly'
    }
    $runRegistry = $registry.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\Run')
    if (-not $runRegistry) { throw 'Windows Run registry key missing' }
    try {
        $command = $runRegistry.GetValue($runName)
        $expectedCommand = '"' + $exe + '" --background'
        if ($command -cne $expectedCommand) {
            throw "Unexpected Iris Live login command: $command"
        }
    } finally { $runRegistry.Dispose() }
    Write-Output "Iris Live login uses HKLM Run: $command"
    $registration = $registry.OpenSubKey($registryPath)
    if (-not $registration) { throw 'Windows uninstall registration is missing.' }
    try {
        $registered = $registration.GetValue('InstallLocation')
        if ($registered -ine $directory) {
            throw "Registered directory differs from the selected directory: $registered"
        }
    } finally { $registration.Dispose() }

    $removal = Start-Process -FilePath $uninstaller -ArgumentList '/S' -Wait -PassThru
    if ($removal.ExitCode -ne 0) { throw "Silent uninstall failed ($($removal.ExitCode))." }
    if ([IO.File]::Exists($exe) -or [IO.File]::Exists($identityPath)) {
        throw 'Uninstall left the installed program behind.'
    }
    $after = $registry.OpenSubKey($registryPath)
    if ($after) { $after.Dispose(); throw 'Uninstall left the application registry key behind.' }
    $runRegistry = $registry.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\Run')
    if ($runRegistry) {
        try {
            if ($null -ne $runRegistry.GetValue($runName)) {
                throw 'Uninstall left Iris Live autostart in the registry.'
            }
        } finally { $runRegistry.Dispose() }
    }
    Write-Output "Native $Channel $Version setup: GUI, Run registry, custom folder and uninstall passed."
} finally {
    $registry.Dispose()
    # Do not silently delete a failed installation: leave it for the CI log
    # and disposable runner teardown. Clean only an empty fixture directory.
    if ([IO.Directory]::Exists($directory) -and
        @(Get-ChildItem -LiteralPath $directory -Force).Count -eq 0) {
        [IO.Directory]::Delete($directory)
    }
    if ([IO.Directory]::Exists($parent) -and
        @(Get-ChildItem -LiteralPath $parent -Force).Count -eq 0) {
        [IO.Directory]::Delete($parent)
    }
}
