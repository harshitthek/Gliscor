# Run the release executable with an isolated instance name and in-memory settings.
[CmdletBinding()]
param([string]$Executable = (Join-Path $PSScriptRoot "target/release/gliscor-slint.exe"))

$ErrorActionPreference = "Stop"
$exe = (Get-Item -LiteralPath $Executable).FullName
$work = New-Item -ItemType Directory -Path (Join-Path $env:TEMP "gliscor-preview-$([guid]::NewGuid())")
$log = Join-Path $work.FullName "background-profile.csv"

function Start-GliscorCheck([string]$Target) {
    $info = [Diagnostics.ProcessStartInfo]::new($exe)
    $info.WorkingDirectory = $work.FullName
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.ArgumentList.Add("--verify-background")
    $info.ArgumentList.Add($Target)
    [Diagnostics.Process]::Start($info)
}

function Close-GliscorCheck([Diagnostics.Process]$Process) {
    try {
        if (!$Process.HasExited) {
            $Process.Kill($true)
            $Process.WaitForExit()
        }
    } finally {
        $Process.Dispose()
    }
}

$primary = Start-GliscorCheck "--profile-tree"
try {
    foreach ($cycle in 1, 3, 5) {
        # Even cycles keep testing the tray toggle. Odd cycles wait for the second launch.
        $ready = "^$cycle,background,[1-9][0-9]*$"
        $clock = [Diagnostics.Stopwatch]::StartNew()
        while (!(Test-Path -LiteralPath $log) -or (Get-Content -LiteralPath $log -Tail 1) -notmatch $ready) {
            if ($primary.HasExited -or $clock.Elapsed.TotalSeconds -ge 30) {
                throw "Preview did not reach hidden cycle $cycle."
            }
            Start-Sleep -Milliseconds 100
        }
        $samples = @(& "$PSScriptRoot/profile-background.ps1" -RootId $primary.Id -State background -Samples 2)
        if ($samples.Count -ne 2 -or $primary.HasExited -or (Get-Content -LiteralPath $log -Tail 1) -notmatch $ready) {
            throw "Preview did not stay hidden for both tree samples in cycle $cycle."
        }
        $samples | ConvertTo-Csv -NoTypeInformation
        $second = Start-GliscorCheck $primary.Id
        try {
            if (!$second.WaitForExit(10000) -or $second.ExitCode -ne 0) {
                throw "Second launch failed to activate the original Preview process."
            }
        } finally {
            Close-GliscorCheck $second
        }
    }
    if (!$primary.WaitForExit(15000) -or $primary.ExitCode -ne 0) {
        throw "Preview did not complete five restore cycles."
    }
    Get-Content -LiteralPath $log
} catch {
    $failure = Join-Path $work.FullName "verification-error.txt"
    if (Test-Path -LiteralPath $failure) { Get-Content -LiteralPath $failure | Out-Host }
    throw
} finally {
    Close-GliscorCheck $primary
}
