<#!
.SYNOPSIS
Measures only the preview stress executable and its descendant sidecars.
.DESCRIPTION
Builds the ignored dual-1080p60 integration test, runs it directly, and samples
its process tree during FC_STUDIO_STRESS_BEGIN/END markers. CPU is normalized
to total logical CPU capacity (Task Manager's 0-100% convention). Private bytes
are summed across the owned process tree; this is neither GPU memory nor a
long-duration leak proof. Startup and the first two playback seconds are
excluded from the reported steady-playback statistics.
#>
[CmdletBinding()]
param(
    [ValidateRange(5, 3600)]
    [int] $Seconds = 15,
    [ValidateRange(100, 5000)]
    [int] $SampleMilliseconds = 500
)

$ErrorActionPreference = 'Stop'
$repository = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$outputDirectory = Join-Path $repository ('.tools/benchmarks/media-decoder-' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
$null = New-Item -ItemType Directory -Path $outputDirectory -Force
$stdoutPath = Join-Path $outputDirectory 'stdout.log'
$stderrPath = Join-Path $outputDirectory 'stderr.log'
$previousDuration = [Environment]::GetEnvironmentVariable('FC_STUDIO_STRESS_SECONDS')
$testProcess = $null

function Get-OwnedProcesses([int] $RootProcessId) {
    $result = [System.Collections.Generic.List[object]]::new()
    $queue = [System.Collections.Generic.Queue[int]]::new()
    $queue.Enqueue($RootProcessId)
    $visited = @{}
    while ($queue.Count -gt 0) {
        $ownedId = $queue.Dequeue()
        if ($visited.ContainsKey($ownedId)) { continue }
        $visited[$ownedId] = $true
        $ownedProcess = Get-Process -Id $ownedId -ErrorAction SilentlyContinue
        if ($null -eq $ownedProcess) { continue }
        $result.Add($ownedProcess)
        $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $ownedId" -Property ProcessId, ParentProcessId -ErrorAction Stop)
        foreach ($child in $children) {
            $queue.Enqueue([int] $child.ProcessId)
        }
    }
    return $result.ToArray()
}

function Get-Median([double[]] $Values) {
    $sorted = @($Values | Sort-Object)
    if ($sorted.Count -eq 0) { return 0.0 }
    $middle = [int] [Math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { return $sorted[$middle] }
    return ($sorted[$middle - 1] + $sorted[$middle]) / 2.0
}

Push-Location $repository
try {
    $buildLines = @(& cargo test -p media-decoder --test preview_stress --no-run --message-format=json)
    if ($LASTEXITCODE -ne 0) { throw 'Building preview stress test failed.' }
    $artifact = $buildLines | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'preview_stress' -and $_.executable } |
        Select-Object -Last 1
    if ($null -eq $artifact) { throw 'Cargo did not report the preview stress executable.' }

    [Environment]::SetEnvironmentVariable('FC_STUDIO_STRESS_SECONDS', $Seconds.ToString())
    $testProcess = Start-Process -FilePath $artifact.executable -ArgumentList '--ignored', '--nocapture', '--test-threads=1' `
        -WorkingDirectory $repository -WindowStyle Hidden -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
    $logicalProcessors = [Environment]::ProcessorCount
    $samples = [System.Collections.Generic.List[object]]::new()
    $previousCpu = @{}
    $playbackStarted = $null
    $lastSampleTime = $null
    $stopwatch = [System.Diagnostics.Stopwatch]::StartNew()
    while (-not $testProcess.HasExited) {
        if ($stopwatch.Elapsed.TotalSeconds -gt ($Seconds + 90)) { throw 'Stress test exceeded its timeout.' }
        $diagnostics = if (Test-Path -LiteralPath $stderrPath) { [System.IO.File]::ReadAllText($stderrPath) } else { '' }
        if ($null -eq $playbackStarted -and $diagnostics.Contains('FC_STUDIO_STRESS_BEGIN')) {
            $playbackStarted = [System.Diagnostics.Stopwatch]::StartNew()
        }
        if ($null -ne $playbackStarted -and -not $diagnostics.Contains('FC_STUDIO_STRESS_END')) {
            $sampleTime = $playbackStarted.Elapsed.TotalSeconds
            $processes = @(Get-OwnedProcesses -RootProcessId $testProcess.Id)
            $cpuDelta = 0.0
            $privateBytes = 0L
            $workingBytes = 0L
            foreach ($owned in $processes) {
                try {
                    $owned.Refresh()
                    $key = $owned.Id.ToString() + ':' + $owned.StartTime.Ticks.ToString()
                    $cpuSeconds = $owned.TotalProcessorTime.TotalSeconds
                    if ($previousCpu.ContainsKey($key)) {
                        $cpuDelta += [Math]::Max(0.0, $cpuSeconds - $previousCpu[$key])
                    }
                    $previousCpu[$key] = $cpuSeconds
                    $privateBytes += $owned.PrivateMemorySize64
                    $workingBytes += $owned.WorkingSet64
                } catch [System.InvalidOperationException] {
                    # A sidecar can finish between enumeration and sampling.
                }
            }
            if ($null -ne $lastSampleTime -and $sampleTime -gt $lastSampleTime) {
                $samples.Add([pscustomobject]@{
                    Seconds = [Math]::Round($sampleTime, 3)
                    CpuPercent = [Math]::Round(100.0 * $cpuDelta / ($sampleTime - $lastSampleTime) / $logicalProcessors, 3)
                    PrivateMiB = [Math]::Round($privateBytes / 1MB, 3)
                    WorkingSetMiB = [Math]::Round($workingBytes / 1MB, 3)
                    OwnedProcesses = $processes.Count
                })
            }
            $lastSampleTime = $sampleTime
        }
        Start-Sleep -Milliseconds $SampleMilliseconds
        $testProcess.Refresh()
    }
    $testProcess.WaitForExit()
    $samples | Export-Csv -LiteralPath (Join-Path $outputDirectory 'samples.csv') -NoTypeInformation
    $steady = @($samples | Where-Object { $_.Seconds -ge 2.0 })
    if ($steady.Count -lt 3) { throw 'Not enough playback samples were collected.' }
    $firstTime = $steady[0].Seconds
    $lastTime = $steady[-1].Seconds
    $firstWindow = @($steady | Where-Object { $_.Seconds -le ($firstTime + 3) })
    $lastWindow = @($steady | Where-Object { $_.Seconds -ge ($lastTime - 3) })
    $initialMiB = Get-Median @($firstWindow.PrivateMiB)
    $finalMiB = Get-Median @($lastWindow.PrivateMiB)
    $summary = [pscustomobject]@{
        TestExitCode = $testProcess.ExitCode
        Profile = 'debug'
        RequestedSeconds = $Seconds
        LogicalProcessors = $logicalProcessors
        SamplesAfterTwoSecondWarmup = $steady.Count
        CpuMeanPercent = [Math]::Round(($steady | Measure-Object CpuPercent -Average).Average, 3)
        CpuMaximumPercent = [Math]::Round(($steady | Measure-Object CpuPercent -Maximum).Maximum, 3)
        PrivateMinimumMiB = ($steady | Measure-Object PrivateMiB -Minimum).Minimum
        PrivateMaximumMiB = ($steady | Measure-Object PrivateMiB -Maximum).Maximum
        PrivateFirstWindowMedianMiB = [Math]::Round($initialMiB, 3)
        PrivateLastWindowMedianMiB = [Math]::Round($finalMiB, 3)
        PrivateWindowDeltaMiB = [Math]::Round($finalMiB - $initialMiB, 3)
        Measurement = 'Owned test executable plus descendants; CPU normalized to all logical processors; GPU memory excluded; short observation cannot prove absence of long-term leaks.'
        OutputDirectory = $outputDirectory
    }
    $summary | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $outputDirectory 'summary.json') -Encoding utf8
    $summary | Format-List
    Get-Content -LiteralPath $stderrPath
    if ($testProcess.ExitCode -ne 0) { throw "Preview stress test failed; inspect $outputDirectory" }
} finally {
    if ($null -ne $testProcess -and -not $testProcess.HasExited) {
        try {
            foreach ($owned in @(Get-OwnedProcesses -RootProcessId $testProcess.Id)) {
                Stop-Process -Id $owned.Id -ErrorAction SilentlyContinue
            }
        } finally {
            Stop-Process -Id $testProcess.Id -ErrorAction SilentlyContinue
        }
    }
    [Environment]::SetEnvironmentVariable('FC_STUDIO_STRESS_SECONDS', $previousDuration)
    Pop-Location
}
