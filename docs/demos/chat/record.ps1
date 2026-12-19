#!/usr/bin/env pwsh
#Requires -Version 7.0
<#
.SYNOPSIS
    Records reproducible VHS visual documentation demos and Remotion showcase captures for `kerm-chat`.

.DESCRIPTION
    Builds `kerm-chat` and `kerm-chat-demo` (unless -SkipBuild is passed), then
    for each selected tape starts a fresh deterministic `kerm-chat-demo` server
    on ephemeral loopback ports, creates an isolated temp config directory, runs
    `vhs` to render outputs under `docs/demos/chat/out/` and/or
    `video/public/captures/`, and tears down both the demo server and temp config
    directory cleanly.

.PARAMETER Target
    Preset tape group to record when `-Tape` is omitted:
    - `docs` (default): `[0-9]*.tape` visual documentation demos.
    - `video`: `showcase-*.tape` 60fps frameless Remotion captures.
    - `all`: both `docs` and `video` tapes.

.PARAMETER Tape
    Optional tape filter (e.g. `01-navigation`, `showcase-chat`, `01-navigation.tape`, or a path).
    Overrides `-Target` when specified.

.PARAMETER SkipBuild
    Skip `cargo build -p kerm-chat -p kerm-chat-demo` and reuse existing binaries.

.PARAMETER KeepConfig
    Preserve each tape's temporary `KERM_CHAT_CONFIG_DIR` after recording (for debugging).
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

function Start-DemoServer {
    param([Parameter(Mandatory)][string]$BinaryPath)

    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $BinaryPath
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true

    $proc = [System.Diagnostics.Process]::new()
    $proc.StartInfo = $psi
    if (-not $proc.Start()) {
        $proc.Dispose()
        throw "Failed to start kerm-chat-demo at '$BinaryPath'."
    }

    try {
        # Drain stderr asynchronously so the server never blocks on a full pipe buffer.
        $stderrTask = $proc.StandardError.ReadToEndAsync()

        $vars = @{}
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        while ($vars.Count -lt 3) {
            $remainingMs = [int]($deadline - [DateTime]::UtcNow).TotalMilliseconds
            if ($remainingMs -le 0) {
                throw "Timed out waiting for kerm-chat-demo endpoints on stdout."
            }

            $readTask = $proc.StandardOutput.ReadLineAsync()
            if (-not $readTask.Wait($remainingMs)) {
                throw "Timed out reading endpoint line from kerm-chat-demo."
            }

            $line = $readTask.Result
            if ($null -eq $line) {
                $proc.WaitForExit(1000) | Out-Null
                $exitCode = if ($proc.HasExited) { $proc.ExitCode } else { 'unknown' }
                $errText = if ($stderrTask.Wait(1000)) { $stderrTask.Result } else { '' }
                throw "kerm-chat-demo exited prematurely (code $exitCode): $errText"
            }

            if ($line -match '^(KERM_CHAT_API_URL|KERM_CHAT_WS_URL|KERM_API_TOKEN)=(.+)$') {
                $vars[$Matches[1]] = $Matches[2].Trim()
            }
        }

        return [PSCustomObject]@{
            Process = $proc
            Env     = $vars
        }
    }
    catch {
        try {
            if (-not $proc.HasExited) {
                $proc.Kill($true)
                $proc.WaitForExit(5000) | Out-Null
            }
        }
        catch {
            Write-Warning "Failed to terminate kerm-chat-demo during startup cleanup: $_"
        }
        finally {
            $proc.Dispose()
        }
        throw
    }
}

function Resolve-TapeFiles {
    param(
        [Parameter(Mandatory)][string]$DemosDir,
        [Parameter(Mandatory)][string]$Target,
        [string]$Filter
    )

    if ([string]::IsNullOrWhiteSpace($Filter)) {
        $allTapes = @(Get-ChildItem -Path $DemosDir -Filter '*.tape' | Sort-Object Name)
        $files = @(switch ($Target) {
            'docs' {
                $allTapes | Where-Object { $_.Name -match '^[0-9]' }
            }
            'video' {
                $allTapes | Where-Object { $_.Name -match '^showcase-' }
            }
            'all' {
                $allTapes | Where-Object { $_.Name -match '^[0-9]|^showcase-' }
            }
        })
        if ($files.Count -eq 0) {
            throw "No tapes matched target '$Target' in '$DemosDir'."
        }
        return ,$files
    }

    $candidates = @(
        $Filter,
        (Join-Path $DemosDir $Filter),
        (Join-Path $DemosDir "$Filter.tape")
    )
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return @(Get-Item -LiteralPath $candidate)
        }
    }

    throw "Tape '$Filter' not found in '$DemosDir'."
}

foreach ($tool in @('vhs', 'ttyd', 'ffmpeg')) {
    Assert-ToolAvailable -Name $tool
}

$demosDir = $PSScriptRoot
$repoRoot = (Resolve-Path (Join-Path $demosDir '..' '..' '..')).Path
$outDir = Join-Path $demosDir 'out'
$videoCapturesDir = Join-Path $repoRoot 'video' 'public' 'captures'

$tapes = Resolve-TapeFiles -DemosDir $demosDir -Target $Target -Filter $Tape

$hasDocsTapes = @($tapes | Where-Object { $_.Name -match '^[0-9]' }).Count -gt 0
$hasVideoTapes = @($tapes | Where-Object { $_.Name -match '^showcase-' }).Count -gt 0

if ($hasDocsTapes) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}
if ($hasVideoTapes) {
    New-Item -ItemType Directory -Path $videoCapturesDir -Force | Out-Null
}

Push-Location $repoRoot
try {
    if (-not $SkipBuild) {
        Write-Host '==> Building kerm-chat and kerm-chat-demo...' -ForegroundColor Cyan
        & cargo build -p kerm-chat -p kerm-chat-demo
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
    $demoBin = Join-Path $targetDir 'debug' "kerm-chat-demo$exeSuffix"

    foreach ($bin in @($chatBin, $demoBin)) {
        if (-not (Test-Path -LiteralPath $bin -PathType Leaf)) {
            throw "Expected binary not found at '$bin'. Re-run without -SkipBuild."
        }
    }

    $scrubEnvKeys = @(
        'KERM_CHAT_API_TOKEN',
        'IK_API_TOKEN',
        'NO_COLOR'
    )
    $envKeys = @(
        'KERM_CHAT_API_URL',
        'KERM_CHAT_WS_URL',
        'KERM_API_TOKEN',
        'KERM_CHAT_CONFIG_DIR',
        'KERM_CHAT_BIN'
    ) + $scrubEnvKeys

    foreach ($tapeFile in $tapes) {
        $relTape = [System.IO.Path]::GetRelativePath($repoRoot, $tapeFile.FullName)
        Write-Host "`n==> Recording $relTape..." -ForegroundColor Cyan

        $tempConfigDir = Join-Path ([System.IO.Path]::GetTempPath()) ("kerm-chat-demo-" + [Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $tempConfigDir -Force | Out-Null

        $savedEnv = @{}
        foreach ($key in $envKeys) {
            $savedEnv[$key] = [System.Environment]::GetEnvironmentVariable($key, 'Process')
        }

        $server = $null
        try {
            $server = Start-DemoServer -BinaryPath $demoBin
            Write-Host "    Demo API: $($server.Env['KERM_CHAT_API_URL']) | WS: $($server.Env['KERM_CHAT_WS_URL'])" -ForegroundColor DarkGray

            foreach ($key in $scrubEnvKeys) {
                Remove-Item "Env:$key" -ErrorAction SilentlyContinue
            }

            $env:KERM_CHAT_API_URL = $server.Env['KERM_CHAT_API_URL']
            $env:KERM_CHAT_WS_URL = $server.Env['KERM_CHAT_WS_URL']
            $env:KERM_API_TOKEN = $server.Env['KERM_API_TOKEN']
            $env:KERM_CHAT_CONFIG_DIR = $tempConfigDir
            $env:KERM_CHAT_BIN = $chatBin

            & vhs $relTape
            if ($LASTEXITCODE -ne 0) {
                throw "vhs exited with code $LASTEXITCODE for '$relTape'."
            }
        }
        finally {
            foreach ($key in $envKeys) {
                if ($null -eq $savedEnv[$key]) {
                    Remove-Item "Env:$key" -ErrorAction SilentlyContinue
                }
                else {
                    [System.Environment]::SetEnvironmentVariable($key, $savedEnv[$key], 'Process')
                }
            }

            if ($null -ne $server -and $null -ne $server.Process) {
                try {
                    if (-not $server.Process.HasExited) {
                        $server.Process.Kill($true)
                        $server.Process.WaitForExit(5000) | Out-Null
                    }
                }
                catch {
                    Write-Warning "Failed to terminate kerm-chat-demo cleanly: $_"
                }
                finally {
                    $server.Process.Dispose()
                }
            }

            if (-not $KeepConfig -and (Test-Path -LiteralPath $tempConfigDir)) {
                Remove-Item -LiteralPath $tempConfigDir -Recurse -Force -ErrorAction SilentlyContinue
            }
            elseif ($KeepConfig) {
                Write-Host "    Kept temp config dir: $tempConfigDir" -ForegroundColor Yellow
            }
        }
    }

    Write-Host "`n==> Done!" -ForegroundColor Green
    if ($hasDocsTapes -and (Test-Path -LiteralPath $outDir)) {
        Write-Host "    Docs assets in docs/demos/chat/out/:" -ForegroundColor Green
        Get-ChildItem -Path $outDir | Sort-Object Name | ForEach-Object {
            $kb = [math]::Round($_.Length / 1KB, 1)
            Write-Host ("      {0,-28} {1,8} KiB" -f $_.Name, $kb)
        }
    }
    if ($hasVideoTapes -and (Test-Path -LiteralPath $videoCapturesDir)) {
        Write-Host "    Video captures in video/public/captures/:" -ForegroundColor Green
        Get-ChildItem -Path $videoCapturesDir | Sort-Object Name | ForEach-Object {
            $kb = [math]::Round($_.Length / 1KB, 1)
            Write-Host ("      {0,-28} {1,8} KiB" -f $_.Name, $kb)
        }
    }
}
finally {
    Pop-Location
}
