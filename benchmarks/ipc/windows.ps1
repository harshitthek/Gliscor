# Run from the repository root after the normal release build. Never start
# the production executable or replace its assets with benchmark code.
param([switch]$PrepareOnly)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
Set-Location -LiteralPath $root
$run = Join-Path $root ('build/ipc-' + [guid]::NewGuid().ToString('N'))
$project = Join-Path $run 'src-tauri'
$site = Join-Path $run 'dist'
New-Item -Type Directory -Path $project | Out-Null
foreach ($name in 'Cargo.toml','Cargo.lock','build.rs','src','icons') {
    Copy-Item -LiteralPath (Join-Path 'src-tauri' $name) -Destination $project -Recurse
}
$core = Join-Path $run 'crates/gliscor-core'
New-Item -ItemType Directory -Path $core | Out-Null
foreach ($name in 'Cargo.toml','src') {
    Copy-Item -LiteralPath (Join-Path 'crates/gliscor-core' $name) -Destination $core -Recurse
}
Get-ChildItem -LiteralPath "$PSScriptRoot/native" -File | Copy-Item -Destination "$project/src"
$config = Get-Content -LiteralPath src-tauri/tauri.conf.json -Raw | ConvertFrom-Json -AsHashtable
$config.identifier = 'dev.harshitthek.gliscor.ipcbench'
$config.productName = 'Gliscor IPC benchmark'
$config.app.windows[0].title = $config.productName
$config.build = @{frontendDist = '../dist'}
$config | ConvertTo-Json -Depth 16 | Set-Content "$project/tauri.conf.json" -Encoding utf8NoBOM
& ./node_modules/.bin/tsc.cmd --noEmit -p benchmarks/ipc/tsconfig.json
if ($LASTEXITCODE) { throw 'Type checking the benchmark failed' }
& ./node_modules/.bin/vite.cmd build benchmarks/ipc --outDir $site
if ($LASTEXITCODE) { throw 'Building the benchmark frontend failed' }
Write-Output "Isolated benchmark workspace $run"
if ($PrepareOnly) { return }

# The benchmark replaces desktop startup. Keep its dependency list separate too.
$benchmarkArgs = @(
    '--locked', '--manifest-path', "$project/Cargo.toml", '--no-default-features',
    '--features', 'webview,tauri/custom-protocol,windows/Win32_System_Threading'
)
$direct = & cargo tree @benchmarkArgs --color never --depth 1 --prefix none --edges normal
if ($LASTEXITCODE) { throw 'Could not check benchmark dependencies' }
if ($direct -match '^(auto-launch|tauri-plugin-single-instance) ') {
    throw 'Desktop startup dependencies leaked into the IPC benchmark'
}

# A separate target prevents Cargo from overwriting the portable app.
$timer = [Diagnostics.Stopwatch]::StartNew()
& cargo build --release @benchmarkArgs --target-dir "$run/target"
if ($LASTEXITCODE) { throw 'Benchmark build failed' }
$timer.Stop()
$exe = Get-Item -LiteralPath "$run/target/release/gliscor.exe"
$baseline = Get-Item -LiteralPath 'src-tauri/target/release/gliscor.exe'
$report = Join-Path $run 'samples.jsonl'
$computer = Get-CimInstance -ClassName Win32_ComputerSystem
$metadata = @{
    event = 'build'
    commit = (git rev-parse HEAD)
    hardware = "$($computer.Manufacturer) $($computer.Model)"
    windows = [Environment]::OSVersion.Version.ToString()
    power = (powercfg /getactivescheme | Out-String).Trim()
    release_bytes = $baseline.Length
    harness_bytes = $exe.Length
    harness_build_seconds = $timer.Elapsed.TotalSeconds
}
$metadata | ConvertTo-Json -Compress | Set-Content -LiteralPath $report -Encoding utf8NoBOM
$info = [Diagnostics.ProcessStartInfo]::new($exe.FullName)
$info.UseShellExecute = $false
$info.RedirectStandardOutput = $true
$info.StandardOutputEncoding = [Text.Encoding]::UTF8
$info.CreateNoWindow = $true
$info.WorkingDirectory = $run
$process = [Diagnostics.Process]::Start($info)
try {
    while ($true) {
        $read = $process.StandardOutput.ReadLineAsync()
        if (-not $read.Wait(60000)) { throw 'Benchmark stopped responding' }
        $line = $read.Result
        if ($null -eq $line) { break }
        if (-not $line.StartsWith('GLISCOR_BENCH ')) { continue }
        $row = $line.Substring('GLISCOR_BENCH '.Length) | ConvertFrom-Json -AsHashtable
        $row | ConvertTo-Json -Depth 10 -Compress | Add-Content -LiteralPath $report -Encoding utf8NoBOM
        if ($row.event -eq 'error') { throw $row.error }
    }
    if (-not $process.WaitForExit(10000) -or $process.ExitCode -ne 0) { throw 'Benchmark failed' }
} finally {
    if (-not $process.HasExited) { $process.Kill() }
    $process.Dispose()
}
python -B benchmarks/ipc/report.py $report
if ($LASTEXITCODE) { throw 'Incomplete benchmark results' }
Write-Output "Results $report"
if ($env:GITHUB_OUTPUT) { "ipc_results=$run" | Add-Content -LiteralPath $env:GITHUB_OUTPUT }
