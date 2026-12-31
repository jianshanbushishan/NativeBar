# Build both standalone installers from the same embedded binaries.
#   powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
# Close a running plugin-launcher.exe first.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
. "$PSScriptRoot\build-plugins.ps1"
$installers = @(Build $root '-p', 'plugin-launcher', '--bins')
foreach ($name in 'plugin-launcher.exe','WinRust-Setup.exe') {
    $exe = Join-Path $root "target\release\$name"
    if ($installers -notcontains $exe -or -not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        throw "Expected setup build output not found: $exe"
    }
    Write-Host "done: $exe"
}
