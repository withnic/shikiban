# shikiban setup: installs the tools needed to build and use shikiban, then fetches dependencies.
#
# Usage (inside a clone):
#   powershell -ExecutionPolicy Bypass -File scripts\setup.ps1 [-Build] [-SkipBuildTools]
# Usage (nothing installed yet, clones into -Dir):
#   & ([scriptblock]::Create((irm https://raw.githubusercontent.com/withnic/shikiban/main/scripts/setup.ps1))) -Build
#
# Messages are in English on purpose: Windows PowerShell 5.1 reads BOM-less UTF-8 scripts as ANSI.

[CmdletBinding()]
param(
    # Also build shikiban.exe and the NSIS installer at the end.
    [switch]$Build,
    # Skip installing Visual Studio Build Tools (C++ workload).
    [switch]$SkipBuildTools,
    # Where to clone shikiban when the script is not run from a clone.
    [string]$Dir = (Join-Path $HOME 'projects\shikiban')
)

$ErrorActionPreference = 'Stop'

function Write-Step([string]$Message) { Write-Host "==> $Message" -ForegroundColor Cyan }
function Write-Skip([string]$Message) { Write-Host "    $Message" -ForegroundColor DarkGray }

function Update-SessionPath {
    $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $user = [Environment]::GetEnvironmentVariable('Path', 'User')
    $env:Path = "$machine;$user"
    $cargoBin = Join-Path $HOME '.cargo\bin'
    if ((Test-Path $cargoBin) -and ($env:Path -notlike "*$cargoBin*")) { $env:Path = "$cargoBin;$env:Path" }
    $goBin = Join-Path $HOME 'go\bin'
    if ((Test-Path $goBin) -and ($env:Path -notlike "*$goBin*")) { $env:Path = "$env:Path;$goBin" }
}

function Test-Command([string]$Name) { [bool](Get-Command $Name -ErrorAction SilentlyContinue) }

function Install-WingetPackage([string]$Id, [string[]]$ExtraArgs = @()) {
    $wingetArgs = @('install', '--id', $Id, '--exact', '--source', 'winget',
        '--accept-package-agreements', '--accept-source-agreements', '--disable-interactivity') + $ExtraArgs
    & winget @wingetArgs
    # -1978335189: already installed / no applicable upgrade.
    if ($LASTEXITCODE -ne 0 -and $LASTEXITCODE -ne -1978335189) {
        throw "winget install $Id failed (exit $LASTEXITCODE)"
    }
    Update-SessionPath
}

function Ensure-Tool([string]$Label, [string]$Command, [string]$WingetId) {
    Write-Step $Label
    if (Test-Command $Command) { Write-Skip "found: $((Get-Command $Command).Source)"; return }
    Install-WingetPackage $WingetId
    if (-not (Test-Command $Command)) { throw "$Label was installed but '$Command' is not on PATH. Open a new terminal and run this script again." }
}

if ($env:OS -ne 'Windows_NT') { throw 'shikiban supports Windows only.' }
if (-not (Test-Command 'winget')) {
    throw 'winget was not found. Install "App Installer" from the Microsoft Store, then run this script again.'
}
Update-SessionPath

# 1. Tools
Ensure-Tool 'Git for Windows' 'git' 'Git.Git'

Ensure-Tool 'Node.js LTS' 'node' 'OpenJS.NodeJS.LTS'
$nodeVersion = [version]((node --version).TrimStart('v'))
$nodeOk = ($nodeVersion.Major -eq 20 -and $nodeVersion.Minor -ge 19) -or ($nodeVersion.Major -eq 22 -and $nodeVersion.Minor -ge 12) -or $nodeVersion.Major -ge 23
if (-not $nodeOk) {
    throw "Node.js $nodeVersion is too old. Need 20.19+ (20.x) or 22.12+. Run: winget upgrade --id OpenJS.NodeJS.LTS"
}

Ensure-Tool 'Rust (rustup)' 'rustup' 'Rustlang.Rustup'
Write-Skip 'ensuring the stable MSVC toolchain'
& rustup toolchain install stable --profile minimal -c rustfmt -c clippy
if ($LASTEXITCODE -ne 0) { throw 'rustup toolchain install failed' }
& rustup default stable
Update-SessionPath

Write-Step 'Visual Studio Build Tools (C++ and Windows SDK)'
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$hasVc = (Test-Path $vswhere) -and [bool](& $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
if ($hasVc) {
    Write-Skip 'found'
} elseif ($SkipBuildTools) {
    Write-Warning 'Skipped. Rust builds need the MSVC C++ tools and the Windows SDK.'
} else {
    Write-Skip 'installing (several GB, takes a while)'
    Install-WingetPackage 'Microsoft.VisualStudio.2022.BuildTools' @('--override',
        '--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
}

Write-Step 'Microsoft Edge WebView2 Runtime'
$webView2Keys = @(
    'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
    'HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
)
if ($webView2Keys | Where-Object { Test-Path $_ }) { Write-Skip 'found' } else { Install-WingetPackage 'Microsoft.EdgeWebView2Runtime' }

Write-Step 'Windows Terminal'
if (Test-Command 'wt') { Write-Skip 'found' } else { Install-WingetPackage 'Microsoft.WindowsTerminal' }

Ensure-Tool 'Go (to install reifu)' 'go' 'GoLang.Go'

Write-Step 'reifu'
if (Test-Command 'reifu') {
    Write-Skip "found: $((Get-Command reifu).Source)"
} else {
    & go install github.com/withnic/reifu/cmd/reifu@latest
    if ($LASTEXITCODE -ne 0) { throw 'go install reifu failed' }
    Update-SessionPath
}

# 2. Source
Write-Step 'shikiban source'
$root = $null
if ($PSScriptRoot -and (Test-Path (Join-Path $PSScriptRoot '..\src-tauri'))) {
    $root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
    Write-Skip "using $root"
} elseif (Test-Path (Join-Path $Dir 'src-tauri')) {
    $root = $Dir
    Write-Skip "using $root"
} else {
    New-Item -ItemType Directory -Force -Path (Split-Path $Dir -Parent) | Out-Null
    & git clone https://github.com/withnic/shikiban.git $Dir
    if ($LASTEXITCODE -ne 0) { throw 'git clone failed' }
    $root = $Dir
}

# 3. Dependencies (and build)
Push-Location $root
try {
    Write-Step 'npm ci'
    & npm ci
    if ($LASTEXITCODE -ne 0) { throw 'npm ci failed' }

    Write-Step 'cargo fetch'
    & cargo fetch
    if ($LASTEXITCODE -ne 0) { throw 'cargo fetch failed' }

    if ($Build) {
        Write-Step 'npm run tauri build (local installer)'
        & npm run tauri build -- --config src-tauri/tauri.local-build.json
        if ($LASTEXITCODE -ne 0) { throw 'tauri build failed' }
        Write-Host ''
        Write-Host "Installer: $(Join-Path $root 'target\release\bundle\nsis')" -ForegroundColor Green
    }
} finally {
    Pop-Location
}

Write-Host ''
Write-Host 'Done.' -ForegroundColor Green
Write-Host "  Run in development mode:  cd `"$root`"; npm run tauri dev"
if (-not $Build) { Write-Host "  Build the installer:      cd `"$root`"; npm run tauri build -- --config src-tauri/tauri.local-build.json" }
Write-Host '  AI agents are not installed by this script. Install the ones you use (Claude Code, Codex, Gemini CLI, Antigravity).'
Write-Host '  Open a new terminal so that the updated PATH is picked up everywhere.'
