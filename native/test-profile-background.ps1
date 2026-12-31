# Run the real profiler against synthetic counters in this script's scope.
$ErrorActionPreference = "Stop"
$fixture = @{ Sample = 0; Bytes = 1MB }

function Get-Process {
    param([int]$Id)
    if ($Id -eq 3 -and $fixture.Missing -gt 0) {
        $fixture.Missing--
        Microsoft.PowerShell.Management\Get-Process -Id 2147483647 -ErrorAction Stop
    }
    if ($Id -eq 3 -and $fixture.Denied) { throw "Access denied" }
    $offset = @{ 1 = 1; 2 = 4; 3 = 6; 4 = 3; 5 = 0 }[$Id]
    $process = [pscustomobject]@{
        HasExited = $false
        StartTime = ([datetime]"2026-01-01").AddSeconds($offset)
    }
    $process | Add-Member -MemberType ScriptMethod -Name Refresh -Value {}
    $process
}

function Get-CimInstance {
    param([string]$ClassName)
    if ($ClassName.EndsWith("_Process")) {
        $fixture.Sample++
        # Only 1 -> 2 -> 3 is real. Both 4 and 5 predate their apparent parents.
        foreach ($pair in @(@(1,0), @(2,1), @(3,2), @(4,2), @(5,1))) {
            [pscustomobject]@{
                IDProcess = $pair[0]
                CreatingProcessID = $pair[1]
                WorkingSetPrivate = if ($pair[0] -eq 1) { $fixture.Bytes } else { 1MB }
                PercentProcessorTime = $fixture.Sample * 100000
                Timestamp_Sys100NS = $fixture.Sample * 1e7
            }
        }
    } else {
        if ($fixture.Churn -and $fixture.Sample -eq 2) {
            [pscustomobject]@{
                IDThread = 23
                IDProcess = 1
                ContextSwitchesPersec = 11
                Timestamp_PerfTime = $fixture.Sample * 2e7
                Frequency_PerfTime = 1e7
            }
        }
        [pscustomobject]@{
            IDThread = 22
            IDProcess = 1
            ContextSwitchesPersec = $fixture.Sample * 24
            Timestamp_PerfTime = $fixture.Sample * 2e7
            Frequency_PerfTime = 1e7
        }
    }
}

$profileScript = Join-Path $PSScriptRoot "profile-background.ps1"
$rows = @(& $profileScript -RootId 1 -State background -Samples 2)
if ($rows.Count -ne 2 -or $rows[1].Processes -ne 3 -or $rows[1].PrivateBytes -ne 3MB) {
    throw "Expected three processes after excluding reused parent IDs."
}
if ($rows[1].CpuPercentOfOneCore -ne 3 -or $rows[1].ContextSwitchesPerSecond -ne 12) {
    throw "Expected independent process and thread sample intervals."
}
$fixture.Sample = 0
$fixture.Churn = $true
$rows = @(& $profileScript -RootId 1 -State background -Samples 2)
if ($null -ne $rows[1].ContextSwitchesPerSecond -or $rows[1].CpuPercentOfOneCore -ne 3) {
    throw "Thread churn invalidates the switch rate only."
}
$fixture.Churn = $false
$fixture.Missing = 1
$fixture.Sample = 0
$rows = @(& $profileScript -RootId 1 -State background -Samples 2)
if ($fixture.Sample -ne 3 -or $rows.Count -ne 2 -or $rows[1].Processes -ne 3) {
    throw "Expected one fresh snapshot after a child exited."
}
$fixture.Missing = 4
try {
    & $profileScript -RootId 1 -State open -Samples 2 | Out-Null
    throw "Repeated exits should fail."
} catch {
    if ($fixture.Missing -ne 1 -or $_.FullyQualifiedErrorId -notlike "NoProcessFoundForGivenId,*") { throw }
}
$fixture.Missing = 0
$fixture.Denied = $true
$fixture.Sample = 0
try {
    & $profileScript -RootId 1 -State open -Samples 2 | Out-Null
    throw "Access errors should fail."
} catch {
    if ($fixture.Sample -ne 1 -or $_.Exception.Message -ne "Access denied") { throw }
}
$fixture.Denied = $false
$fixture.Bytes = 18MB
try {
    & $profileScript -RootId 1 -State background -Samples 2 | Out-Null
    throw "The process tree reached the limit without failing."
} catch {
    if ($_.Exception.Message -notlike "*reached or exceeded 20 MiB*") { throw }
}
Write-Output "Process tree, bounded retry, thread churn, clock and 20 MiB boundary checks passed."
