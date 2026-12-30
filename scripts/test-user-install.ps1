# Run in an ordinary shell. Real files under target, fake Run values and desktop.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\user-deployment.ps1"
$testRoot = Join-Path (Split-Path $PSScriptRoot) ('target\user setup ' + [Guid]::NewGuid().ToString('N'))
$dest = Join-Path $testRoot 'Programs\WinRust\topbar'
$source = Join-Path $testRoot 'payload'
$null = [IO.Directory]::CreateDirectory($source)
$state = @{ run = @{}; live = @{}; fault = ''; stops = 0 }
function Get-WinRustStartup($component,$exe) {
    if ($state.run[$component] -and $state.run[$component] -ne $exe) { throw 'foreign entry' }
    return $state.run.ContainsKey($component)
}
function Set-WinRustStartup($component,$exe,$enable) {
    if ($state.fault -eq $component) { $state.fault = ''; throw 'write failed' }
    if ($enable) { $state.run[$component] = $exe } else { $state.run.Remove($component) }
}
function Get-WinRustProcesses($dir) { return $state.live }
function Stop-WinRustDesktop($running) {
    if ($state.fault -eq 'busy') { throw 'unsaved' }
    $state.live = @{}
    $state.stops++
}
function Start-WinRustDesktop($dir,$wanted) {
    $state.live = @{}
    foreach ($n in $components) { if ($wanted.$n) { $state.live[$n] = $true } }
    if ($state.fault -eq 'verify') { $state.fault = ''; throw 'startup failed' }
}
function Assert-WinRustPair($version) {
    foreach ($n in $components) {
        $path = "$dest\$n.exe"
        if ([IO.File]::ReadAllText($path) -ne "$n-$version" -or $state.run[$n] -ne $path -or !$state.live[$n]) {
            throw "Wrong state after $version for $n"
        }
    }
}
function Test-WinRustFailure($reason) {
    try { Invoke-WinRustDeployment $dest $source $false }
    catch { if ($_.Exception.Message -like "*$reason*") { return }; throw }
    throw "Did not reject $reason"
}
try {
    foreach ($n in $components) { [IO.File]::WriteAllText("$source\$n.exe","$n-v1") }
    $state.run.topbar = 'other.exe'
    Test-WinRustFailure 'foreign entry'
    if ($state.stops -or (Test-Path -LiteralPath $dest)) { throw 'Conflict modified installation' }
    $state.run.Clear()
    $state.fault = 'topbar'
    Test-WinRustFailure 'write failed'
    if ($state.run.Count -or $state.live.Count -or (Get-ChildItem -LiteralPath $dest -Filter '*.exe')) { throw 'First install did not roll back' }
    Invoke-WinRustDeployment $dest $source $false
    Assert-WinRustPair 'v1'
    [IO.File]::WriteAllText("$dest\.pending.json",'{}')
    Test-WinRustFailure 'Invalid recovery record'
    Assert-WinRustPair 'v1'
    [IO.File]::Delete("$dest\.pending.json")
    foreach ($n in $components) { [IO.File]::WriteAllText("$source\$n.exe","$n-v2") }
    $state.fault = 'busy'
    Test-WinRustFailure 'unsaved'
    Assert-WinRustPair 'v1'
    $state.fault = 'verify'
    Test-WinRustFailure 'startup failed'
    Assert-WinRustPair 'v1'
    # Simulate an interruption after only one binary was swapped.
    $snapshot = @{ installed = $true; running = $state.live; startup = @{topbar=$true;reshell=$true} }
    [IO.File]::WriteAllText("$dest\.pending.json",($snapshot | ConvertTo-Json))
    [IO.File]::Move("$dest\reshell.exe","$dest\reshell.exe.old")
    [IO.File]::Copy("$source\reshell.exe","$dest\reshell.exe")
    $state.fault = 'verify'
    Test-WinRustFailure 'startup failed'
    Assert-WinRustPair 'v1'
    Invoke-WinRustDeployment $dest $source $false
    Assert-WinRustPair 'v2'
    [IO.File]::WriteAllText("$dest\unrelated.txt",'keep')
    Invoke-WinRustDeployment $dest $source $true
    if ($state.run.Count -or $state.live.Count -or (Get-ChildItem -LiteralPath $dest -Filter '*.exe*') -or
        !(Test-Path -LiteralPath "$dest\unrelated.txt")) { throw 'Incorrect removal' }
    Write-Host 'Per-user installation tests passed.'
} finally {
    $safe = [IO.Path]::GetFullPath((Join-Path (Split-Path $PSScriptRoot) 'target\'))
    if ([IO.Path]::GetFullPath($testRoot).StartsWith($safe) -and (Split-Path -Leaf $testRoot) -match '^user setup [0-9a-f]{32}$') {
        Remove-Item -LiteralPath $testRoot -Recurse -Force
    }
}
