# Mediterranean CLI one-shot installer for AI agents and users (Windows).
# Resolves the latest release, verifies SHA256, installs to
# %LOCALAPPDATA%\Mediterranean\bin, adds it to the user PATH, then runs
# `mediterranean agent setup` and `agent check`.
#
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File install.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File install.ps1 -Target claude -Scope user
[CmdletBinding()]
param(
    [string]$Version = "latest",
    [ValidateSet("auto", "claude", "cursor", "codex", "generic")]
    [string]$Target = "auto",
    [ValidateSet("user", "project")]
    [string]$Scope = "user",
    [string]$InstallDir = "",
    [switch]$SkipSetup
)

$ErrorActionPreference = "Stop"
$repo = "xienanbo/Mediterranean"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$headers = @{ "User-Agent" = "mediterranean-install" }

if ($Version -eq "latest") {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases/latest" -Headers $headers
    if (-not $release.tag_name) { throw "cannot resolve latest release for $repo" }
    $Version = $release.tag_name.TrimStart("v")
}

if ($InstallDir -eq "") {
    $InstallDir = Join-Path $env:LOCALAPPDATA "Mediterranean\bin"
}

$base = "https://github.com/$repo/releases/download/v$Version"
$zipName = "mediterranean-cli-x64-windows.zip"
$tmp = Join-Path $env:TEMP ("mediterranean-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tmp -Force | Out-Null

try {
    $zip = Join-Path $tmp $zipName
    $sums = Join-Path $tmp "SHA256SUMS.txt"
    Write-Host "Downloading Mediterranean CLI $Version ..."
    Invoke-WebRequest -Uri "$base/$zipName" -OutFile $zip -UseBasicParsing
    Invoke-WebRequest -Uri "$base/SHA256SUMS.txt" -OutFile $sums -UseBasicParsing

    $expected = $null
    foreach ($line in Get-Content -Path $sums) {
        $parts = $line.Trim() -split '\s+', 2
        if ($parts.Count -eq 2 -and $parts[1].TrimStart('*') -eq $zipName) {
            $expected = $parts[0].ToLowerInvariant()
        }
    }
    if (-not $expected) { throw "checksum entry for $zipName not found in SHA256SUMS.txt" }
    $actual = (Get-FileHash -Algorithm SHA256 -Path $zip).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "SHA256 mismatch for ${zipName}: expected $expected, got $actual"
    }

    $extract = Join-Path $tmp "extract"
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::ExtractToDirectory($zip, $extract)
    $exe = Join-Path $extract "mediterranean.exe"
    if (-not (Test-Path $exe)) { throw "mediterranean.exe not found in $zipName" }

    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    Copy-Item -Path $exe -Destination (Join-Path $InstallDir "mediterranean.exe") -Force

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $userPath) { $userPath = "" }
    $entries = @($userPath -split ';' | Where-Object { $_ -ne "" })
    $normalized = $InstallDir.TrimEnd('\')
    $present = $false
    foreach ($entry in $entries) {
        if ($entry.Trim().TrimEnd('\') -ieq $normalized) { $present = $true }
    }
    if (-not $present) {
        $newPath = (@($entries) + $InstallDir) -join ';'
        [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
        Write-Host "Added $InstallDir to user PATH."
    } else {
        Write-Host "$InstallDir is already on user PATH."
    }
    $env:Path = "$InstallDir;$env:Path"

    $cli = Join-Path $InstallDir "mediterranean.exe"
    & $cli --version
    if ($LASTEXITCODE -ne 0) { throw "installed CLI failed to run (exit $LASTEXITCODE)" }

    if (-not $SkipSetup) {
        if ($Target -eq "auto") {
            & $cli --json agent setup --scope $Scope
        } else {
            & $cli --json agent setup --target $Target --scope $Scope
        }
        if ($LASTEXITCODE -ne 0) { throw "agent setup failed (exit $LASTEXITCODE)" }
        & $cli --json agent check --scope $Scope
    }

    Write-Host ""
    Write-Host "Mediterranean CLI $Version installed to $InstallDir."
    Write-Host "New terminals will find 'mediterranean' on PATH; this session already has it."
    Write-Host "Next: mediterranean --json context"
}
finally {
    Remove-Item -Path $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
