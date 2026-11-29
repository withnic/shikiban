# Regenerates THIRD_PARTY_LICENSES.md from the Rust crates (cargo-about) and the npm runtime dependencies.
# Run after changing Cargo.lock, package-lock.json, or dependency features.
# Win32_System_Diagnostics_ToolHelp is covered by the existing windows-sys entry.
#   powershell -ExecutionPolicy Bypass -File scripts\third-party-licenses.ps1
# cargo-about is installed into target\tools (inside the repository) on first use.
# -Check fails when the committed file is out of date (used by the release workflow).

[CmdletBinding()]
param([switch]$Check)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$cargoAboutVersion = '0.9.3'
$toolsDir = Join-Path $root 'target\tools'
$cargoAbout = Join-Path $toolsDir 'bin\cargo-about.exe'
$output = Join-Path $root 'THIRD_PARTY_LICENSES.md'

# npm packages that ship no license text: use the text of a sibling package from the same project.
$npmFallback = @{
    '@tauri-apps/plugin-dialog' = '@tauri-apps/api' # both "MIT OR Apache-2.0", Tauri Apps Contributors
}

Push-Location $root
try {
    $installed = (Test-Path $cargoAbout) -and ((& $cargoAbout --version) -eq "cargo-about $cargoAboutVersion")
    if (-not $installed) {
        & cargo install cargo-about --version $cargoAboutVersion --locked --features cli --root $toolsDir
        if ($LASTEXITCODE -ne 0) { throw 'cargo install cargo-about failed' }
    }

    $rustFile = Join-Path ([IO.Path]::GetTempPath()) ("shikiban-rust-licenses-" + [guid]::NewGuid().ToString('N') + '.md')
    & $cargoAbout generate --workspace --locked -c about.toml licenses/about.hbs -o $rustFile
    if ($LASTEXITCODE -ne 0) { throw 'cargo-about generate failed' }
    $rust = [IO.File]::ReadAllText($rustFile)
    Remove-Item $rustFile

    $npm = New-Object System.Text.StringBuilder
    [void]$npm.Append("## npm packages (bundled into the UI)`n`n")
    $packages = & npm ls --omit=dev --all --json | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'npm ls failed' }
    $names = New-Object System.Collections.Generic.List[string]
    function Add-Deps($Deps) {
        if (-not $Deps) { return }
        foreach ($p in $Deps.PSObject.Properties) {
            if (-not $names.Contains($p.Name)) { $names.Add($p.Name) }
            Add-Deps $p.Value.dependencies
        }
    }
    Add-Deps $packages.dependencies
    foreach ($name in ($names | Sort-Object)) {
        $dir = Join-Path $root "node_modules\$name"
        $meta = Get-Content (Join-Path $dir 'package.json') -Raw | ConvertFrom-Json
        $source = if ($npmFallback.ContainsKey($name)) { Join-Path $root "node_modules\$($npmFallback[$name])" } else { $dir }
        $licenseFile = Get-ChildItem $source -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING)(-MIT)?(\.(md|txt))?$' } |
            Sort-Object { if ($_.Name -match 'MIT') { 0 } else { 1 } } | Select-Object -First 1
        if (-not $licenseFile) { throw "No license text for npm package $name. Add it to `$npmFallback." }
        $text = [IO.File]::ReadAllText($licenseFile.FullName).Trim()
        [void]$npm.Append("### $name $($meta.version)`n`nLicense: $($meta.license)`n`n``````text`n$text`n```````n`n")
    }

    $content = ($rust.TrimEnd() + "`n`n" + $npm.ToString().TrimEnd() + "`n") -replace "`r`n", "`n"
    if ($Check) {
        $current = if (Test-Path $output) { [IO.File]::ReadAllText($output) } else { '' }
        if ($current -ne $content) { throw 'THIRD_PARTY_LICENSES.md is out of date. Run scripts\third-party-licenses.ps1 and commit it.' }
        Write-Host 'THIRD_PARTY_LICENSES.md is up to date.'
    } else {
        [IO.File]::WriteAllText($output, $content, (New-Object System.Text.UTF8Encoding($false)))
        Write-Host "Wrote $output"
    }
} finally {
    Pop-Location
}
