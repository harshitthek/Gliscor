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

function Test-TrialMeters($Bitmap, $Lit) {
    # Use the same integer scaling as scene.rs for client-space check points.
    foreach ($x in 236,684) {
        $litCount = 0
        for ($row = 0; $row -lt 29; $row++) {
            $px = [math]::Floor(($x * $Bitmap.Width + 460) / 920)
            $py = [math]::Floor(((373 - 8 * $row) * $Bitmap.Height + 315) / 630)
            $p = $Bitmap.GetPixel($px, $py)
            if ($p.R -gt 205 -and $p.G -lt 160 -and $p.B -lt 110) { $litCount++ }
        }
        if ($litCount -ne $Lit) { return $false }
    }
    $pad = $Bitmap.GetPixel([int]($Bitmap.Width * 0.31), [int]($Bitmap.Height * 0.2))
    $corner = $Bitmap.GetPixel(($Bitmap.Width - 5), ($Bitmap.Height - 5))
    return $pad.R -lt 80 -and $corner.R -ge 215 -and $corner.R -le 248
}

function Save-TrialFrame($App, $File, $Lit, $Width, $Height) {
    $App.Refresh()
    $handle = $App.MainWindowHandle
    $rect = [TrialWindow+Rect]::new()
    if (!$handle -or ![TrialWindow]::GetClientRect($handle, [ref]$rect)) { return $false }
    if ($rect.Right -ne $Width -or $rect.Bottom -ne $Height) { return $false }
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
            if (Test-TrialMeters $bitmap $Lit) {
                $bitmap.Save($File, [Drawing.Imaging.ImageFormat]::Png)
                return $true
            }
            if ($method -eq 'client') {
                $bitmap.Save("$File.rejected.png", [Drawing.Imaging.ImageFormat]::Png)
            }
        }
        return $false
    } finally {
        $graphics.Dispose()
        $bitmap.Dispose()
    }
}

function Wait-TrialFrame($App, $File, $Lit, $Width, $Height) {
    $wait = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (Save-TrialFrame $App $File $Lit $Width $Height) { return }
        if ($App.HasExited) { throw "Exited waiting for $Lit segments" }
        Start-Sleep -Milliseconds 100
    } while ($wait.ElapsedMilliseconds -lt 3500)
    throw "Could not verify $Lit segments on ${Width}x$Height"
}

function Invoke-TrialRound($Ui, $Case, $Round, $Exe, $Dir) {
    $app = [Diagnostics.Process]::new()
    $app.StartInfo.FileName = $Exe.FullName
    $app.StartInfo.ArgumentList.Add($Case)
    $app.StartInfo.UseShellExecute = $false
    $app.StartInfo.CreateNoWindow = $true
    $app.StartInfo.RedirectStandardOutput = $true
    $app.StartInfo.RedirectStandardInput = $true
    if ($Ui -eq 'iced-software') { $app.StartInfo.Environment['ICED_BACKEND'] = 'tiny-skia' }
    if ($Ui -eq 'iced-wgpu') { $app.StartInfo.Environment['ICED_BACKEND'] = 'wgpu' }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    if (!$app.Start()) { throw "Could not start $Ui" }
    try {
        $expected = switch ($Case) {
            'meters'  { '920 630 62 48' }
            'compact' { '640 490 186 16' }
            'large'   { '1000 680 186 16' }
            'rapid'   { '920 630 434 8' }
            default   { '920 630 186 16' }
        }
        $signal = Read-TrialSignal $app "^BENCH ready $expected$"
        $width, $height, $count, $step = [int[]]$signal.Split(' ')[2..5]
        $prefix = "$Dir/$Case-$Ui-$Round"
        Wait-TrialFrame $app "$prefix-before.png" 15 $width $height
        $visible = $clock.ElapsedMilliseconds
        $idle = Get-TrialMemory $app
        $app.Refresh()
        $cpu = $app.TotalProcessorTime.TotalMilliseconds
        $begin = $clock.ElapsedMilliseconds
        Start-Sleep -Milliseconds 1800
        $app.Refresh()
        $cpuStart = $app.TotalProcessorTime.TotalMilliseconds
        $wait = $clock.ElapsedMilliseconds - $begin
        $app.StandardInput.WriteLine("start")
        $null = Read-TrialSignal $app '^BENCH start$'
        $start = $clock.ElapsedMilliseconds
        $active = Get-TrialMemory $app
        $half = [int](($count - 1) * $step / 2)
        $remaining = $half - ($clock.ElapsedMilliseconds - $start)
        if ($remaining -gt 0) { Start-Sleep -Milliseconds $remaining }
        $mid = Get-TrialMemory $app
        $done = Read-TrialSignal $app "^BENCH done $count \d+ \d+ \d+$"
        $elapsed = $clock.ElapsedMilliseconds - $start
        $app.Refresh()
        $cpuEnd = $app.TotalProcessorTime.TotalMilliseconds
        $fields = $done.Split(' ')
        Start-Sleep -Milliseconds 150
        Wait-TrialFrame $app "$prefix-after.png" 24 $width $height
        $confirmed = $clock.ElapsedMilliseconds - $start
        $app.Refresh()
        $cpuConfirmed = $app.TotalProcessorTime.TotalMilliseconds
        Start-Sleep -Milliseconds 1100
        $after = Get-TrialMemory $app
        if ($elapsed -lt ($count - 1) * $step - 100) { throw 'Observer missed a phase' }
        [pscustomobject]@{
            UI = $Ui
            Scenario = $Case
            Round = $Round
            Width = $width
            Height = $height
            ExeBytes = $Exe.Length
            VerifiedWindowMs = $visible
            IdleKiB = $idle
            EarlyKiB = $active
            MidKiB = $mid
            AfterKiB = $after
            IdleCpuMsPerSecond = [math]::Round(($cpuStart - $cpu) * 1000 / $wait, 2)
            ReplayCpuMs = [math]::Round($cpuEnd - $cpuStart, 2)
            ConfirmedCpuMs = [math]::Round($cpuConfirmed - $cpuStart, 2)
            ReplayMs = $elapsed
            ConfirmedMs = $confirmed
            Ticks = $count
            TargetMs = $step
            P50TickUs = $fields[3]
            P95TickUs = $fields[4]
            P95LateUs = $fields[5]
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
$names = @('gpui', 'slint', 'iced-wgpu', 'iced-software')
$cases = @('preview', 'meters', 'compact', 'large', 'settings', 'dense', 'rapid')
$failed = $false
foreach ($round in 0..3) {
    foreach ($i in 0..6) {
        $case = $cases[($i + 2 * $round) % $cases.Count]
        foreach ($offset in 0..3) {
            $ui = $names[($round + $offset) % 4]
            $binary = $ui.Split('-')[0]
            try {
                $exe = Get-Item "trials/trial-$binary/trial-$binary.exe"
                $row = Invoke-TrialRound $ui $case ($round + 1) $exe $folder
                $row | Export-Csv "$folder/samples.csv" -Append -NoTypeInformation
                Write-Host "TRIAL $($row | ConvertTo-Json -Compress)"
            } catch {
                Write-Warning "$ui $case round $($round + 1) failed: $_ at $($_.InvocationInfo.ScriptLineNumber)"
                $failed = $true
            }
        }
    }
}
if ($failed) { throw 'Incomplete native UI comparison. See the individual round diagnostics.' }
