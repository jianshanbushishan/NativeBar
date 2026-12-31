# Install or update the current user's bar. Explorer gives the worker the
# desktop user's real HKCU even if the caller runs inside a packaged shell.
param(
    [Parameter(Mandatory,Position=0)][ValidateSet('nativebar')][string]$Name,
    [switch]$DryRun,
    [switch]$Prebuilt,
    [switch]$Uninstall
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$mode = if ($Uninstall) { 'Remove' } else { 'Install' }
if ($DryRun) { $mode = 'Preview' }
if ($mode -eq 'Install' -and !$Prebuilt) { & "$PSScriptRoot\build-plugins.ps1" }

$id = [Guid]::NewGuid().ToString('N')
$prefix = Join-Path $root "target\user-install-$id"
$null = [IO.Directory]::CreateDirectory((Split-Path $prefix))
$worker = Join-Path $PSScriptRoot 'user-install.ps1'
$system = [Environment]::SystemDirectory
try {
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut("$prefix.lnk")
    $shortcut.TargetPath = Join-Path $system 'WindowsPowerShell\v1.0\powershell.exe'
    $shortcut.Arguments = "-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$worker`" -Mode $mode -Operation $id"
    $shortcut.WorkingDirectory = $root
    $shortcut.WindowStyle = 7
    $shortcut.Save()
    $explorer = Join-Path ([Environment]::GetFolderPath('Windows')) 'explorer.exe'
    Start-Process $explorer -ArgumentList ('"' + $prefix + '.lnk"') -WindowStyle Hidden
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while (!(Test-Path -LiteralPath "$prefix.json")) {
        if ($timer.Elapsed.TotalSeconds -ge 120) {
            throw "Desktop worker did not report completion. Check $prefix.json before retrying."
        }
        Start-Sleep -Milliseconds 150
    }
    $result = Get-Content -Raw -Encoding UTF8 -LiteralPath "$prefix.json" | ConvertFrom-Json
    if ($result.id -cne $id -or !$result.ok) { throw "User installation failed. $($result.message)" }
    Write-Host $result.message
} finally {
    Remove-Item -LiteralPath "$prefix.lnk" -ErrorAction SilentlyContinue
}
