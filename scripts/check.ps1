# The one command that says whether a change is good: clippy (warnings are errors) and tests.
#   check.ps1              everything
#   check.ps1 -p nativebar    only one workspace package
param([Alias('p')][string]$Package)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
# build.rs embeds every listed binary, even for a launcher-only check.
if (-not $Package -or $Package -eq 'nativebar-setup') {
    foreach ($line in Get-Content -LiteralPath "$root\payload.txt") {
        if ($line -match '^\s*(#|$)') { continue }
        $name = ($line -split '=', 2)[0].Trim()
        if (-not (Test-Path -LiteralPath "$root\payload\$name" -PathType Leaf)) {
            & "$PSScriptRoot\build-plugins.ps1"
            if ($LASTEXITCODE) { exit 1 }
            break
        }
    }
}

if ($Package) { $sel = @('-p', $Package) } else { $sel = @('--workspace') }
Push-Location $root
cargo clippy --locked @sel --all-targets -- -D warnings; $c = $LASTEXITCODE
try {
    if (-not $c) {
        # Keep every test process, including integration tests, away from live user preferences.
        $previousAppData = $env:APPDATA
        $previousLocal = $env:LOCALAPPDATA
        $previousShortcuts = $env:NATIVEBAR_SHORTCUTS
        try {
            $scratch = Join-Path $root ("target\test-user-" + [Guid]::NewGuid().ToString("N"))
            New-Item -ItemType Directory -Path (Join-Path $scratch 'NativeBar') -Force | Out-Null
            $env:APPDATA = $scratch
            $env:LOCALAPPDATA = $scratch
            $env:NATIVEBAR_SHORTCUTS = $null
            cargo test --locked @sel
            $c = $LASTEXITCODE
        } finally {
            $env:APPDATA = $previousAppData
            $env:LOCALAPPDATA = $previousLocal
            $env:NATIVEBAR_SHORTCUTS = $previousShortcuts
        }
    }
} finally { Pop-Location }
if ($c) { Write-Host "check: FAILED in $root" -ForegroundColor Red; exit 1 }
Write-Host 'check: OK' -ForegroundColor Green
