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
    "IrisLiveSTT-$Version-windows-x64-setup.exe"
} else {
    "IrisLiveSTT-nightly-$Version-windows-x64-setup.exe"
}
$setup = Join-Path $stage $expectedName
if (-not [IO.File]::Exists($setup)) { throw "Missing built Windows Setup: $expectedName" }

$parent = Join-Path $env:RUNNER_TEMP ('IrisInstallerCI-' + [Guid]::NewGuid().ToString('N'))
$directory = Join-Path $parent 'Nested Apps\User Selected Folder'
$registryName = if ($Channel -eq 'stable') {
    'KobaProduction.ASR.Windows.Stable'
} else {
    'KobaProduction.ASR.Windows.Nightly'
}
$registryPath = "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$registryName"
$registry = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', 'Registry64')
try {
    [IO.Directory]::CreateDirectory($parent) | Out-Null
    # NSIS /D must be the LAST argument and must not be quoted.
    $installation = Start-Process -FilePath $setup -ArgumentList "/S /D=$directory" -Wait -PassThru
    if ($installation.ExitCode -ne 0) {
        $diagnostic = Join-Path $env:TEMP "IrisLiveSTT-$Channel-task-error.txt"
        if ([IO.File]::Exists($diagnostic)) {
            Write-Output ([IO.File]::ReadAllText($diagnostic))
        }
        Write-Output ('Installed files before failure: ' +
            ((Get-ChildItem -LiteralPath $parent -File -Recurse -ErrorAction SilentlyContinue |
              Select-Object -ExpandProperty FullName) -join ', '))
        throw "Silent install failed ($($installation.ExitCode))."
    }

    $identityPath = Join-Path $directory 'app-installation.json'
    $exe = Join-Path $directory 'IrisLiveSTT.exe'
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
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($exe))
    try {
        $reader.BaseStream.Position = 0x3c
        $pe = $reader.ReadInt32()
        $reader.BaseStream.Position = $pe + 24 + 68
        if ($reader.ReadUInt16() -ne 2) {
            throw 'IrisLiveSTT.exe is not a GUI subsystem executable.'
        }
    } finally { $reader.Dispose() }

    $scheduler = New-Object -ComObject Schedule.Service
    $scheduler.Connect()
    $tasks = $scheduler.GetFolder('\')
    $taskName = if ($Channel -eq 'stable') {
        'KobaProduction.IrisLiveSTT.Stable'
    } else {
        'KobaProduction.IrisLiveSTT.Nightly'
    }
    $task = $tasks.GetTask($taskName)
    # Task Scheduler canonicalizes its stored XML (notably GroupId). Check
    # actual COM task properties, as Koba PC Manager does, rather than raw XML.
    $definition = $task.Definition
    $taskAction = $definition.Actions.Item(1)
    $taskPrincipal = $definition.Principal
    $usersSid = 'S-1-5-32-545'
    $groupSid = [string]$taskPrincipal.GroupId
    if ($groupSid -and $groupSid -ne $usersSid) {
        try {
            $account = [Security.Principal.NTAccount]::new($groupSid)
            $groupSid = $account.Translate([Security.Principal.SecurityIdentifier]).Value
        } catch { }
    }
    $actual = "exe=$($taskAction.Path), args=$($taskAction.Arguments), " +
              "group=$($taskPrincipal.GroupId), resolved=$groupSid, " +
              "logonType=$($taskPrincipal.LogonType), runLevel=$($taskPrincipal.RunLevel)"
    Write-Output "Registered Iris task: $actual"
    if ($taskAction.Path -ine $exe -or
        $taskAction.Arguments -cne '--background' -or
        $groupSid -ne $usersSid -or
        [int]$taskPrincipal.LogonType -ne 4 -or
        [int]$taskPrincipal.RunLevel -ne 0) {
        throw "Iris sign-in task has unexpected identity or elevation: $actual"
    }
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
    $taskRemains = $false
    try {
        $afterTask = $tasks.GetTask($taskName)
        $taskRemains = $null -ne $afterTask
    } catch {
        # ITaskFolder.GetTask raises 0x80070002 when uninstall removed the
        # task. Windows PowerShell may wrap it as FileNotFoundException.
        $missing = $false
        $cause = $_.Exception
        while ($cause) {
            if ($cause.HResult -eq -2147024894) { $missing = $true; break }
            $cause = $cause.InnerException
        }
        if (-not $missing -and $_.Exception.Message -notmatch '0x80070002') {
            throw
        }
    }
    if ($taskRemains) { throw 'Uninstall left the login task behind.' }
    Write-Output "Native $Channel $Version setup: GUI subsystem, logon task, custom folder and uninstall passed."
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
