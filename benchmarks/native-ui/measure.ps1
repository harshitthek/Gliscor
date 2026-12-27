# Run only on the disposable Windows benchmark runner. No desktop input is sent.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or !$IsWindows) {
    throw 'Run the native UI trial workflow on a hosted Windows runner.'
}
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class TrialWindow {
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point point);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    public struct Rect { public int Left, Top, Right, Bottom; }
    public struct Point { public int X, Y; }
}
'@

function Get-TrialMemory($App) {
    $sample = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess = $($App.Id)"
    if (!$sample -or $sample.WorkingSetPrivate -le 0) { throw 'Missing private working set' }
    return [math]::Round($sample.WorkingSetPrivate / 1KB)
}

function Read-TrialSignal($App, $Expected) {
    $line = $App.StandardOutput.ReadLineAsync()
    while ($line.Wait(60000)) {
        $text = $line.Result
        if ($null -eq $text) { throw "Exited before $Expected" }
        if ($text.StartsWith('BENCH ')) {
            if ($text -notmatch $Expected) { throw "Unexpected signal $text" }
            return $text
        }
        $line = $App.StandardOutput.ReadLineAsync()
    }
    throw "Timed out waiting for $Expected"
}

function Save-TrialFrame($App, $File, $Lit) {
    $App.Refresh()
    $handle = $App.MainWindowHandle
    $rect = [TrialWindow+Rect]::new()
    if (!$handle -or ![TrialWindow]::GetClientRect($handle, [ref]$rect)) { return $false }
    if ($rect.Right -lt 850 -or $rect.Bottom -lt 550) { return $false }
    $bitmap = [Drawing.Bitmap]::new($rect.Right, $rect.Bottom)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        foreach ($method in 'client','screen') {
            if ($method -eq 'client') {
                $dc = $graphics.GetHdc()
                try { $ok = [TrialWindow]::PrintWindow($handle, $dc, 3) }
                finally { $graphics.ReleaseHdc($dc) }
                if (!$ok) { continue }
            } else {
                $origin = [TrialWindow+Point]::new()
                if ([TrialWindow]::GetForegroundWindow() -ne $handle -or
                    ![TrialWindow]::ClientToScreen($handle, [ref]$origin)) { continue }
                $graphics.CopyFromScreen($origin.X, $origin.Y, 0, 0, $bitmap.Size)
            }
            # Check both orange meters, the dark pad and its surrounding light panel.
            $valid = $true
            foreach ($x in 236,684) {
                $litCount = 0
                for ($row = 0; $row -lt 29; $row++) {
                    $p = $bitmap.GetPixel($x, (373 - 8 * $row))
                    if ($p.R -gt 205 -and $p.G -lt 160 -and $p.B -lt 110) { $litCount++ }
                }
                if ($litCount -ne $Lit) { $valid = $false }
            }
            if ($valid -and $bitmap.GetPixel(340,145).R -lt 80 -and $bitmap.GetPixel(65,120).R -gt 190) {
                $bitmap.Save($File, [Drawing.Imaging.ImageFormat]::Png)
                return $true
            }
        }
        return $false
    } finally {
        $graphics.Dispose()
        $bitmap.Dispose()
    }
}

function Invoke-TrialRound($Ui, $Round, $Exe, $Dir) {
    $app = [Diagnostics.Process]::new()
    $app.StartInfo.FileName = $Exe.FullName
    $app.StartInfo.UseShellExecute = $false
    $app.StartInfo.CreateNoWindow = $true
    $app.StartInfo.RedirectStandardOutput = $true
    $clock = [Diagnostics.Stopwatch]::StartNew()
    if (!$app.Start()) { throw "Could not start $Ui" }
    try {
        $null = Read-TrialSignal $app '^BENCH ready$'
        $ready = $clock.ElapsedMilliseconds
        $seen = $false
        do {
            $seen = Save-TrialFrame $app "$Dir/$Ui-$Round-before.png" 15
            if (!$seen) { Start-Sleep -Milliseconds 120 }
        } while (!$seen -and $clock.ElapsedMilliseconds - $ready -lt 3500)
        $visible = $clock.ElapsedMilliseconds
        $idle = Get-TrialMemory $app
        $app.Refresh()
        $cpu = $app.TotalProcessorTime.TotalMilliseconds
        $begin = $clock.ElapsedMilliseconds
        $null = Read-TrialSignal $app '^BENCH start$'
        $start = $clock.ElapsedMilliseconds
        $app.Refresh()
        $cpuStart = $app.TotalProcessorTime.TotalMilliseconds
        $active = Get-TrialMemory $app
        Start-Sleep -Seconds 4
        $mid = Get-TrialMemory $app
        $done = Read-TrialSignal $app '^BENCH done 682 \d+ \d+$'
        $elapsed = $clock.ElapsedMilliseconds - $start
        $app.Refresh()
        $cpuEnd = $app.TotalProcessorTime.TotalMilliseconds
        $fields = $done.Split(' ')
        Start-Sleep -Milliseconds 750
        $finished = Save-TrialFrame $app "$Dir/$Ui-$Round-after.png" 24
        Start-Sleep -Seconds 3
        $after = Get-TrialMemory $app
        if (!$seen -or !$finished) { throw "Could not verify meters before=$seen after=$finished" }
        if ($start - $begin -lt 1000 -or $elapsed -lt 5000) { throw 'Observer missed a phase' }
        [pscustomobject]@{
            UI = $Ui
            Round = $Round
            ExeBytes = $Exe.Length
            VerifiedWindowMs = $visible
            IdleKiB = $idle
            EarlyKiB = $active
            MidKiB = $mid
            AfterKiB = $after
            IdleCpuMsPerSecond = [math]::Round(($cpuStart - $cpu) * 1000 / ($start - $begin), 2)
            ReplayCpuMs = [math]::Round($cpuEnd - $cpuStart, 2)
            ReplayMs = $elapsed
            P50TickUs = $fields[3]
            P95TickUs = $fields[4]
        }
    } finally {
        if (!$app.HasExited) {
            $null = $app.CloseMainWindow()
            if (!$app.WaitForExit(4000)) { $app.Kill($true); $app.WaitForExit() }
        }
        $app.Dispose()
    }
}

$folder = (New-Item -ItemType Directory -Path trial-results -Force).FullName
Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion | Format-Table
$null = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess = $PID"
$names = @('gpui', 'slint', 'iced')
$failed = $false
foreach ($round in 0..2) {
    foreach ($offset in 0..2) {
        $ui = $names[($round + $offset) % 3]
        try {
            $exe = Get-Item "trials/trial-$ui/trial-$ui.exe"
            $row = Invoke-TrialRound $ui ($round + 1) $exe $folder
            $row | Export-Csv "$folder/samples.csv" -Append -NoTypeInformation
            Write-Host "TRIAL $($row | ConvertTo-Json -Compress)"
        } catch {
            Write-Warning "$ui round $($round + 1) failed: $_ at $($_.InvocationInfo.ScriptLineNumber)"
            $failed = $true
        }
    }
}
if ($failed) { throw 'Incomplete native UI comparison. See the individual round diagnostics.' }
