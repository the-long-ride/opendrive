[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$TargetPath,
    [switch]$CheckOnly
)

$ErrorActionPreference = 'Stop'

function Get-InstalledProcesses {
    param([string]$NormalizedTargetPath)

    foreach ($candidate in (Get-Process -Name 'opendrive' -ErrorAction SilentlyContinue)) {
        try {
            $executablePath = $candidate.Path
            if ($candidate.HasExited) { continue }
        }
        catch {
            continue
        }

        if ($executablePath -and [string]::Equals(
            [System.IO.Path]::GetFullPath($executablePath),
            $NormalizedTargetPath,
            [System.StringComparison]::OrdinalIgnoreCase
        )) {
            $candidate
        }
    }
}

try {
    $normalizedTargetPath = [System.IO.Path]::GetFullPath($TargetPath)
    $matchingProcesses = @(Get-InstalledProcesses -NormalizedTargetPath $normalizedTargetPath)
    if ($CheckOnly) {
        if ($matchingProcesses.Count -gt 0) { exit 2 }
        exit 0
    }

    foreach ($process in $matchingProcesses) {
        try {
            # Hold a handle to the matched instance through the shutdown wait.
            $null = $process.Handle
            $null = $process.CloseMainWindow()
        }
        catch {
            if (-not $process.HasExited) { throw }
        }
    }
    $grace = [Diagnostics.Stopwatch]::StartNew()
    while ($grace.ElapsedMilliseconds -lt 2000 -and
        ($matchingProcesses | Where-Object { -not $_.HasExited })) {
        Start-Sleep -Milliseconds 100
    }
    foreach ($process in $matchingProcesses) {
        try {
            if (-not $process.HasExited) { $process.Kill() }
        }
        catch {
            if (-not $process.HasExited) { throw }
        }
    }
    $release = [Diagnostics.Stopwatch]::StartNew()
    while ($release.ElapsedMilliseconds -lt 1000 -and
        ($matchingProcesses | Where-Object { -not $_.HasExited })) {
        Start-Sleep -Milliseconds 50
    }

    if (@(Get-InstalledProcesses -NormalizedTargetPath $normalizedTargetPath).Count -gt 0) {
        throw "OpenDrive is still running from $normalizedTargetPath."
    }

    exit 0
}
catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
