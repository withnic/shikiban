# Bumps the shikiban version, commits it, tags it and pushes both (the tag starts the Release workflow).
#
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1            # 0.1.7 -> 0.1.8
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 minor      # 0.1.7 -> 0.2.0
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 0.2.0
#   ... -DryRun   shows what would happen without changing anything
#   ... -NoPush   commits and tags but does not push
#
# Updates the version in Cargo.toml, package.json and src-tauri/tauri.conf.json, refreshes
# Cargo.lock and package-lock.json, and regenerates THIRD_PARTY_LICENSES.md (the release workflow
# checks it). Asks before pushing.
#
# Messages are in English on purpose: Windows PowerShell 5.1 reads BOM-less UTF-8 scripts as ANSI.

[CmdletBinding()]
param(
    # patch, minor, major, or an exact version such as 0.2.0.
    [string]$Version = 'patch',
    [switch]$DryRun,
    [switch]$NoPush
)

$ErrorActionPreference = 'Stop'

function Write-Step([string]$Message) { Write-Host "==> $Message" -ForegroundColor Cyan }

function Invoke-Native([string]$What, [scriptblock]$Command) {
    & $Command
    if ($LASTEXITCODE -ne 0) { throw "$What failed (exit code $LASTEXITCODE)" }
}

# Replaces exactly one occurrence of $Pattern in a file, keeping LF and UTF-8 without BOM.
function Set-VersionText([string]$Path, [string]$Pattern, [string]$Replacement) {
    # .NET resolves relative paths against the process directory, not Push-Location.
    $Path = Join-Path $root $Path
    $text = [IO.File]::ReadAllText($Path)
    $regex = New-Object System.Text.RegularExpressions.Regex($Pattern, 'Multiline')
    if ($regex.Matches($text).Count -lt 1) { throw "No version found in $Path" }
    $text = $regex.Replace($text, $Replacement, 1)
    [IO.File]::WriteAllText($Path, $text, (New-Object System.Text.UTF8Encoding($false)))
}

$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location $root
try {
    Write-Step 'Checking the repository'
    $branch = (& git rev-parse --abbrev-ref HEAD).Trim()
    if ($branch -ne 'main') { throw "Release from main (current branch: $branch)." }
    if (& git status --porcelain) { throw 'The working tree has changes. Commit or stash them first.' }
    Invoke-Native 'git fetch' { & git fetch --quiet --tags origin }
    $behind = [int](& git rev-list --count HEAD..origin/main)
    if ($behind -gt 0) { throw "main is $behind commit(s) behind origin/main. Pull first." }

    $current = (Get-Content src-tauri/tauri.conf.json -Raw | ConvertFrom-Json).version
    if ($current -notmatch '^(\d+)\.(\d+)\.(\d+)$') { throw "Unexpected version in tauri.conf.json: $current" }
    $major, $minor, $patch = [int]$Matches[1], [int]$Matches[2], [int]$Matches[3]
    $next = switch ($Version) {
        'patch' { "$major.$minor.$($patch + 1)" }
        'minor' { "$major.$($minor + 1).0" }
        'major' { "$($major + 1).0.0" }
        default {
            $v = $Version.TrimStart('v')
            if ($v -notmatch '^\d+\.\d+\.\d+$') { throw "Version must be patch, minor, major or X.Y.Z (got $Version)." }
            if ([version]$v -le [version]$current) { throw "$v is not newer than the current version $current." }
            $v
        }
    }
    $tag = "v$next"
    if (& git tag --list $tag) { throw "Tag $tag already exists locally." }
    if (& git ls-remote --tags origin "refs/tags/$tag") { throw "Tag $tag already exists on origin." }

    $since = if (& git tag --list "v$current") { & git log --oneline "v$current..HEAD" } else { @() }
    Write-Host "    $current -> $next (tag $tag)"
    if ($since) {
        Write-Host "    Commits since v${current}:"
        $since | ForEach-Object { Write-Host "      $_" }
    } else {
        Write-Host "    No commits since v$current." -ForegroundColor Yellow
    }
    if ($DryRun) {
        Write-Host 'Dry run: nothing was changed.'
        return
    }

    Write-Step "Setting the version to $next"
    $v = [regex]::Escape($current)
    Set-VersionText 'Cargo.toml' "^version = `"$v`"" "version = `"$next`""
    Set-VersionText 'package.json' "^  `"version`": `"$v`"" "  `"version`": `"$next`""
    Set-VersionText 'src-tauri/tauri.conf.json' "^  `"version`": `"$v`"" "  `"version`": `"$next`""
    Invoke-Native 'npm install --package-lock-only' { & npm install --package-lock-only --ignore-scripts --silent }
    Invoke-Native 'cargo update -w' { & cargo update -w --quiet }

    Write-Step 'Regenerating THIRD_PARTY_LICENSES.md'
    & (Join-Path $PSScriptRoot 'third-party-licenses.ps1')

    $written = (Get-Content src-tauri/tauri.conf.json -Raw | ConvertFrom-Json).version
    $npmVersion = (Get-Content package.json -Raw | ConvertFrom-Json).version
    if ($written -ne $next -or $npmVersion -ne $next) { throw "The version was not updated (tauri.conf.json $written, package.json $npmVersion)." }
    & git --no-pager diff --stat

    Write-Step "Committing and tagging $tag"
    Invoke-Native 'git add' { & git add Cargo.toml Cargo.lock package.json package-lock.json src-tauri/tauri.conf.json THIRD_PARTY_LICENSES.md }
    Invoke-Native 'git commit' { & git commit --quiet -m "chore: bump version to $next" }
    Invoke-Native 'git tag' { & git tag $tag }
    & git --no-pager log --oneline -1

    if ($NoPush) {
        Write-Host "Not pushed. When ready: git push origin main; git push origin $tag"
        return
    }
    $answer = Read-Host "Push main and $tag to origin now? [y/N]"
    if ($answer -notmatch '^(y|yes)$') {
        Write-Host "Not pushed. When ready: git push origin main; git push origin $tag"
        return
    }
    Write-Step 'Pushing'
    Invoke-Native 'git push main' { & git push origin main }
    Invoke-Native "git push $tag" { & git push origin $tag }
    Write-Host "Pushed. Follow the release with: gh run watch (Release workflow for $tag)"
} catch {
    Write-Host "Release stopped: $($_.Exception.Message)" -ForegroundColor Red
    Write-Host 'If files were already changed, undo them with: git checkout -- .' -ForegroundColor Yellow
    exit 1
} finally {
    Pop-Location
}
