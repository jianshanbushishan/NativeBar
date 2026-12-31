# Produce a self-contained per-user installer with the two ordinary binaries.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
& "$PSScriptRoot\build-plugins.ps1"
$target = Join-Path $root 'target'
$stage = Join-Path $target ('user-package-' + [Guid]::NewGuid().ToString('N'))
$zip = Join-Path $target 'NativeBar-user.zip'
try {
    $null = [IO.Directory]::CreateDirectory("$stage\scripts")
    $null = [IO.Directory]::CreateDirectory("$stage\payload")
    foreach ($script in 'update-plugin','user-install','user-deployment') {
        [IO.File]::Copy("$PSScriptRoot\$script.ps1", "$stage\scripts\$script.ps1")
    }
    foreach ($name in 'NativeBar','NativeBarHost') {
        [IO.File]::Copy("$root\payload\$name.exe", "$stage\payload\$name.exe")
    }
    $commands = @{ Install = '-Prebuilt'; Preview = '-DryRun'; Uninstall = '-Uninstall' }
    foreach ($name in $commands.Keys) {
        $lines = @(
            '@echo off'
            ('"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\update-plugin.ps1" nativebar ' + $commands[$name])
            'if errorlevel 1 (pause & exit /b 1)'
            'if /i "%~n0"=="Preview" pause'
        )
        [IO.File]::WriteAllLines("$stage\$name.cmd", $lines, [Text.Encoding]::ASCII)
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, "$stage.zip")
    Move-Item -LiteralPath "$stage.zip" -Destination $zip -Force
    Write-Host "Extract $zip and run Install.cmd from the desktop."
} finally {
    if ((Split-Path $stage) -eq $target -and (Split-Path -Leaf $stage) -match '^user-package-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
    }
}
