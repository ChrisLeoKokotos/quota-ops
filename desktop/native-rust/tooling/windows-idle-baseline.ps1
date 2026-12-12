param([Parameter(Mandatory)][string]$Application)

$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:CI -ne 'true' -or $env:GALLIUM_DRIVER -ne 'llvmpipe') {
    throw 'Only the disposable software-rendered Windows CI fixture is supported'
}
$stage = Join-Path $env:RUNNER_TEMP 'quotaops-native-gl-smoke'
$app = Get-Item -LiteralPath $Application
if ($app.Name -ne 'quotaops-native.exe' -or $app.Directory.FullName -ne $stage -or
    ($app.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Expected the isolated staged native executable'
}
$stdout = Join-Path $stage 'idle.stdout.txt'
$stderr = Join-Path $stage 'idle.stderr.txt'
if ((Test-Path -LiteralPath $stdout) -or (Test-Path -LiteralPath $stderr)) {
    throw 'Refusing to overwrite an existing baseline log'
}

function Has-Marker([string]$Path, [string]$Marker) {
    $stream = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
    try {
        $reader = [IO.StreamReader]::new($stream)
        try {
            return $reader.ReadToEnd().Contains($Marker)
        } finally {
            $reader.Dispose()
        }
    } finally {
        $stream.Dispose()
    }
}

$wall = [Diagnostics.Stopwatch]::StartNew()
$process = Start-Process -FilePath $app.FullName -WorkingDirectory $stage `
    -ArgumentList '--smoke-measure-idle' -PassThru -RedirectStandardOutput $stdout `
    -RedirectStandardError $stderr
try {
    $ready = $false
    while ($wall.Elapsed.TotalSeconds -lt 20) {
        if ($process.HasExited) { throw 'Synthetic window exited before the idle marker' }
        if (Has-Marker $stdout 'QuotaOps synthetic idle ready') {
            $ready = $true
            break
        }
        Start-Sleep -Milliseconds 50
    }
    if (-not $ready) { throw 'No synthetic idle marker in 20 seconds' }
    $readyMs = $wall.Elapsed.TotalMilliseconds
    # Leave shader compilation/start-up out of the deliberate steady-state window.
    Start-Sleep -Milliseconds 500
    $process.Refresh()
    $firstCpu = $process.TotalProcessorTime.TotalMilliseconds
    $idle = [Diagnostics.Stopwatch]::StartNew()
    $working = [Collections.Generic.List[long]]::new()
    $private = [Collections.Generic.List[long]]::new()
    while ($idle.Elapsed.TotalSeconds -lt 5) {
        $process.Refresh()
        if ($process.HasExited) { throw 'Synthetic window exited during sampling' }
        $working.Add($process.WorkingSet64)
        $private.Add($process.PrivateMemorySize64)
        Start-Sleep -Milliseconds 200
    }
    $process.Refresh()
    if ($process.HasExited) { throw 'Synthetic window exited before the final CPU read' }
    $cpu = $process.TotalProcessorTime.TotalMilliseconds - $firstCpu
    $elapsed = $idle.Elapsed.TotalMilliseconds
    if ($working.Count -lt 5 -or $cpu -lt 0 -or ($working | Measure-Object -Minimum).Minimum -le 0 -or
        ($private | Measure-Object -Minimum).Minimum -le 0) {
        throw 'Missing or invalid native process counters'
    }
    if (-not $process.WaitForExit(15000) -or $process.ExitCode -ne 0) {
        throw 'The benchmark fixture did not shut down cleanly'
    }
    if (-not (Has-Marker $stdout 'Native GUI smoke passed:')) {
        throw 'Baseline did not complete remaining GUI smoke steps'
    }
    $result = [ordered]@{
        scenario = 'CI native idle Capacity, 1 synthetic manual account, Windows llvmpipe; no Electron comparison'
        samples = $working.Count
        startup_marker_observed_ms = [math]::Round($readyMs)
        idle_sample_ms = [math]::Round($elapsed)
        idle_cpu_total_ms = [math]::Round($cpu, 2)
        idle_cpu_percent_of_one_core = [math]::Round(100 * $cpu / $elapsed, 3)
        peak_sampled_working_set_bytes = [long](($working | Measure-Object -Maximum).Maximum)
        peak_sampled_private_bytes = [long](($private | Measure-Object -Maximum).Maximum)
    }
    $result | ConvertTo-Json
    if ($env:GITHUB_STEP_SUMMARY) {
        Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Value "`n### Native Windows software-rendered idle baseline"
        foreach ($k in $result.Keys) {
            Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Value "- ${k}: $($result[$k])"
        }
    }
} finally {
    if (-not $process.HasExited) {
        $process.Kill()
        if (-not $process.WaitForExit(5000)) { throw 'Failed to stop the owned fixture' }
    }
    $process.Dispose()
}
