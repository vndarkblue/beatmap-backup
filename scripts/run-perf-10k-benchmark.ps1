# Reproducible 10,000-beatmap performance benchmark runner (B6-03).
# Compiles the Rust test binary via `cargo test --no-run --message-format=json` and monitors
# the compiled test executable directly so PeakWorkingSet64 measures the test binary itself.

[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot

try {
    Write-Host '[PERF-10K] Compiling perf_10k_beatmaps_benchmark...'
    $cargoLines = & cargo test --no-run --package beatmap-backup-tauri --test perf_10k_beatmaps_benchmark --message-format=json
    if ($LASTEXITCODE -ne 0) {
        throw "cargo test --no-run failed with exit code $LASTEXITCODE"
    }

    $exePath = $null
    foreach ($line in $cargoLines) {
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        $trimmed = $line.Trim()
        if (-not $trimmed.StartsWith('{')) { continue }
        try {
            $obj = $trimmed | ConvertFrom-Json
            if ($obj.PSObject.Properties['reason'] -and $obj.reason -eq 'compiler-artifact' -and
                $obj.PSObject.Properties['target'] -and $obj.target.name -eq 'perf_10k_beatmaps_benchmark' -and
                $obj.PSObject.Properties['executable'] -and -not [string]::IsNullOrWhiteSpace($obj.executable)) {
                $exePath = [string]$obj.executable
            }
        } catch {
            # Ignore non-JSON diagnostic lines
        }
    }

    if ([string]::IsNullOrWhiteSpace($exePath) -or -not (Test-Path -LiteralPath $exePath)) {
        throw "Could not locate compiled perf_10k_beatmaps_benchmark executable from cargo JSON output."
    }

    Write-Host "[PERF-10K] Executing binary: $exePath"

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exePath
    $psi.Arguments = '--nocapture'
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true

    $proc = [System.Diagnostics.Process]::Start($psi)
    if ($null -eq $proc) {
        throw "Failed to start benchmark executable: $exePath"
    }

    try {
        $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
        $stderrTask = $proc.StandardError.ReadToEndAsync()

        [int64]$peakWorkingSetBytes = 0
        $wallClock = [System.Diagnostics.Stopwatch]::StartNew()

        while (-not $proc.HasExited) {
            try {
                $proc.Refresh()
                if ($proc.PeakWorkingSet64 -gt $peakWorkingSetBytes) {
                    $peakWorkingSetBytes = $proc.PeakWorkingSet64
                }
            } catch {
                # Process may have just exited
            }
            Start-Sleep -Milliseconds 10
        }

        $proc.WaitForExit()
        $wallClock.Stop()
        try {
            $proc.Refresh()
            if ($proc.PeakWorkingSet64 -gt $peakWorkingSetBytes) {
                $peakWorkingSetBytes = $proc.PeakWorkingSet64
            }
        } catch {
            # Ignore if handle no longer exposes working set
        }

        $exitCode = $proc.ExitCode
        $stdoutText = $stdoutTask.GetAwaiter().GetResult()
        $stderrText = $stderrTask.GetAwaiter().GetResult()

        if (-not [string]::IsNullOrWhiteSpace($stdoutText)) {
            Write-Host $stdoutText.TrimEnd()
        }
        if (-not [string]::IsNullOrWhiteSpace($stderrText)) {
            Write-Host $stderrText.TrimEnd()
        }

        $peakMb = [Math]::Round($peakWorkingSetBytes / 1MB, 2)
        $wallMs = [Math]::Round($wallClock.Elapsed.TotalMilliseconds, 2)
        Write-Host "[PERF-10K] peak_working_set_bytes=$peakWorkingSetBytes peak_working_set_mb=$peakMb wall_clock_ms=$wallMs"

        if ($exitCode -ne 0) {
            throw "Benchmark executable exited with code $exitCode"
        }
    } finally {
        $proc.Dispose()
    }
} finally {
    Pop-Location
}
