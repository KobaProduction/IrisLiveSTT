#Requires -Version 5.1
# One per-channel Task Scheduler entry for a non-elevated user-session Iris.
# Based on Koba PC Manager's TASK_LOGON_GROUP / LeastPrivilege design.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Snapshot','Apply','Restore','Remove','Launch')][string]$Operation,
    [Parameter(Mandatory)][ValidateSet('stable','nightly')][string]$Channel,
    [Parameter(Mandatory)][string]$InstallDirectory,
    [string]$SnapshotPath,
    [ValidateSet(0,1)][int]$StartAtLogon = 1
)
$env:PSModulePath = [IO.Path]::Combine($PSHOME, 'Modules')
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$name = if ($Channel -eq 'nightly') {
    'KobaProduction.IrisLiveSTT.Nightly'
} else {
    'KobaProduction.IrisLiveSTT.Stable'
}
$expected = [IO.Path]::GetFullPath((Join-Path $InstallDirectory 'IrisLiveSTT.exe'))
$service = New-Object -ComObject Schedule.Service
$service.Connect()
$root = $service.GetFolder('\')

function Get-RegisteredTask {
    param($Folder, [string]$Name)
    try { return $Folder.GetTask($Name) }
    catch {
        # Depending on Windows PowerShell's COM binder, GetTask's
        # 0x80070002 may surface as FileNotFoundException, COMException,
        # or a wrapped MethodInvocationException. Inspect HRESULT, not type.
        $cause = $_.Exception
        while ($cause) {
            if ($cause.HResult -eq -2147024894) { return $null }
            $cause = $cause.InnerException
        }
        # The Windows PowerShell COM method binder sometimes drops the
        # HRESULT on the wrapped exception but includes it in the message.
        # This fallback is limited to this one GetTask lookup.
        if ($_.Exception.Message -match '0x80070002') { return $null }
        throw
    }
}
function Assert-OwnedTask {
    param($Task, [string]$Expected)
    if (-not $Task) { return }
    $xml = [xml]$Task.Xml
    $ns = [Xml.XmlNamespaceManager]::new($xml.NameTable)
    $ns.AddNamespace('t', 'http://schemas.microsoft.com/windows/2004/02/mit/task')
    $command = $xml.SelectSingleNode('//t:Actions/t:Exec/t:Command', $ns)
    if (-not $command -or $command.InnerText -ine $Expected) {
        throw 'Existing sign-in task has a different executable. Refusing to replace it.'
    }
}
function New-TaskXml {
    param([string]$Executable, [string]$Directory, [int]$AtLogon)
    $exe = [Security.SecurityElement]::Escape($Executable)
    $dir = [Security.SecurityElement]::Escape($Directory)
    $trigger = if ($AtLogon -eq 1) { 'true' } else { 'false' }
    @"
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Author>Koba Production</Author><Description>Iris Live STT user-session tray</Description></RegistrationInfo>
<Triggers><LogonTrigger><Enabled>$trigger</Enabled></LogonTrigger></Triggers>
<Principals><Principal id="User"><GroupId>S-1-5-32-545</GroupId><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
<AllowHardTerminate>false</AllowHardTerminate><StartWhenAvailable>true</StartWhenAvailable>
<RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable><Enabled>true</Enabled>
<RunOnlyIfIdle>false</RunOnlyIfIdle><ExecutionTimeLimit>PT0S</ExecutionTimeLimit></Settings>
<Actions Context="User"><Exec><Command>$exe</Command><Arguments>--background</Arguments><WorkingDirectory>$dir</WorkingDirectory></Exec></Actions></Task>
"@
}
try {
    $old = Get-RegisteredTask $root $name
    Assert-OwnedTask $old $expected
    switch ($Operation) {
        'Snapshot' {
            if (-not $SnapshotPath) { throw 'Snapshot path required' }
            if ($old) { [IO.File]::WriteAllText($SnapshotPath, $old.Xml) }
        }
        'Apply' {
            if (-not [IO.File]::Exists($expected)) { throw 'Iris executable missing' }
            $xml = New-TaskXml $expected $InstallDirectory $StartAtLogon
            [void]$root.RegisterTask($name, $xml, 6, 'S-1-5-32-545', $null, 4, $null)
        }
        'Restore' {
            if (-not $SnapshotPath) { throw 'Snapshot path required' }
            if ([IO.File]::Exists($SnapshotPath)) {
                $xml = [IO.File]::ReadAllText($SnapshotPath)
                [void]$root.RegisterTask($name, $xml, 6, 'S-1-5-32-545', $null, 4, $null)
            } elseif ($old) {
                $root.DeleteTask($name, 0)
            }
        }
        'Remove' {
            if ($old) { $root.DeleteTask($name, 0) }
        }
        'Launch' {
            if (-not $old) { throw 'Iris sign-in task missing' }
            $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
            if ($session -le 0) { throw 'No interactive Windows session available' }
            [void]$old.RunEx($null, 4, $session, '')
        }
    }
    Write-Output "IRIS_TASK_$Operation"
} catch {
    $message = "IRIS_TASK_FAILED [$Operation]: $($_.Exception.Message) at $($_.InvocationInfo.ScriptLineNumber)"
    Write-Output $message
    try {
        $diagnostic = Join-Path $env:TEMP "IrisLiveSTT-$Channel-task-error.txt"
        [IO.File]::WriteAllText($diagnostic, $message)
    } catch { }
    exit 1
}
