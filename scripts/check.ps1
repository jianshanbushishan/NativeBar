# The one command that says whether a change is good: clippy (warnings are errors) and tests.
#   check.ps1              everything
#   check.ps1 -p topbar    only one workspace package
param([Alias('p')][string]$Package)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
# the installer embeds the plugin exes (build.rs), so it cannot compile with an empty payload\
if (-not $Package -and -not (Test-Path "$root\payload\*.exe")) { & "$PSScriptRoot\build-plugins.ps1"; if ($LASTEXITCODE) { exit 1 } }

if ($Package) { $sel = @('-p', $Package) } else { $sel = @('--workspace') }
Push-Location $root
cargo clippy --locked @sel --all-targets -- -D warnings; $c = $LASTEXITCODE
if (-not $c) { cargo test --locked @sel; $c = $LASTEXITCODE }
Pop-Location
if ($c) { Write-Host "check: FAILED in $root" -ForegroundColor Red; exit 1 }
Write-Host 'check: OK' -ForegroundColor Green
