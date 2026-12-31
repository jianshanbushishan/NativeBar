# Real files under target, fake scheduler, Run values and desktop.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\user-deployment.ps1"
$userSid = 'S-1-5-21-1-2-3-1001'
$testRoot = Join-Path (Split-Path $PSScriptRoot) ('target\user setup ' + [Guid]::NewGuid().ToString('N'))
$dest = Join-Path $testRoot 'Apps & Programs\WinRust\topbar'
$source = Join-Path $testRoot 'payload'
$null = [IO.Directory]::CreateDirectory($source)
$state = @{ run = @{}; live = @{}; tasks = @{}; fault = ''; stops = 0; denied = '' }
$mock = New-Object PSObject
$mock | Add-Member ScriptMethod GetTask {
    param($name)
    if (!$state.tasks.ContainsKey($name)) { throw [IO.FileNotFoundException]::new() }
    return $state.tasks[$name]
}
$mock | Add-Member ScriptMethod RegisterTask {
    param($name,$xml,$flags,$identity,$password,$type,$security)
    if ($flags -ne 2 -or $type -ne 3 -or $identity -or $password -or $security -or
        $state.tasks.ContainsKey($name)) { throw 'Unexpected registration parameters' }
    if ($state.denied -eq $name) { throw 'Registration denied' }
    $state.tasks[$name] = @{ Xml = $xml; Enabled = ([xml]$xml).Task.Settings.Enabled -eq 'true' }
}
$mock | Add-Member ScriptMethod DeleteTask {
    param($name,$flags)
    if ($state.denied -eq "delete $name") { throw 'Deletion denied' }
    $state.tasks.Remove($name)
}
function Initialize-WinRustWindows {}
function Get-WinRustLiteBackups($hive) {
    if ($state.fault -eq 'registry') { throw 'Cannot read Lite backups' }
    return $state.backups[$hive]
}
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
function Assert-WinRustPair($version, $startup = 'tasks') {
    foreach ($n in $components) {
        $path = "$dest\$n.exe"
        if ([IO.File]::ReadAllText($path) -ne "$n-$version" -or !$state.live[$n]) {
            throw "Wrong state after $version for $n"
        }
        if ($startup -eq 'run') {
            if ($state.tasks.Count -or $state.run[$n] -ne $path) { throw "Bad fallback for $n" }
        } else {
            $task = $state.tasks["WinRust.$n.$userSid"]
            if ($state.run.Count -or !$task -or (Get-WinRustTaskState $mock $n $path) -ne 'enabled') { throw "Bad logon task for $n" }
            $xml = ([xml]$task.Xml).Task
            if ($xml.RegistrationInfo.Source -cne 'WinRust.User.Logon.v1' -or
                $xml.Principals.Principal.RunLevel -ne 'LeastPrivilege' -or $xml.Triggers.LogonTrigger.Delay -or
                $xml.Actions.Exec.Command -ne $path -or $xml.Settings.MultipleInstancesPolicy -ne 'IgnoreNew') {
                throw "Wrong logon contract for $n"
            }
        }
    }
}
function Test-WinRustFailure($reason, $folder = $mock, $remove = $false) {
    try { Invoke-WinRustDeployment $dest $source $remove $folder }
    catch { if ($_.Exception.Message -like "*$reason*") { return }; throw }
    throw "Did not reject $reason"
}
try {
    $state.backups = @{}
    foreach ($n in $components) { [IO.File]::WriteAllText("$source\$n.exe","$n-v1") }
    $state.run.topbar = 'other.exe'
    Test-WinRustFailure 'foreign entry'
    if ($state.stops -or (Test-Path -LiteralPath $dest)) { throw 'Conflict modified installation' }
    $state.run.Clear()
    $state.fault = 'topbar'
    Test-WinRustFailure 'write failed' $null
    if ($state.tasks.Count -or $state.run.Count -or $state.live.Count -or (Get-ChildItem -LiteralPath $dest -Filter '*.exe')) { throw 'First install did not roll back' }
    Invoke-WinRustDeployment $dest $source $false $null
    Assert-WinRustPair 'v1' 'run'
    Invoke-WinRustDeployment $dest $source $true $null
    if ($state.run.Count -or $state.live.Count) { throw 'Failed to remove fallback entries' }
    $bar = "WinRust.topbar.$userSid"
    $guard = "WinRust.reshell.$userSid"
    $state.denied = $bar
    Invoke-WinRustDeployment $dest $source $false $mock
    Assert-WinRustPair 'v1' 'run'
    $state.denied = ''
    $state.fault = 'verify'
    Test-WinRustFailure 'startup failed'
    Assert-WinRustPair 'v1' 'run'
    [IO.File]::WriteAllText("$dest\.pending.json",'{}')
    Test-WinRustFailure 'Invalid recovery record'
    Assert-WinRustPair 'v1' 'run'
    [IO.File]::Delete("$dest\.pending.json")
    foreach ($n in $components) { [IO.File]::WriteAllText("$source\$n.exe","$n-v2") }
    $state.fault = 'busy'
    Test-WinRustFailure 'unsaved'
    Assert-WinRustPair 'v1' 'run'
    $state.fault = 'verify'
    Test-WinRustFailure 'startup failed'
    Assert-WinRustPair 'v1' 'run'
    # Legacy record after only one binary was swapped.
    $snapshot = @{ installed = $true; running = $state.live; startup = @{topbar=$true;reshell=$true} }
    [IO.File]::WriteAllText("$dest\.pending.json",($snapshot | ConvertTo-Json))
    [IO.File]::Move("$dest\reshell.exe","$dest\reshell.exe.old")
    [IO.File]::Copy("$source\reshell.exe","$dest\reshell.exe")
    $state.fault = 'verify'
    Test-WinRustFailure 'startup failed'
    Assert-WinRustPair 'v1' 'run'
    Invoke-WinRustDeployment $dest $source $false $mock
    Assert-WinRustPair 'v2'
    $stops = $state.stops
    $state.backups.CurrentUser = 'NativeStart','NativeExplorer'
    Test-WinRustFailure 'Restore Windows Start' $mock $true
    $state.backups.CurrentUser = 'NativeExplorer'
    Test-WinRustFailure 'Restore File Explorer' $mock $true
    $state.backups.Clear()
    $state.backups.LocalMachine = 'Original'
    Test-WinRustFailure 'Restore Lite mode' $mock $true
    $state.backups.Clear()
    $state.fault = 'registry'
    Test-WinRustFailure 'Cannot read Lite backups' $mock $true
    $state.fault = ''
    if ($state.stops -ne $stops -or (Test-Path -LiteralPath "$dest\.pending.json")) { throw 'Removal guard ran too late' }
    Assert-WinRustPair 'v2'
    Test-WinRustFailure 'Cannot verify' $null
    Test-WinRustFailure 'Cannot verify' $null $true

    $original = $state.tasks[$bar].Xml
    $stops = $state.stops
    foreach ($foreign in $original.Replace('WinRust.User.Logon.v1','other'),
        $original.Replace($userSid,'S-1-5-18'), $original.Replace('LeastPrivilege','HighestAvailable'),
        $original.Replace('topbar.exe','other.exe'), $original.Replace('</Exec>','<Arguments>arg</Arguments></Exec>'),
        $original.Replace('</Exec>','<WorkingDirectory>C:\</WorkingDirectory></Exec>'),
        $original.Replace('</LogonTrigger>','<Delay>PT5S</Delay></LogonTrigger>')) {
        $state.tasks[$bar].Xml = $foreign
        Test-WinRustFailure 'Unexpected definition' $mock $true
        if ($state.stops -ne $stops -or $state.tasks[$bar].Xml -cne $foreign) { throw 'Modified foreign task' }
    }
    $state.tasks[$bar].Xml = $original
    $state.tasks[$guard].Enabled = $false
    # Updating remains possible so a newer Studio can restore these settings.
    $state.backups.CurrentUser = 'NativeExplorer'
    Invoke-WinRustDeployment $dest $source $false $mock
    $state.backups.Clear()
    if ($state.tasks[$guard].Enabled -or $state.run.Count) { throw 'Bypassed disabled task' }
    $saved = $state.tasks[$bar]
    $state.tasks.Remove($bar)
    $state.denied = $bar
    Test-WinRustFailure 'Registration denied'
    if ($state.tasks[$guard].Enabled -or $state.run.Count -or $state.tasks[$bar]) { throw 'Disabled task bypassed on fallback' }
    $state.tasks[$bar] = $saved
    $state.denied = "delete $bar"
    Test-WinRustFailure 'Deletion denied' $mock $true
    if ((Get-WinRustTaskState $mock 'reshell' "$dest\reshell.exe") -ne 'disabled') { throw 'Lost disabled task during rollback' }
    $state.denied = ''
    $state.tasks[$guard].Enabled = $true
    # Interrupted removal after deleting one task must recover before deployment.
    $snapshot.sid = $userSid
    $snapshot.startup = @{topbar=$false;reshell=$false}
    $snapshot.tasks = @{topbar='enabled';reshell='enabled'}
    [IO.File]::WriteAllText("$dest\.pending.json",($snapshot | ConvertTo-Json))
    $state.tasks.Remove($guard)
    Test-WinRustFailure 'needed for recovery' $null
    $state.fault = 'verify'
    Test-WinRustFailure 'startup failed'
    Assert-WinRustPair 'v2'
    [IO.File]::WriteAllText("$dest\unrelated.txt",'keep')
    Invoke-WinRustDeployment $dest $source $true $mock
    if ($state.tasks.Count -or $state.run.Count -or $state.live.Count -or (Get-ChildItem -LiteralPath $dest -Filter '*.exe*') -or
        !(Test-Path -LiteralPath "$dest\unrelated.txt")) { throw 'Incorrect removal' }
    Write-Host 'Per-user installation tests passed.'
} finally {
    $safe = [IO.Path]::GetFullPath((Join-Path (Split-Path $PSScriptRoot) 'target\'))
    if ([IO.Path]::GetFullPath($testRoot).StartsWith($safe) -and (Split-Path -Leaf $testRoot) -match '^user setup [0-9a-f]{32}$') {
        Remove-Item -LiteralPath $testRoot -Recurse -Force
    }
}
