#Requires -Version 5.1
# Native Windows-only contract for the graceful close policy derived from Blazer.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'close-iris.ps1') -InstallDirectory $env:TEMP

function New-FakeIrisProcess {
    param([bool]$MainWindow = $true, [bool]$AcceptClose = $true, [bool]$ExitNormally = $true)
    $process = [pscustomobject]@{
        HasExited = $false
        MainWindowHandle = [IntPtr]([int]$MainWindow)
        AcceptClose = $AcceptClose
        ExitNormally = $ExitNormally
        CloseCount = 0
        WaitCount = 0
        KillCount = 0
    }
    $process | Add-Member ScriptMethod CloseMainWindow {
        $this.CloseCount++
        return $this.AcceptClose
    }
    $process | Add-Member ScriptMethod WaitForExit {
        param([int]$Milliseconds)
        $this.WaitCount++
        if ($this.ExitNormally) { $this.HasExited = $true }
        return $this.ExitNormally
    }
    $process | Add-Member ScriptMethod Kill {
        $this.KillCount++
        throw 'Forced process termination is not permitted'
    }
    return $process
}
function Assert-True {
    param([bool]$Valid, [string]$Reason)
    if (-not $Valid) { throw $Reason }
}
function Expect-Failure {
    param([scriptblock]$Run)
    $failed = $false
    try { & $Run } catch { $failed = $true }
    Assert-True $failed 'A refused/blocked process closure was accepted'
}

$first = New-FakeIrisProcess
$second = New-FakeIrisProcess
Close-IrisProcessSet -Processes @($first,$second) -TimeoutMilliseconds 1000
Assert-True ($first.CloseCount -eq 1 -and $second.CloseCount -eq 1) 'Not all Iris windows were asked to close'
Assert-True ($first.WaitCount -eq 1 -and $second.WaitCount -eq 1) 'Shutdown did not await all processes'
Assert-True ($first.KillCount -eq 0 -and $second.KillCount -eq 0) 'A process was forcefully killed'

$hidden = New-FakeIrisProcess -MainWindow $false
Close-IrisProcessSet -Processes @($hidden) -TimeoutMilliseconds 1000
Assert-True ($hidden.CloseCount -eq 0 -and $hidden.WaitCount -eq 1) 'Hidden tray session was not awaited'
Assert-True ($hidden.KillCount -eq 0) 'Headless tray session was killed'

$refused = New-FakeIrisProcess -AcceptClose $false -ExitNormally $false
Expect-Failure { Close-IrisProcessSet -Processes @($refused) -TimeoutMilliseconds 1000 }
Assert-True ($refused.KillCount -eq 0) 'Refusing process was killed'

$unresponsive = New-FakeIrisProcess -ExitNormally $false
Expect-Failure { Close-IrisProcessSet -Processes @($unresponsive) -TimeoutMilliseconds 1 }
Assert-True ($unresponsive.KillCount -eq 0) 'Hung process was killed'

# Real no-match path must be a no-op, not a global process-name kill.
$absent = Join-Path $env:TEMP ('Iris-Not-Installed-' + [Guid]::NewGuid().ToString('N'))
Close-IrisApplications -Directory $absent -TimeoutMilliseconds 1000
Write-Output 'Iris installer: graceful process shutdown and absent-path cases passed.'
