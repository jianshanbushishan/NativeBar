# Rebuild the plugins and refresh payload. Explorer owns the UAC prompt so the
# installer uses the desktop session even when this script runs inside MSIX.
param([Parameter(Mandatory)][ValidateSet('topbar')][string]$name)
$ErrorActionPreference = 'Stop'

function Read-WinRustUpdateResult {
    param([string]$LogPath, [long]$Offset, [string]$OperationId)
    if (-not (Test-Path -LiteralPath $LogPath -PathType Leaf)) { return }
    $stream = [IO.File]::Open($LogPath, 'Open', 'Read', 'ReadWrite, Delete')
    try {
        if ($stream.Length -ge $Offset) { $stream.Position = $Offset }
        $reader = [IO.StreamReader]::new($stream, [Text.Encoding]::UTF8)
        try {
            $appended = $reader.ReadToEnd()
            $pattern = '(?m)^\[\d+\] WINRUST_UPDATE_RESULT id=' + [regex]::Escape($OperationId) + ' plugin=topbar code=(\d+)\r?\n'
            if ($appended -cmatch $pattern) { return [int]$Matches[1] }
        } finally { $reader.Dispose() }
    } finally { $stream.Dispose() }
}

$root = Split-Path $PSScriptRoot
& "$PSScriptRoot\build-plugins.ps1"
$exe = "$root\target\release\plugin-launcher.exe"
# Older launchers cannot report an operation ID. Never start an unobservable
# update or mistake its missing response for a declined UAC prompt.
if (-not (Test-Path -LiteralPath $exe -PathType Leaf) -or
    -not [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe)).Contains('WINRUST_UPDATE_RESULT')) {
    Push-Location $root
    try {
        & cargo build --release --locked -p plugin-launcher
        if ($LASTEXITCODE) { throw "Failed to build the update launcher in $root" }
    } finally { Pop-Location }
}

$log = "$env:ProgramData\plugin-launcher\install.log"
$before = if (Test-Path -LiteralPath $log) { (Get-Item -LiteralPath $log).Length } else { 0L }
$id = [Guid]::NewGuid().ToString('N')
$lnk = "$root\target\update-$name-$id.lnk"
try {
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
    $shortcut.TargetPath = $exe
    $shortcut.Arguments = "update $name --operation-id=$id"
    $shortcut.Save()
    Start-Process explorer.exe -ArgumentList ('"' + $lnk + '"') -WindowStyle Hidden
    $elapsed = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Seconds 2
        $code = Read-WinRustUpdateResult $log $before $id
    } until ($null -ne $code -or $elapsed.Elapsed.TotalMinutes -ge 5)
    if ($null -eq $code) {
        throw "No result after 5 minutes for update $id. UAC may have been cancelled, or the update may still be running. Check $log"
    }
    if ($code -ne 0) { throw "Update $id failed with exit code $code. Check $log" }
    Write-Host "Updated $name. Operation $id. Details in $log"
} finally {
    Remove-Item -LiteralPath $lnk -ErrorAction SilentlyContinue
}
