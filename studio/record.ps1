#!/usr/bin/env pwsh
#Requires -Version 7.0
<#
.SYNOPSIS
    Records reproducible VHS visual documentation demos and Remotion showcase captures for `kerm-chat` and `kerm-meet`.

.DESCRIPTION
    Builds the required binaries (unless -SkipBuild is passed), then starts
    fresh deterministic loopback mock servers (`kerm-chat-mock` and/or
    `kerm-meet-mock`), creates isolated temp config directories, runs `vhs` to
    render outputs under `studio/out/` and/or `studio/remotion/public/captures/`,
    and tears down servers, temp directories, and environment variables cleanly.

.PARAMETER Target
    Preset tape group to record when `-Tape` is omitted:
    - `docs` (default): `studio/tapes/chat/[0-9]*.tape` visual documentation demos.
    - `video`: Remotion showcase captures (`studio/tapes/showcase/chat.tape` + concurrent split-screen `meet-{alex,alice}.tape`).
    - `all`: both `docs` and `video` tapes.

.PARAMETER Tape
    Optional tape filter (e.g. `01-navigation`, `chat`, `meet-split`, `meet-alex`, or a path).
    Overrides `-Target` when specified.

.PARAMETER SkipBuild
    Skip `cargo build` and reuse existing debug binaries.

.PARAMETER KeepConfig
    Preserve each tape's temporary config directory after recording (for debugging).
#>
[CmdletBinding()]
param(
    [Parameter()]
    [ValidateSet('docs', 'video', 'all')]
    [string]$Target = 'docs',

    [Parameter()]
    [string]$Tape,

    [Parameter()]
    [switch]$SkipBuild,

    [Parameter()]
    [switch]$KeepConfig
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Assert-ToolAvailable {
    param([Parameter(Mandatory)][string]$Name)
    if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) {
        throw "Required tool '$Name' was not found in PATH. Install vhs, ttyd, and ffmpeg and ensure they are on PATH."
    }
}

function Stop-ProcessTree {
    param(
        [System.Diagnostics.Process]$Process,
        [string]$Label = 'process'
    )
    if ($null -eq $Process) {
        return
    }
    try {
        if (-not $Process.HasExited) {
            $Process.Kill($true)
            $Process.WaitForExit(5000) | Out-Null
        }
    }
    catch {
        Write-Warning "Failed to terminate $Label cleanly: $_"
    }
    finally {
        $Process.Dispose()
    }
}

function Start-DemoServer {
    param(
        [Parameter(Mandatory)][string]$BinaryPath,
        [Parameter(Mandatory)][string]$Label,
        [Parameter(Mandatory)][string[]]$ExpectedKeys,
        [string[]]$Arguments = @()
    )

    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $BinaryPath
    foreach ($arg in $Arguments) {
        $psi.ArgumentList.Add($arg)
    }
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true

    $proc = [System.Diagnostics.Process]::new()
    $proc.StartInfo = $psi
    if (-not $proc.Start()) {
        $proc.Dispose()
        throw "Failed to start $Label at '$BinaryPath'."
    }

    try {
        # Drain stderr asynchronously so the server never blocks on a full pipe buffer.
        $stderrTask = $proc.StandardError.ReadToEndAsync()

        $pattern = '^(' + (($ExpectedKeys | ForEach-Object { [regex]::Escape($_) }) -join '|') + ')=(.+)$'
        $vars = @{}
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        while ($vars.Count -lt $ExpectedKeys.Count) {
            $remainingMs = [int]($deadline - [DateTime]::UtcNow).TotalMilliseconds
            if ($remainingMs -le 0) {
                throw "Timed out waiting for $Label endpoints on stdout."
            }

            $readTask = $proc.StandardOutput.ReadLineAsync()
            if (-not $readTask.Wait($remainingMs)) {
                throw "Timed out reading endpoint line from $Label."
            }

            $line = $readTask.Result
            if ($null -eq $line) {
                $proc.WaitForExit(1000) | Out-Null
                $exitCode = if ($proc.HasExited) { $proc.ExitCode } else { 'unknown' }
                $errText = if ($stderrTask.Wait(1000)) { $stderrTask.Result } else { '' }
                throw "$Label exited prematurely (code $exitCode): $errText"
            }

            if ($line -match $pattern) {
                $vars[$Matches[1]] = $Matches[2].Trim()
            }
        }

        return [PSCustomObject]@{
            Process = $proc
            Env     = $vars
            Label   = $Label
        }
    }
    catch {
        Stop-ProcessTree -Process $proc -Label $Label
        throw
    }
}

function Start-VhsProcess {
    param(
        [Parameter(Mandatory)][string]$VhsPath,
        [Parameter(Mandatory)][string]$RepoRoot,
        [Parameter(Mandatory)][string]$RelTape,
        [Parameter(Mandatory)][hashtable]$EnvOverrides,
        [string[]]$ScrubKeys = @()
    )

    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $VhsPath
    $psi.ArgumentList.Add($RelTape)
    $psi.WorkingDirectory = $RepoRoot
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true

    foreach ($key in $ScrubKeys) {
        [void]$psi.Environment.Remove($key)
    }
    foreach ($entry in $EnvOverrides.GetEnumerator()) {
        $psi.Environment[$entry.Key] = [string]$entry.Value
    }

    $proc = [System.Diagnostics.Process]::new()
    $proc.StartInfo = $psi
    if (-not $proc.Start()) {
        $proc.Dispose()
        throw "Failed to launch vhs for '$RelTape'."
    }

    return [PSCustomObject]@{
        Process = $proc
        RelTape = $RelTape
        StdOut  = $proc.StandardOutput.ReadToEndAsync()
        StdErr  = $proc.StandardError.ReadToEndAsync()
    }
}

function Resolve-RecordingPlan {
    param(
        [Parameter(Mandatory)][string]$ChatTapesDir,
        [Parameter(Mandatory)][string]$ShowcaseTapesDir,
        [Parameter(Mandatory)][string]$Target,
        [string]$Filter
    )

    $chatShowcaseTape = Join-Path $ShowcaseTapesDir 'chat.tape'
    $alexTape = Join-Path $ShowcaseTapesDir 'meet-alex.tape'
    $aliceTape = Join-Path $ShowcaseTapesDir 'meet-alice.tape'
    $hasSplitPair = (Test-Path -LiteralPath $alexTape -PathType Leaf) -and (Test-Path -LiteralPath $aliceTape -PathType Leaf)

    if ([string]::IsNullOrWhiteSpace($Filter)) {
        $chatTapes = @(Get-ChildItem -Path $ChatTapesDir -Filter '*.tape' | Sort-Object Name)
        $plan = [System.Collections.Generic.List[object]]::new()

        if ($Target -eq 'docs' -or $Target -eq 'all') {
            foreach ($file in ($chatTapes | Where-Object { $_.Name -match '^[0-9]' })) {
                $plan.Add([PSCustomObject]@{ Kind = 'chat-docs'; Files = @($file) })
            }
        }
        if ($Target -eq 'video' -or $Target -eq 'all') {
            if (Test-Path -LiteralPath $chatShowcaseTape -PathType Leaf) {
                $plan.Add([PSCustomObject]@{ Kind = 'chat-showcase'; Files = @((Get-Item -LiteralPath $chatShowcaseTape)) })
            }
            if ($hasSplitPair) {
                $plan.Add([PSCustomObject]@{
                    Kind  = 'meet-split'
                    Files = @((Get-Item -LiteralPath $alexTape), (Get-Item -LiteralPath $aliceTape))
                })
            }
        }

        if ($plan.Count -eq 0) {
            throw "No tapes matched target '$Target'."
        }
        return ,$plan.ToArray()
    }

    if ($Filter -in @('meet', 'meet-split') -and $hasSplitPair) {
        return @([PSCustomObject]@{
            Kind  = 'meet-split'
            Files = @((Get-Item -LiteralPath $alexTape), (Get-Item -LiteralPath $aliceTape))
        })
    }

    $candidates = @(
        $Filter,
        (Join-Path $ChatTapesDir $Filter),
        (Join-Path $ChatTapesDir "$Filter.tape"),
        (Join-Path $ShowcaseTapesDir $Filter),
        (Join-Path $ShowcaseTapesDir "$Filter.tape")
    )
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            $item = Get-Item -LiteralPath $candidate
            $kind = if ($item.DirectoryName -eq $ShowcaseTapesDir) {
                if ($item.Name -eq 'chat.tape') { 'chat-showcase' } else { 'meet-single' }
            }
            else {
                'chat-docs'
            }
            return @([PSCustomObject]@{ Kind = $kind; Files = @($item) })
        }
    }

    throw "Tape '$Filter' not found in '$ChatTapesDir' or '$ShowcaseTapesDir'."
}

foreach ($tool in @('vhs', 'ttyd', 'ffmpeg')) {
    Assert-ToolAvailable -Name $tool
}

$vhsPath = (Get-Command 'vhs').Source
$studioDir = $PSScriptRoot
$repoRoot = (Resolve-Path (Join-Path $studioDir '..')).Path
$chatTapesDir = Join-Path $studioDir 'tapes' 'chat'
$showcaseTapesDir = Join-Path $studioDir 'tapes' 'showcase'
$portraitsDir = Join-Path $studioDir 'assets' 'portraits'
$outDir = Join-Path $studioDir 'out'
$videoCapturesDir = Join-Path $studioDir 'remotion' 'public' 'captures'

$plan = Resolve-RecordingPlan -ChatTapesDir $chatTapesDir -ShowcaseTapesDir $showcaseTapesDir -Target $Target -Filter $Tape

$needsChat = @($plan | Where-Object { $_.Kind -in @('chat-docs', 'chat-showcase') }).Count -gt 0
$needsMeet = @($plan | Where-Object { $_.Kind -in @('chat-showcase', 'meet-split', 'meet-single') }).Count -gt 0
$hasDocsTapes = @($plan | Where-Object { $_.Kind -eq 'chat-docs' }).Count -gt 0
$hasVideoTapes = @($plan | Where-Object { $_.Kind -in @('chat-showcase', 'meet-split', 'meet-single') }).Count -gt 0

if ($hasDocsTapes) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}
if ($hasVideoTapes) {
    New-Item -ItemType Directory -Path $videoCapturesDir -Force | Out-Null
}

Push-Location $repoRoot
try {
    if (-not $SkipBuild) {
        $buildArgs = [System.Collections.Generic.List[string]]::new()
        $buildArgs.Add('build')
        if ($needsChat) {
            $buildArgs.AddRange([string[]]@('-p', 'kerm-chat', '-p', 'kerm-chat-mock'))
        }
        if ($needsMeet) {
            $buildArgs.AddRange([string[]]@('-p', 'kerm-meet', '-p', 'kerm-meet-mock'))
        }
        Write-Host "==> Running cargo $($buildArgs -join ' ')..." -ForegroundColor Cyan
        & cargo @buildArgs
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build failed with exit code $LASTEXITCODE."
        }
    }

    $exeSuffix = if ($IsWindows) { '.exe' } else { '' }
    $targetDir = if ([string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
        Join-Path $repoRoot 'target'
    }
    else {
        [System.IO.Path]::GetFullPath($env:CARGO_TARGET_DIR, $repoRoot)
    }
    $chatBin = Join-Path $targetDir 'debug' "kerm-chat$exeSuffix"
    $chatMockBin = Join-Path $targetDir 'debug' "kerm-chat-mock$exeSuffix"
    $meetBin = Join-Path $targetDir 'debug' "kerm-meet$exeSuffix"
    $meetMockBin = Join-Path $targetDir 'debug' "kerm-meet-mock$exeSuffix"

    $requiredBins = [System.Collections.Generic.List[string]]::new()
    if ($needsChat) {
        $requiredBins.Add($chatBin)
        $requiredBins.Add($chatMockBin)
    }
    if ($needsMeet) {
        $requiredBins.Add($meetBin)
        $requiredBins.Add($meetMockBin)
    }
    foreach ($bin in $requiredBins) {
        if (-not (Test-Path -LiteralPath $bin -PathType Leaf)) {
            throw "Expected binary not found at '$bin'. Re-run without -SkipBuild."
        }
    }

    $scrubEnvKeys = @(
        'KERM_CHAT_API_TOKEN',
        'IK_API_TOKEN',
        'KERM_MEET_JWT',
        'NO_COLOR'
    )
    $allManagedEnvKeys = @(
        'KERM_CHAT_API_URL',
        'KERM_CHAT_WS_URL',
        'KERM_API_TOKEN',
        'KERM_CHAT_CONFIG_DIR',
        'KERM_CHAT_BIN',
        'KERM_MEET_WS_URL',
        'KERM_MEET_CONFIG_DIR',
        'KERM_MEET_MOCK_VIDEO_DIR',
        'KERM_MEET_BIN'
    ) + $scrubEnvKeys

    foreach ($job in $plan) {
        $savedEnv = @{}
        foreach ($key in $allManagedEnvKeys) {
            $savedEnv[$key] = [System.Environment]::GetEnvironmentVariable($key, 'Process')
        }

        $chatServer = $null
        $meetServer = $null
        $tempDirs = [System.Collections.Generic.List[string]]::new()
        $vhsJobs = [System.Collections.Generic.List[object]]::new()

        try {
            foreach ($key in $scrubEnvKeys) {
                Remove-Item "Env:$key" -ErrorAction SilentlyContinue
            }

            if ($job.Kind -in @('chat-docs', 'chat-showcase')) {
                $tapeFile = $job.Files[0]
                $relTape = [System.IO.Path]::GetRelativePath($repoRoot, $tapeFile.FullName)
                Write-Host "`n==> Recording $relTape..." -ForegroundColor Cyan

                $chatConfigDir = Join-Path ([System.IO.Path]::GetTempPath()) ("kerm-chat-mock-" + [Guid]::NewGuid().ToString('N'))
                New-Item -ItemType Directory -Path $chatConfigDir -Force | Out-Null
                $tempDirs.Add($chatConfigDir)

                $chatServer = Start-DemoServer -BinaryPath $chatMockBin -Label 'kerm-chat-mock' -ExpectedKeys @('KERM_CHAT_API_URL', 'KERM_CHAT_WS_URL', 'KERM_API_TOKEN')
                Write-Host "    Chat API: $($chatServer.Env['KERM_CHAT_API_URL']) | WS: $($chatServer.Env['KERM_CHAT_WS_URL'])" -ForegroundColor DarkGray

                $env:KERM_CHAT_API_URL = $chatServer.Env['KERM_CHAT_API_URL']
                $env:KERM_CHAT_WS_URL = $chatServer.Env['KERM_CHAT_WS_URL']
                $env:KERM_API_TOKEN = $chatServer.Env['KERM_API_TOKEN']
                $env:KERM_CHAT_CONFIG_DIR = $chatConfigDir
                $env:KERM_CHAT_BIN = $chatBin

                if ($job.Kind -eq 'chat-showcase') {
                    # Share the isolated suite config dir between kerm-chat and kerm-meet so
                    # `/theme laurent` in kerm-chat persists to the spawned kerm-meet, and seed
                    # English locale so showcase captures stay locale-independent on any host OS.
                    Set-Content -LiteralPath (Join-Path $chatConfigDir 'config.toml') -Value "[ui]`nlang = `"en`"`n" -Encoding utf8NoBOM

                    $meetServer = Start-DemoServer -BinaryPath $meetMockBin -Label 'kerm-meet-mock' -ExpectedKeys @('KERM_MEET_WS_URL') -Arguments @('--no-seed-peers')
                    Write-Host "    Meet WS:  $($meetServer.Env['KERM_MEET_WS_URL'])" -ForegroundColor DarkGray

                    $env:KERM_MEET_WS_URL = $meetServer.Env['KERM_MEET_WS_URL']
                    $env:KERM_MEET_CONFIG_DIR = $chatConfigDir
                    $env:KERM_MEET_MOCK_VIDEO_DIR = $portraitsDir
                    $env:KERM_MEET_BIN = $meetBin
                }

                & vhs $relTape
                if ($LASTEXITCODE -ne 0) {
                    throw "vhs exited with code $LASTEXITCODE for '$relTape'."
                }
            }
            elseif ($job.Kind -in @('meet-split', 'meet-single')) {
                $relTapes = @($job.Files | ForEach-Object { [System.IO.Path]::GetRelativePath($repoRoot, $_.FullName) })
                Write-Host "`n==> Recording concurrently: $($relTapes -join ' + ')..." -ForegroundColor Cyan

                $meetArgs = if ($job.Kind -eq 'meet-split' -or $job.Files[0].DirectoryName -eq $showcaseTapesDir) { @('--no-seed-peers') } else { @() }
                $meetServer = Start-DemoServer -BinaryPath $meetMockBin -Label 'kerm-meet-mock' -ExpectedKeys @('KERM_MEET_WS_URL') -Arguments $meetArgs
                Write-Host "    Shared Meet WS: $($meetServer.Env['KERM_MEET_WS_URL'])" -ForegroundColor DarkGray

                foreach ($relTape in $relTapes) {
                    $meetConfigDir = Join-Path ([System.IO.Path]::GetTempPath()) ("kerm-meet-mock-" + [Guid]::NewGuid().ToString('N'))
                    New-Item -ItemType Directory -Path $meetConfigDir -Force | Out-Null
                    $tempDirs.Add($meetConfigDir)

                    $overrides = @{
                        KERM_MEET_WS_URL         = $meetServer.Env['KERM_MEET_WS_URL']
                        KERM_MEET_CONFIG_DIR     = $meetConfigDir
                        KERM_MEET_MOCK_VIDEO_DIR = $portraitsDir
                        KERM_MEET_BIN            = $meetBin
                    }
                    $vhsJobs.Add((Start-VhsProcess -VhsPath $vhsPath -RepoRoot $repoRoot -RelTape $relTape -EnvOverrides $overrides -ScrubKeys $scrubEnvKeys))
                }

                $failures = [System.Collections.Generic.List[string]]::new()
                foreach ($vhsJob in $vhsJobs) {
                    $vhsJob.Process.WaitForExit()
                    $outText = $vhsJob.StdOut.GetAwaiter().GetResult()
                    $errText = $vhsJob.StdErr.GetAwaiter().GetResult()
                    if (-not [string]::IsNullOrWhiteSpace($outText)) {
                        Write-Host $outText.TrimEnd()
                    }
                    if ($vhsJob.Process.ExitCode -ne 0) {
                        $failures.Add("vhs exited with code $($vhsJob.Process.ExitCode) for '$($vhsJob.RelTape)': $errText")
                    }
                    elseif (-not [string]::IsNullOrWhiteSpace($errText)) {
                        Write-Host $errText.TrimEnd() -ForegroundColor DarkGray
                    }
                }
                if ($failures.Count -gt 0) {
                    throw ($failures -join [Environment]::NewLine)
                }
            }
        }
        finally {
            foreach ($vhsJob in $vhsJobs) {
                Stop-ProcessTree -Process $vhsJob.Process -Label "vhs ($($vhsJob.RelTape))"
            }

            foreach ($key in $allManagedEnvKeys) {
                if ($null -eq $savedEnv[$key]) {
                    Remove-Item "Env:$key" -ErrorAction SilentlyContinue
                }
                else {
                    [System.Environment]::SetEnvironmentVariable($key, $savedEnv[$key], 'Process')
                }
            }

            if ($null -ne $chatServer) {
                Stop-ProcessTree -Process $chatServer.Process -Label $chatServer.Label
            }
            if ($null -ne $meetServer) {
                Stop-ProcessTree -Process $meetServer.Process -Label $meetServer.Label
            }

            foreach ($dir in $tempDirs) {
                if (-not $KeepConfig -and (Test-Path -LiteralPath $dir)) {
                    Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
                }
                elseif ($KeepConfig) {
                    Write-Host "    Kept temp config dir: $dir" -ForegroundColor Yellow
                }
            }
        }
    }

    Write-Host "`n==> Done!" -ForegroundColor Green
    if ($hasDocsTapes -and (Test-Path -LiteralPath $outDir)) {
        Write-Host "    Docs assets in studio/out/:" -ForegroundColor Green
        Get-ChildItem -Path $outDir | Sort-Object Name | ForEach-Object {
            $kb = [math]::Round($_.Length / 1KB, 1)
            Write-Host ("      {0,-28} {1,8} KiB" -f $_.Name, $kb)
        }
    }
    if ($hasVideoTapes -and (Test-Path -LiteralPath $videoCapturesDir)) {
        Write-Host "    Video captures in studio/remotion/public/captures/:" -ForegroundColor Green
        Get-ChildItem -Path $videoCapturesDir | Sort-Object Name | ForEach-Object {
            $kb = [math]::Round($_.Length / 1KB, 1)
            Write-Host ("      {0,-28} {1,8} KiB" -f $_.Name, $kb)
        }
    }
}
finally {
    Pop-Location
}
