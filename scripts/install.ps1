# shikiban installer for users. Installs what is needed to start developing apps with shikiban:
#   Git (and your Git name/email), reifu, shikiban, the AI agents you choose,
#   and the toolchains for the project presets you plan to use.
# Rust, Node.js and the other tools needed to BUILD shikiban itself are not required (see scripts/setup.ps1).
#
# Usage (asks what to install):
#   irm https://raw.githubusercontent.com/withnic/shikiban/main/scripts/install.ps1 | iex
# Usage (no questions):
#   & ([scriptblock]::Create((irm https://raw.githubusercontent.com/withnic/shikiban/main/scripts/install.ps1))) -Agents claude,codex -Toolchains rust -NoPrompt
#
# Messages are in English on purpose: Windows PowerShell 5.1 reads BOM-less UTF-8 scripts as ANSI.

[CmdletBinding()]
param(
    # AI agents to install: claude, codex, gemini, antigravity, none.
    [string[]]$Agents,
    # Toolchains for reifu presets: rust (rust-cli), go (go-cli), node (ts-web / ts-electron), none.
    [string[]]$Toolchains,
    # Never ask. Missing choices mean "install nothing"; a missing Git name/email only produces a warning.
    [switch]$NoPrompt
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue' # Invoke-WebRequest is much faster without the progress bar.
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$agentCatalog = [ordered]@{
    claude      = @{ Name = 'Claude Code'; Command = 'claude'; Winget = 'Anthropic.ClaudeCode' }
    codex       = @{ Name = 'Codex CLI'; Command = 'codex'; Winget = 'OpenAI.Codex' }
    gemini      = @{ Name = 'Gemini CLI'; Command = 'gemini'; Npm = '@google/gemini-cli' }
    antigravity = @{ Name = 'Antigravity CLI'; Command = 'agy'; Winget = 'Google.AntigravityCLI' }
}
$toolchainCatalog = [ordered]@{
    rust = 'Rust + Visual Studio Build Tools (preset rust-cli)'
    go   = 'Go (preset go-cli)'
    node = 'Node.js LTS (presets ts-web, ts-electron)'
}

function Write-Step([string]$Message) { Write-Host "==> $Message" -ForegroundColor Cyan }
function Write-Skip([string]$Message) { Write-Host "    $Message" -ForegroundColor DarkGray }
function Test-Command([string]$Name) { [bool](Get-Command $Name -ErrorAction SilentlyContinue) }

function Update-SessionPath {
    $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $user = [Environment]::GetEnvironmentVariable('Path', 'User')
    $env:Path = "$machine;$user"
    foreach ($extra in @((Join-Path $HOME '.cargo\bin'), (Join-Path $env:APPDATA 'npm'))) {
        if ((Test-Path $extra) -and ($env:Path -notlike "*$extra*")) { $env:Path = "$extra;$env:Path" }
    }
}

function Install-WingetPackage([string]$Id, [string[]]$ExtraArgs = @()) {
    if (-not (Test-Command 'winget')) { throw "winget was not found, so $Id cannot be installed. Install ""App Installer"" from the Microsoft Store." }
    $wingetArgs = @('install', '--id', $Id, '--exact', '--source', 'winget',
        '--accept-package-agreements', '--accept-source-agreements', '--disable-interactivity') + $ExtraArgs
    & winget @wingetArgs
    # -1978335189: already installed / no applicable upgrade.
    if ($LASTEXITCODE -ne 0 -and $LASTEXITCODE -ne -1978335189) { throw "winget install $Id failed (exit $LASTEXITCODE)" }
    Update-SessionPath
}

function Ensure-WingetTool([string]$Label, [string]$Command, [string]$WingetId) {
    Write-Step $Label
    if (Test-Command $Command) { Write-Skip "found: $((Get-Command $Command).Source)"; return }
    Install-WingetPackage $WingetId
    if (Test-Command $Command) { Write-Skip "installed: $((Get-Command $Command).Source)" }
    else { Write-Warning "$Label was installed but '$Command' is not on PATH yet. Open a new terminal to use it." }
}

# Get-FileHash is missing when PSModulePath points at PowerShell 7 modules, so hash with .NET directly.
function Get-Sha256([string]$Path) {
    $sha = [Security.Cryptography.SHA256]::Create()
    $stream = [IO.File]::OpenRead($Path)
    try { ([BitConverter]::ToString($sha.ComputeHash($stream)) -replace '-', '').ToLower() }
    finally { $stream.Dispose(); $sha.Dispose() }
}

function Get-LatestRelease([string]$Repo) {
    Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ 'User-Agent' = 'shikiban-install' }
}

function Get-VerifiedAsset($Release, [string]$Pattern, [string]$OutDir) {
    $asset = $Release.assets | Where-Object { $_.name -like $Pattern } | Select-Object -First 1
    if (-not $asset) { throw "No asset matching $Pattern in $($Release.tag_name)" }
    $path = Join-Path $OutDir $asset.name
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $path -UseBasicParsing
    $sums = $Release.assets | Where-Object { $_.name -eq 'checksums.txt' } | Select-Object -First 1
    if (-not $sums) { throw "$($Release.tag_name) has no checksums.txt, so $($asset.name) cannot be verified" }
    $sumsPath = Join-Path $OutDir 'checksums.txt'
    Invoke-WebRequest -Uri $sums.browser_download_url -OutFile $sumsPath -UseBasicParsing
    $line = Get-Content $sumsPath | Where-Object { $_ -match "\s\*?$([regex]::Escape($asset.name))$" } | Select-Object -First 1
    if (-not $line) { throw "checksums.txt has no entry for $($asset.name)" }
    $expected = ($line -split '\s+')[0].ToLower()
    if ($expected -ne (Get-Sha256 $path)) { throw "Checksum mismatch for $($asset.name)" }
    Write-Skip "checksum OK: $($asset.name)"
    $path
}

# Asks for a comma-separated list of numbers. Returns the chosen keys.
function Read-Choices([string]$Title, $Catalog) {
    Write-Host ''
    Write-Host $Title -ForegroundColor Yellow
    $keys = @($Catalog.Keys)
    for ($i = 0; $i -lt $keys.Count; $i++) {
        $entry = $Catalog[$keys[$i]]
        $label = if ($entry -is [hashtable]) { $entry.Name } else { $entry }
        Write-Host ("  {0}. {1}" -f ($i + 1), $label)
    }
    while ($true) {
        $answer = Read-Host '  Numbers separated by commas (Enter = none)'
        if ([string]::IsNullOrWhiteSpace($answer)) { return @() }
        $picked = @()
        $ok = $true
        foreach ($part in ($answer -split '[,\s]+' | Where-Object { $_ })) {
            $n = 0
            if ([int]::TryParse($part, [ref]$n) -and $n -ge 1 -and $n -le $keys.Count) { $picked += $keys[$n - 1] } else { $ok = $false }
        }
        if ($ok) { return @($picked | Select-Object -Unique) }
        Write-Host "  Enter numbers from 1 to $($keys.Count)." -ForegroundColor Red
    }
}

function Resolve-Selection([string[]]$Given, $Catalog, [string]$Title, [string]$Kind) {
    if ($Given) {
        $picked = @($Given | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim().ToLower() } | Where-Object { $_ -and $_ -ne 'none' })
        foreach ($key in $picked) { if (-not $Catalog.Contains($key)) { throw "Unknown $Kind '$key'. Choose from: $(@($Catalog.Keys) -join ', '), none" } }
        return $picked
    }
    if ($NoPrompt) { return @() }
    Read-Choices $Title $Catalog
}

if ($env:OS -ne 'Windows_NT') { throw 'shikiban supports Windows only.' }
Update-SessionPath

$selectedAgents = Resolve-Selection $Agents $agentCatalog 'Which AI agents do you use? (you need at least one)' 'agent'
$selectedToolchains = Resolve-Selection $Toolchains $toolchainCatalog 'Which kinds of apps will you make? (installs the tools the project presets need)' 'toolchain'
if ($selectedAgents -contains 'gemini' -and $selectedToolchains -notcontains 'node') { $selectedToolchains += 'node' } # Gemini CLI is an npm package.

$temp = Join-Path ([IO.Path]::GetTempPath()) ("shikiban-install-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp | Out-Null
$notes = New-Object System.Collections.Generic.List[string]

try {
    # 1. Git and the identity used for commits
    Ensure-WingetTool 'Git for Windows' 'git' 'Git.Git'
    if (Test-Command 'git') {
        foreach ($key in @('user.name', 'user.email')) {
            $value = (& git config --global --get $key) 2>$null
            if ($value) { Write-Skip "git $key = $value"; continue }
            if ($NoPrompt) {
                Write-Warning "git $key is not set. Committing from shikiban fails until you run: git config --global $key ""..."""
                continue
            }
            $label = if ($key -eq 'user.name') { 'Your name for Git commits' } else { 'Your email for Git commits (a GitHub noreply address is fine)' }
            $value = ''
            while ([string]::IsNullOrWhiteSpace($value)) { $value = Read-Host "  $label" }
            & git config --global $key $value.Trim()
            if ($LASTEXITCODE -ne 0) { throw "git config --global $key failed" }
        }
    }

    # 2. reifu (release zip, no Go needed)
    Write-Step 'reifu'
    if (Test-Command 'reifu') {
        Write-Skip "found: $((Get-Command reifu).Source)"
    } else {
        $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'amd64' }
        $release = Get-LatestRelease 'withnic/reifu'
        $zip = Get-VerifiedAsset $release "reifu_*_windows_$arch.zip" $temp
        $extract = Join-Path $temp 'reifu'
        Expand-Archive -Path $zip -DestinationPath $extract -Force
        $exe = Get-ChildItem -Path $extract -Recurse -Filter 'reifu.exe' | Select-Object -First 1
        if (-not $exe) { throw 'reifu.exe was not found in the archive' }
        $dest = Join-Path $env:LOCALAPPDATA 'Programs\reifu'
        New-Item -ItemType Directory -Force -Path $dest | Out-Null
        Copy-Item $exe.FullName (Join-Path $dest 'reifu.exe') -Force
        $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        if (-not $userPath) { $userPath = '' }
        if (-not (($userPath -split ';') -contains $dest)) {
            [Environment]::SetEnvironmentVariable('Path', (($userPath.TrimEnd(';') + ";$dest").TrimStart(';')), 'User')
        }
        Update-SessionPath
        Write-Skip "installed $($release.tag_name) to $dest (added to your PATH)"
    }

    # 3. Toolchains for the project presets
    foreach ($tool in $selectedToolchains) {
        switch ($tool) {
            'rust' {
                Ensure-WingetTool 'Rust (rustup)' 'rustup' 'Rustlang.Rustup'
                if (Test-Command 'rustup') {
                    & rustup toolchain install stable --profile minimal -c rustfmt -c clippy
                    if ($LASTEXITCODE -ne 0) { throw 'rustup toolchain install failed' }
                    & rustup default stable
                    Update-SessionPath
                }
                Write-Step 'Visual Studio Build Tools (C++ and Windows SDK, needed to link Rust programs)'
                $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
                $hasVc = (Test-Path $vswhere) -and [bool](& $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
                if ($hasVc) { Write-Skip 'found' } else {
                    Write-Skip 'installing (several GB, takes a while)'
                    Install-WingetPackage 'Microsoft.VisualStudio.2022.BuildTools' @('--override',
                        '--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
                }
            }
            'go' { Ensure-WingetTool 'Go' 'go' 'GoLang.Go' }
            'node' { Ensure-WingetTool 'Node.js LTS' 'node' 'OpenJS.NodeJS.LTS' }
        }
    }

    # 4. AI agents
    foreach ($id in $selectedAgents) {
        $agent = $agentCatalog[$id]
        if ($agent.Npm) {
            Write-Step $agent.Name
            if (Test-Command $agent.Command) { Write-Skip "found: $((Get-Command $agent.Command).Source)" }
            elseif (-not (Test-Command 'npm')) { Write-Warning "$($agent.Name) needs npm. Open a new terminal and run: npm install -g $($agent.Npm)" }
            else {
                & npm install -g $agent.Npm
                if ($LASTEXITCODE -ne 0) { throw "npm install -g $($agent.Npm) failed" }
                Update-SessionPath
            }
        } else {
            Ensure-WingetTool $agent.Name $agent.Command $agent.Winget
        }
        $notes.Add("Run '$($agent.Command)' once in a terminal and sign in.")
    }
    if (-not $selectedAgents) { $notes.Add('No AI agent was installed. shikiban needs at least one (Claude Code, Codex, Gemini CLI or Antigravity).') }

    # 5. shikiban
    Write-Step 'shikiban'
    $release = Get-LatestRelease 'withnic/shikiban'
    $setup = Get-VerifiedAsset $release 'shikiban_*-setup.exe' $temp
    Write-Skip "running the installer for $($release.tag_name)"
    $process = Start-Process -FilePath $setup -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "The installer exited with code $($process.ExitCode)" }
} finally {
    Remove-Item -Recurse -Force $temp -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host 'Done. Before you start:' -ForegroundColor Green
Write-Host '  - Open a new terminal so that the updated PATH is picked up.'
foreach ($note in $notes) { Write-Host "  - $note" }
Write-Host '  - Install an editor if you want "Open in editor" (Zed, VS Code, GoLand, ...).'
Write-Host '  - Then start shikiban from the Start menu.'
