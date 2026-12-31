# Read-only laptop check. The operator chooses the mode before starting each sample.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][int]$RootId,
    [Parameter(Mandatory)][ValidateSet("open", "minimized", "background")][string]$State,
    [ValidateRange(2, 120)][int]$Samples = 10
)

$ErrorActionPreference = "Stop"
$root = Get-Process -Id $RootId
$started = $root.StartTime
$records = for ($i = 0; $i -lt $Samples; $i++) {
    # A short-lived level reader can exit after the counter snapshot.
    for ($attempt = 1; $attempt -le 3; $attempt++) {
        try {
            $root.Refresh()
            if ($root.HasExited -or $root.StartTime -ne $started) { throw "Gliscor exited during sampling." }
            $rows = Get-CimInstance -ClassName Win32_PerfRawData_PerfProc_Process |
                Where-Object { $_.IDProcess -gt 0 }
            $tree = @($rows | Where-Object IDProcess -eq $RootId)
            if ($tree.Count -ne 1) { throw "No unique root in process counters." }
            $birth = @{}
            $birth[[long]$RootId] = $started
            $children = $tree
            while ($children.Count -gt 0) {
                $children = @($rows | Where-Object {
                    if ($_.CreatingProcessID -in $children.IDProcess -and $_.IDProcess -notin $tree.IDProcess) {
                        # A parent PID can be reused while a previous owner's child is still alive.
                        $created = (Get-Process -Id $_.IDProcess).StartTime
                        if (!$created) { throw "Child start time unavailable." }
                        if ($created -ge $birth[[long]$_.CreatingProcessID]) {
                            $birth[[long]$_.IDProcess] = $created
                            $true
                        }
                    }
                })
                $tree += $children
            }
            break
        } catch {
            if ($attempt -eq 3 -or $_.FullyQualifiedErrorId -ne
                "NoProcessFoundForGivenId,Microsoft.PowerShell.Commands.GetProcessCommand") { throw }
        }
    }
    $bytes = ($tree | Measure-Object -Property WorkingSetPrivate -Sum).Sum
    if ($bytes -le 0) { throw "Private working set unavailable." }
    $threads = Get-CimInstance -ClassName Win32_PerfRawData_PerfProc_Thread |
        Where-Object { $_.IDProcess -in $tree.IDProcess }
    if (!$threads) { throw "Thread counters unavailable." }
    $threadTicks = $threads[0].Timestamp_PerfTime
    $frequency = $threads[0].Frequency_PerfTime
    if (!$threadTicks -or !$frequency) { throw "Thread sample clock unavailable." }
    $cpu = ($tree | Measure-Object -Property PercentProcessorTime -Sum).Sum
    $ticks = $tree[0].Timestamp_Sys100NS
    $members = ($birth.GetEnumerator() | Sort-Object Key | ForEach-Object {
        "$($_.Key)-$($_.Value.Ticks)"
    }) -join ","
    $switches = @{}
    $comparable = $i -gt 0 -and $threads.Count -eq $prior.Count
    $delta = 0
    foreach ($thread in $threads) {
        $key = "$($thread.IDProcess)-$($thread.IDThread)-$($thread.ElapsedTime)"
        $switches[$key] = [long]$thread.ContextSwitchesPersec
        if ($comparable -and $prior.ContainsKey($key) -and $switches[$key] -ge $prior[$key]) {
            $delta += $switches[$key] - $prior[$key]
        } else {
            $comparable = $false
        }
    }
    $cpuPercent = $switchRate = $null
    if ($i -gt 0 -and $members -eq $lastMembers -and $ticks -gt $lastTime -and $cpu -ge $lastCpu) {
        $cpuPercent = [math]::Round(($cpu - $lastCpu) / ($ticks - $lastTime) * 100, 3)
        if ($comparable -and $frequency -eq $lastFrequency -and $threadTicks -gt $lastThreadTime) {
            $seconds = ($threadTicks - $lastThreadTime) / $frequency
            $switchRate = [math]::Round($delta / $seconds, 1)
        }
    }
    [pscustomobject]@{
        State = $State
        Processes = $tree.Count
        PrivateBytes = [long]$bytes
        PrivateMiB = [math]::Round($bytes / 1MB, 3)
        CpuPercentOfOneCore = $cpuPercent
        ContextSwitchesPerSecond = $switchRate
    }
    $lastThreadTime, $lastFrequency = $threadTicks, $frequency
    $lastCpu, $lastTime, $lastMembers, $prior = $cpu, $ticks, $members, $switches
    if ($i + 1 -lt $Samples) { Start-Sleep -Seconds 1 }
}
$records
if ($State -eq "background" -and ($records | Measure-Object PrivateBytes -Maximum).Maximum -ge 20MB) {
    throw "The background process tree reached or exceeded 20 MiB of private working set."
}
