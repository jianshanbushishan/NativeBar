# Real files under target, fake scheduler, Run values and desktop.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\user-deployment.ps1"
$userSid = 'S-1-5-21-1-2-3-1001'
$testRoot = Join-Path (Split-Path $PSScriptRoot) ('target\user setup ' + [Guid]::NewGuid().ToString('N'))
$dest = Join-Path $testRoot 'Apps & Programs\NativeBar'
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
function Initialize-NativeBarWindows {}
function Get-NativeBarSignInValue($name) {
    if ($name -eq 'Shell') { return $state.signIn }
    if ($name -eq 'NativeBar.PreviousShell') { return $state.backup }
    throw "Unexpected sign-in value $name"
}
$probe = 'Local\NativeBar-Test-' + [Guid]::NewGuid().ToString('N')
$owner = [Threading.Mutex]::new($false, $probe)
try {
    if (!(Test-NativeBarPreviousOwner $probe)) { throw 'Missed a running owner' }
} finally { $owner.Dispose() }
if (Test-NativeBarPreviousOwner $probe) { throw 'Leaked an owner handle' }
function Test-NativeBarPreviousOwner($name) { return $name -eq $state.owner }
function Get-NativeBarLiteBackups($hive) {
    if ($state.fault -eq 'registry') { throw 'Cannot read Lite backups' }
    return $state.backups[$hive]
}
function Get-NativeBarStartup($component,$exe) {
    if ($state.run[$component] -and $state.run[$component] -ne $exe) { throw 'foreign entry' }
    return $state.run.ContainsKey($component)
}
function Set-NativeBarStartup($component,$exe,$enable) {
    if ($state.fault -eq $component) { $state.fault = ''; throw 'write failed' }
    if ($enable) { $state.run[$component] = $exe } else { $state.run.Remove($component) }
}
function Get-NativeBarProcesses($dir) { return $state.live }
function Stop-NativeBarDesktop($running) {
    if ($state.fault -eq 'busy') { throw 'unsaved' }
    $state.live = @{}
    $state.stops++
}
function Start-NativeBarDesktop($dir,$wanted) {
    $state.live = @{}
    foreach ($n in $components) { if ($wanted.$n) { $state.live[$n] = $true } }
    if ($state.fault -eq 'verify') { $state.fault = ''; throw 'startup failed' }
}
function Assert-NativeBarPair($version, $startup = 'tasks') {
    foreach ($n in $components) {
        $path = "$dest\$n.exe"
        if ([IO.File]::ReadAllText($path) -ne "$n-$version" -or !$state.live[$n]) {
            throw "Wrong state after $version for $n"
        }
        if ($startup -eq 'run') {
            if ($state.tasks.Count -or $state.run[$n] -ne $path) { throw "Bad fallback for $n" }
        } else {
            $task = $state.tasks["$n.$userSid"]
            if ($state.run.Count -or !$task -or (Get-NativeBarTaskState $mock $n $path) -ne 'enabled') { throw "Bad logon task for $n" }
            $xml = ([xml]$task.Xml).Task
            if ($xml.RegistrationInfo.Source -cne 'NativeBar.User.Logon.v1' -or
                $xml.Principals.Principal.RunLevel -ne 'LeastPrivilege' -or $xml.Triggers.LogonTrigger.Delay -or
                $xml.Actions.Exec.Command -ne $path -or $xml.Settings.MultipleInstancesPolicy -ne 'IgnoreNew') {
                throw "Wrong logon contract for $n"
            }
        }
    }
}
function Test-NativeBarFailure($reason, $folder = $mock, $remove = $false) {
    try { Invoke-NativeBarDeployment $dest $source $remove $folder }
    catch { if ($_.Exception.Message -like "*$reason*") { return }; throw }
    throw "Did not reject $reason"
}
try {
    $state.backups = @{}
    foreach ($n in $components) { [IO.File]::WriteAllText("$source\$n.exe","$n-v1") }
    $state.run.NativeBar = 'other.exe'
    Test-NativeBarFailure 'foreign entry'
    if ($state.stops -or (Test-Path -LiteralPath $dest)) { throw 'Conflict modified installation' }
    $state.run.Clear()
    $state.fault = 'NativeBar'
    Test-NativeBarFailure 'write failed' $null
    if ($state.tasks.Count -or $state.run.Count -or $state.live.Count -or (Get-ChildItem -LiteralPath $dest -Filter '*.exe')) { throw 'First install did not roll back' }
    Invoke-NativeBarDeployment $dest $source $false $null
    Assert-NativeBarPair 'v1' 'run'
    Invoke-NativeBarDeployment $dest $source $true $null
    if ($state.run.Count -or $state.live.Count) { throw 'Failed to remove fallback entries' }
    $bar = "NativeBar.$userSid"
    $guard = "NativeBarHost.$userSid"
    $state.denied = $bar
    Invoke-NativeBarDeployment $dest $source $false $mock
    Assert-NativeBarPair 'v1' 'run'
    $state.denied = ''
    $state.fault = 'verify'
    Test-NativeBarFailure 'startup failed'
    Assert-NativeBarPair 'v1' 'run'
    [IO.File]::WriteAllText("$dest\.pending.json",'{}')
    Test-NativeBarFailure 'Invalid recovery record'
    Assert-NativeBarPair 'v1' 'run'
    [IO.File]::Delete("$dest\.pending.json")
    foreach ($n in $components) { [IO.File]::WriteAllText("$source\$n.exe","$n-v2") }
    $state.fault = 'busy'
    Test-NativeBarFailure 'unsaved'
    Assert-NativeBarPair 'v1' 'run'
    $state.fault = 'verify'
    Test-NativeBarFailure 'startup failed'
    Assert-NativeBarPair 'v1' 'run'
    # Legacy record after only one binary was swapped.
    $snapshot = @{ installed = $true; running = $state.live; startup = @{NativeBar=$true;NativeBarHost=$true} }
    [IO.File]::WriteAllText("$dest\.pending.json",($snapshot | ConvertTo-Json))
    [IO.File]::Move("$dest\NativeBarHost.exe","$dest\NativeBarHost.exe.old")
    [IO.File]::Copy("$source\NativeBarHost.exe","$dest\NativeBarHost.exe")
    $state.fault = 'verify'
    Test-NativeBarFailure 'startup failed'
    Assert-NativeBarPair 'v1' 'run'
    Invoke-NativeBarDeployment $dest $source $false $mock
    Assert-NativeBarPair 'v2'
    $stops = $state.stops
    foreach ($name in $components) {
        $state.signIn = '"' + "$dest\$name.exe" + '" --option'
        Test-NativeBarFailure 'restore Explorer'
        Test-NativeBarFailure 'restore Explorer' $mock $true
    }
    $state.signIn = 'explorer.exe'
    foreach ($stateName in 'v1:absent','v1:absent:once') {
        $state.backup = $stateName
        Test-NativeBarFailure 'restore Explorer'
    }
    $state.backup = $null
    foreach ($name in 'Local\NativeBar.Shell.Session.v1','Local\NativeBar.Shell.Surfaces.v1') {
        $state.owner = $name
        Test-NativeBarFailure 'previous desktop'
        Test-NativeBarFailure 'previous desktop' $mock $true
    }
    $state.owner = $null
    # A pending Setup record must prevent even the ZIP recovery path.
    [IO.File]::WriteAllText("$dest\.pending.json", '{}')
    foreach ($suffix in 'recovery','preparing','committed','staging') {
        $path = "$dest\NativeBar.$suffix"
        if ($suffix -eq 'staging') { $null = [IO.Directory]::CreateDirectory($path) }
        else { [IO.File]::WriteAllText($path, 'pending') }
        Test-NativeBarFailure 'original installer'
        Test-NativeBarFailure 'original installer' $mock $true
        Remove-Item -LiteralPath $path
    }
    [IO.File]::Delete("$dest\.pending.json")
    $state.backups.CurrentUser = 'NativeStart','NativeExplorer'
    Test-NativeBarFailure 'Check "Native Start menu"' $mock $true
    $state.backups.CurrentUser = 'NativeExplorer'
    Test-NativeBarFailure 'Check "Native File Explorer"' $mock $true
    $state.backups.Clear()
    $state.backups.LocalMachine = 'Original'
    Test-NativeBarFailure 'Check "Lite mode"' $mock $true
    $state.backups.LocalMachine = 'RuntimeStart'
    Test-NativeBarFailure 'Check "Suppress Windows Start and Search"' $mock $true
    $state.backups.Clear()
    $state.fault = 'registry'
    Test-NativeBarFailure 'Cannot read Lite backups' $mock $true
    $state.fault = ''
    if ($state.stops -ne $stops -or (Test-Path -LiteralPath "$dest\.pending.json")) { throw 'Removal guard ran too late' }
    Assert-NativeBarPair 'v2'
    Test-NativeBarFailure 'Cannot verify' $null
    Test-NativeBarFailure 'Cannot verify' $null $true

    $original = $state.tasks[$bar].Xml
    $stops = $state.stops
    foreach ($foreign in $original.Replace('NativeBar.User.Logon.v1','other'),
        $original.Replace($userSid,'S-1-5-18'), $original.Replace('LeastPrivilege','HighestAvailable'),
        $original.Replace('NativeBar.exe','other.exe'), $original.Replace('</Exec>','<Arguments>arg</Arguments></Exec>'),
        $original.Replace('</Exec>','<WorkingDirectory>C:\</WorkingDirectory></Exec>'),
        $original.Replace('</LogonTrigger>','<Delay>PT5S</Delay></LogonTrigger>')) {
        $state.tasks[$bar].Xml = $foreign
        Test-NativeBarFailure 'Unexpected definition' $mock $true
        if ($state.stops -ne $stops -or $state.tasks[$bar].Xml -cne $foreign) { throw 'Modified foreign task' }
    }
    $state.tasks[$bar].Xml = $original
    $state.tasks[$guard].Enabled = $false
    # Updating remains possible so a newer Studio can restore these settings.
    $state.backups.CurrentUser = 'NativeExplorer'
    Invoke-NativeBarDeployment $dest $source $false $mock
    $state.backups.Clear()
    if ($state.tasks[$guard].Enabled -or $state.run.Count) { throw 'Bypassed disabled task' }
    $saved = $state.tasks[$bar]
    $state.tasks.Remove($bar)
    $state.denied = $bar
    Test-NativeBarFailure 'Registration denied'
    if ($state.tasks[$guard].Enabled -or $state.run.Count -or $state.tasks[$bar]) { throw 'Disabled task bypassed on fallback' }
    $state.tasks[$bar] = $saved
    $state.denied = "delete $bar"
    Test-NativeBarFailure 'Deletion denied' $mock $true
    if ((Get-NativeBarTaskState $mock 'NativeBarHost' "$dest\NativeBarHost.exe") -ne 'disabled') { throw 'Lost disabled task during rollback' }
    $state.denied = ''
    $state.tasks[$guard].Enabled = $true
    # Interrupted removal after deleting one task must recover before deployment.
    $snapshot.sid = $userSid
    $snapshot.startup = @{NativeBar=$false;NativeBarHost=$false}
    $snapshot.tasks = @{NativeBar='enabled';NativeBarHost='enabled'}
    [IO.File]::WriteAllText("$dest\.pending.json",($snapshot | ConvertTo-Json))
    $state.tasks.Remove($guard)
    Test-NativeBarFailure 'needed for recovery' $null
    $state.fault = 'verify'
    Test-NativeBarFailure 'startup failed'
    Assert-NativeBarPair 'v2'
    [IO.File]::WriteAllText("$dest\unrelated.txt",'keep')
    Invoke-NativeBarDeployment $dest $source $true $mock
    if ($state.tasks.Count -or $state.run.Count -or $state.live.Count -or (Get-ChildItem -LiteralPath $dest -Filter '*.exe*') -or
        !(Test-Path -LiteralPath "$dest\unrelated.txt")) { throw 'Incorrect removal' }
    Write-Host 'Per-user installation tests passed.'
} finally {
    $safe = [IO.Path]::GetFullPath((Join-Path (Split-Path $PSScriptRoot) 'target\'))
    if ([IO.Path]::GetFullPath($testRoot).StartsWith($safe) -and (Split-Path -Leaf $testRoot) -match '^user setup [0-9a-f]{32}$') {
        Remove-Item -LiteralPath $testRoot -Recurse -Force
    }
}
