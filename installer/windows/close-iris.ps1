#Requires -Version 5.1
# Graceful shutdown of this *exact* installed Iris Live STT process.
# Adapted from Blazer's Close-BlazerApplications / Close-BlazerProcessSet.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$InstallDirectory,
    [ValidateRange(1000,60000)][int]$TimeoutMilliseconds = 15000
)
# The NSIS bootstrap may inherit PowerShell 7 module paths from a runner.
# Use the installed Windows PowerShell modules, as the Blazer helper does.
$env:PSModulePath = [IO.Path]::Combine($PSHOME, 'Modules')
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Close-IrisProcessSet {
    param([object[]]$Processes, [int]$TimeoutMilliseconds = 15000)
    foreach ($application in $Processes) {
        if ($application.HasExited) { continue }
        # Visible GUI receives WM_CLOSE as in Blazer. A tray-only process
        # has no main window; its resident egui logic observes the
        # admin-created maintenance-close marker instead.
        if ($application.MainWindowHandle -ne [IntPtr]::Zero) {
            [void]$application.CloseMainWindow()
        }
    }
    $deadline = [DateTime]::UtcNow.AddMilliseconds($TimeoutMilliseconds)
    foreach ($application in $Processes) {
        $remaining = [Math]::Max(0, [int]($deadline - [DateTime]::UtcNow).TotalMilliseconds)
        if (-not $application.WaitForExit($remaining)) {
            throw 'Iris Live STT did not close in time. Finish its recording and retry.'
        }
    }
}

function Close-IrisApplications {
    param([string]$Directory, [int]$TimeoutMilliseconds = 15000)
    $expected = [IO.Path]::GetFullPath((Join-Path $Directory 'IrisLiveSTT.exe'))
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    $owned = [Collections.Generic.List[Diagnostics.Process]]::new()
    try {
        foreach ($candidate in @(Get-CimInstance Win32_Process -Filter "Name='IrisLiveSTT.exe'")) {
            # Never close a different channel, installation, or same-name process.
            if (-not $candidate.ExecutablePath -or
                $candidate.ExecutablePath -ine $expected) { continue }
            if ($candidate.SessionId -ne $session) {
                throw 'Iris Live STT is running in another Windows session.'
            }
            try { $application = [Diagnostics.Process]::GetProcessById($candidate.ProcessId) }
            catch [ArgumentException] { continue }  # Exited after CIM enumeration.
            try {
                [void]$application.Handle
                if ($application.HasExited) { continue }
                if ($application.MainModule.FileName -ine $expected -or
                    [Math]::Abs($application.StartTime.ToUniversalTime().Ticks -
                      $candidate.CreationDate.ToUniversalTime().Ticks) -ge 10) {
                    throw 'Iris Live STT process identity changed; no process was closed.'
                }
                $owned.Add($application)
                $application = $null
            } finally {
                if ($null -ne $application) { $application.Dispose() }
            }
        }
        if ($owned.Count -gt 0) {
            $marker = Join-Path $Directory '.iris-maintenance-close'
            $stream = [IO.File]::Open($marker, [IO.FileMode]::CreateNew,
                                     [IO.FileAccess]::Write, [IO.FileShare]::None)
            try {
                $bytes = [Text.Encoding]::ASCII.GetBytes('IrisLiveSTT.Close.v1')
                $stream.Write($bytes, 0, $bytes.Length)
                $stream.Flush($true)
            } finally { $stream.Dispose() }
            try {
                Close-IrisProcessSet -Processes $owned.ToArray() -TimeoutMilliseconds $TimeoutMilliseconds
            } finally {
                if ([IO.File]::Exists($marker)) { [IO.File]::Delete($marker) }
            }
        }
    } finally {
        foreach ($application in $owned) { $application.Dispose() }
    }
}

# The native fixture dot-sources this file to exercise the exact close
# policy without touching any real process on the GitHub runner.
if ($MyInvocation.InvocationName -ne '.') {
    try {
        Close-IrisApplications -Directory $InstallDirectory -TimeoutMilliseconds $TimeoutMilliseconds
        Write-Output 'IRIS_APP_CLOSED'
    } catch {
        Write-Output ('IRIS_APP_CLOSE_FAILED: ' + $_.Exception.Message)
        exit 1
    }
}
