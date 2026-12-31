# Dot-sourced by user-install.ps1 in an ordinary interactive user session.
$components = 'reshell','topbar'
$runKey = 'Software\Microsoft\Windows\CurrentVersion\Run'
$userSid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$taskSource = 'WinRust.User.Logon.v1'

function Get-WinRustTaskFolder {
    try {
        $scheduler = New-Object -ComObject Schedule.Service
        $scheduler.Connect()
        return $scheduler.GetFolder('\')
    } catch { return $null }
}

function Get-WinRustTask($folder, $name) {
    try { return $folder.GetTask($name) }
    catch {
        if ($_.Exception.GetBaseException().HResult -in 0x80070002,0x80070003) { return $null }
        throw
    }
}

function Get-WinRustMachineConflict($folder) {
    $machine = [Environment]::GetFolderPath('ProgramFiles')
    $warning = 'Machine installation detected. Remove it once using the original administrator setup before installing this user copy. No changes made.'
    foreach ($suffix in 'recovery','preparing','committed','staging') {
        if (Test-Path -LiteralPath "$machine\WinRust-topbar.$suffix") {
            return 'Finish recovery in the original machine installer first.'
        }
    }
    foreach ($component in $components) {
        if (Test-Path -LiteralPath "$machine\topbar\$component.exe") { return $warning }
        if ($null -ne [Microsoft.Win32.Registry]::GetValue("HKEY_CURRENT_USER\$runKey",$component,$null)) {
            return "Existing $component Run entry detected. Resolve the old startup entry first."
        }
        if ($folder -and (Get-WinRustTask $folder $component)) { return $warning }
    }
}

function Test-WinRustAccount($account) {
    if ($account -eq $userSid) { return $true }
    if (!$account -or $account -like 'S-1-*') { return $false }
    # Scheduler can return DOMAIN\user in place of a SID.
    return [Security.Principal.NTAccount]::new($account).Translate([Security.Principal.SecurityIdentifier]).Value -eq $userSid
}

function Get-WinRustTaskState($folder, $component, $exe) {
    $name = "WinRust.$component.$userSid"
    $registered = Get-WinRustTask $folder $name
    if (!$registered) { return 'absent' }
    $xml = [xml]$registered.Xml
    $task = $xml.Task
    $principal = $task.Principals.Principal
    $trigger = $task.Triggers.LogonTrigger
    $action = $task.Actions.Exec
    $settings = $task.Settings
    if ($task.RegistrationInfo.Source -cne $taskSource -or
        $task.Principals.ChildNodes.Count -ne 1 -or !(Test-WinRustAccount $principal.UserId) -or
        $principal.LogonType -ne 'InteractiveToken' -or ($principal.RunLevel -and $principal.RunLevel -ne 'LeastPrivilege') -or
        $task.Triggers.ChildNodes.Count -ne 1 -or !(Test-WinRustAccount $trigger.UserId) -or
        ($trigger.Delay -and $trigger.Delay -ne 'PT0S') -or $trigger.Repetition -or
        $trigger.StartBoundary -or $trigger.EndBoundary -or $trigger.Enabled -eq 'false' -or
        $task.Actions.ChildNodes.Count -ne 1 -or ![string]::Equals($action.Command,$exe,[StringComparison]::OrdinalIgnoreCase) -or
        $action.Arguments -or $action.WorkingDirectory -or
        $settings.DisallowStartIfOnBatteries -ne 'false' -or $settings.StopIfGoingOnBatteries -ne 'false' -or
        $settings.RunOnlyIfIdle -eq 'true' -or $settings.RunOnlyIfNetworkAvailable -eq 'true' -or
        $settings.ExecutionTimeLimit -ne 'PT0S' -or $settings.Priority -ne '4' -or
        ($settings.MultipleInstancesPolicy -and $settings.MultipleInstancesPolicy -ne 'IgnoreNew')) {
        throw "Unexpected definition for $name. Refusing to modify it."
    }
    if (!$registered.Enabled) { return 'disabled' }
    return 'enabled'
}

function Set-WinRustTaskState($folder, $component, $exe, $wanted) {
    $current = Get-WinRustTaskState $folder $component $exe
    if ($current -eq $wanted) { return }
    $name = "WinRust.$component.$userSid"
    if ($wanted -eq 'absent') {
        $folder.DeleteTask($name, 0)
        if ((Get-WinRustTaskState $folder $component $exe) -ne 'absent') { throw "Could not remove $name." }
        return
    }
    if ($current -ne 'absent') { throw "Task $name changed during installation." }
    # Build from trusted inputs only. Never replay task XML from the recovery journal.
    $command = [Security.SecurityElement]::Escape($exe)
    $enabled = if ($wanted -eq 'disabled') { 'false' } else { 'true' }
    $xml = @"
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Source>$taskSource</Source></RegistrationInfo>
  <Triggers><LogonTrigger><UserId>$userSid</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>$userSid</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <Enabled>$enabled</Enabled><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>$command</Command></Exec></Actions>
</Task>
"@
    # TASK_CREATE (never overwrite a race winner), TASK_LOGON_INTERACTIVE_TOKEN.
    $null = $folder.RegisterTask($name, $xml, 2, $null, $null, 3, $null)
    if ((Get-WinRustTaskState $folder $component $exe) -ne $wanted) { throw "Could not verify $name." }
}

function Set-WinRustLogon($folder, $dir, $prior, $remove) {
    $useTasks = !$remove -and $null -ne $folder
    if ($useTasks) {
        foreach ($name in $components) {
            if ((Get-WinRustTaskState $folder $name "$dir\$name.exe") -ne $prior.tasks[$name]) {
                throw "Task $name changed during installation."
            }
        }
        try {
            foreach ($name in $components) {
                $wanted = if ($prior.tasks[$name] -eq 'disabled') { 'disabled' } else { 'enabled' }
                Set-WinRustTaskState $folder $name "$dir\$name.exe" $wanted
            }
        } catch {
            # Never bypass a deliberately disabled task via Run.
            if ($prior.tasks.Values -contains 'disabled' -or
                (Get-WinRustTaskState $folder $name "$dir\$name.exe") -ne 'absent') { throw }
            $useTasks = $false
        }
    }
    if ($useTasks) {
        foreach ($name in $components) {
            $expected = if ($prior.tasks[$name] -eq 'disabled') { 'disabled' } else { 'enabled' }
            if ((Get-WinRustTaskState $folder $name "$dir\$name.exe") -ne $expected) {
                throw "Cannot verify logon task for $name."
            }
        }
    }
    if (!$useTasks -and $folder) {
        foreach ($name in $components) {
            Set-WinRustTaskState $folder $name "$dir\$name.exe" 'absent'
        }
    }
    foreach ($name in $components) {
        Set-WinRustStartup $name "$dir\$name.exe" (!$remove -and !$useTasks)
    }
    if ($remove) { return 'Removed startup entries.' }
    if ($useTasks) { return 'Using standard-user logon tasks.' }
    return 'Using HKCU Run fallback.'
}

function Get-WinRustStartup($component, $exe) {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($runKey)
    if (!$key) { return $false }
    try {
        $name = "WinRust.$component"
        if ($key.GetValueNames() -notcontains $name) { return $false }
        if ($key.GetValueKind($name) -ne 'String' -or $key.GetValue($name) -ne ('"' + $exe + '"')) {
            throw "Unexpected startup command for $name. Refusing to overwrite it."
        }
        return $true
    } finally { $key.Dispose() }
}

function Set-WinRustStartup($component, $exe, $enable) {
    if ((Get-WinRustStartup $component $exe) -eq $enable) { return }
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($runKey)
    try {
        $name = "WinRust.$component"
        if ($enable) { $key.SetValue($name, ('"' + $exe + '"'), 'String') }
        else { $key.DeleteValue($name, $false) }
    } finally { $key.Dispose() }
}

function Initialize-WinRustWindows {
    if ('WinRustDesktop' -as [type]) { return }
    Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class WinRustDesktop {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string name, IntPtr title);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint owner);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern uint RegisterWindowMessage(string name);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(
        IntPtr hwnd, uint message, UIntPtr wp, IntPtr lp, uint flags, uint timeout, out UIntPtr reply);
    public static bool Contact(uint pid, bool drain) {
        IntPtr hwnd = FindWindow("topbar", IntPtr.Zero);
        uint owner;
        if (hwnd == IntPtr.Zero || GetWindowThreadProcessId(hwnd, out owner) == 0 || owner != pid) return false;
        uint message = drain ? RegisterWindowMessage("WinRustDrainBarV1") : 0;
        if (drain && message == 0) return false;
        UIntPtr reply;
        return SendMessageTimeout(hwnd, message, (UIntPtr)pid, IntPtr.Zero, 3, 250, out reply) != IntPtr.Zero
            && (!drain || reply != UIntPtr.Zero);
    }
}
"@
}

function Get-WinRustProcesses($dir) {
    $running = @{}
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    foreach ($component in $components) {
        foreach ($process in [Diagnostics.Process]::GetProcessesByName($component)) {
            if ($process.HasExited) { continue }
            if ($process.SessionId -ne $session -or $process.MainModule.FileName -ne "$dir\$component.exe" -or $running.ContainsKey($component)) {
                throw "Another $component instance is running. Close it before retrying."
            }
            $running[$component] = $process
        }
    }
    return $running
}

function Stop-WinRustDesktop($running) {
    $bar = $running.topbar
    if ($bar) {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        while (!$bar.HasExited -and $timer.Elapsed.TotalSeconds -lt 12) {
            $null = [WinRustDesktop]::Contact($bar.Id, $true)
            if ($bar.WaitForExit(100)) { break }
        }
        if (!$bar.WaitForExit(2000)) { throw 'Check Studio and note saves. The taskbar could not confirm exit.' }
    }
    $guard = $running.reshell
    if ($guard -and !$guard.HasExited) {
        $guard.Kill()
        if (!$guard.WaitForExit(3000)) { throw 'Watchdog did not exit.' }
    }
}

function Start-WinRustDesktop($dir, $wanted) {
    $running = Get-WinRustProcesses $dir
    foreach ($component in $components) {
        if ($wanted.$component -and !$running.$component) {
            $launch = @{ FilePath = "$dir\$component.exe"; WorkingDirectory = $dir; PassThru = $true }
            # SW_HIDE must not suppress the first ShowWindow of the actual bar.
            if ($component -eq 'reshell') { $launch.WindowStyle = 'Hidden' }
            $running[$component] = Start-Process @launch
        }
    }
    $ready = 0
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt 12) {
        Start-Sleep -Milliseconds 100
        $ok = !$wanted.topbar -or (!$running.topbar.HasExited -and [WinRustDesktop]::Contact($running.topbar.Id,$false))
        if ($wanted.reshell) {
            $heartbeat = $null
            if ($running.reshell.HasExited -or ![Threading.Mutex]::TryOpenExisting('Local\winrust-reshell-heartbeat',[ref]$heartbeat)) {
                $ok = $false
            }
            if ($heartbeat) { $heartbeat.Dispose() }
        }
        if ($ok) { $ready++ } else { $ready = 0 }
        if ($ready -ge 3) { return }
    }
    throw 'Taskbar or watchdog startup failed verification.'
}

function Undo-WinRustDeployment($dir, $journal, $folder) {
    $prior = Get-Content -Raw -Encoding UTF8 -LiteralPath $journal | ConvertFrom-Json
    # Legacy and scheduler-offline operations never modified tasks.
    $hasTasks = $prior.PSObject.Properties.Name -contains 'tasks'
    if ($hasTasks -and !$folder) { throw "Task Scheduler is needed for recovery. Keep $journal and backups." }
    # Never interpret a damaged record as an empty first installation.
    foreach ($name in $components) {
        if ($prior.installed -isnot [bool] -or $prior.running.$name -isnot [bool] -or
            $prior.startup.$name -isnot [bool]) { throw "Invalid recovery record. Keep $journal and backups." }
        $null = Get-WinRustStartup $name "$dir\$name.exe"
        if ($hasTasks) {
            if ($prior.sid -cne $userSid -or $prior.tasks.$name -isnot [string] -or
                $prior.tasks.$name -cnotin 'absent','enabled','disabled') { throw "Invalid recovery record. Keep $journal and backups." }
            $null = Get-WinRustTaskState $folder $name "$dir\$name.exe"
        }
    }
    Stop-WinRustDesktop (Get-WinRustProcesses $dir)
    foreach ($name in $components) {
        $exe = "$dir\$name.exe"
        if (Test-Path -LiteralPath "$exe.old") {
            if (Test-Path -LiteralPath $exe) { [IO.File]::Delete($exe) }
            [IO.File]::Move("$exe.old", $exe)
        } elseif (!$prior.installed) {
            [IO.File]::Delete($exe)
        } elseif (!(Test-Path -LiteralPath $exe -PathType Leaf)) {
            throw "Cannot locate backup of $exe. Keep $journal for recovery."
        }
        [IO.File]::Delete("$exe.new")
        if ($hasTasks) { Set-WinRustTaskState $folder $name $exe $prior.tasks.$name }
        Set-WinRustStartup $name $exe $prior.startup.$name
    }
    Start-WinRustDesktop $dir $prior.running
    [IO.File]::Delete($journal)
}

function Get-WinRustLiteBackups($hive) {
    # A malformed backup still belongs to the user. Check names without decoding values.
    $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, 'Registry64')
    try {
        $key = $base.OpenSubKey('Software\WinRust\LiteMode')
        if ($key) {
            try { return $key.GetValueNames() } finally { $key.Dispose() }
        }
    } finally { $base.Dispose() }
}

function Invoke-WinRustDeployment($dir, $payload, $remove, $folder) {
    if ($remove) {
        $backups = Get-WinRustLiteBackups CurrentUser
        if ($backups -contains 'NativeStart') {
            throw 'Restore Windows Start preferences in WinRust Studio before uninstalling.'
        }
        if ($backups -contains 'NativeExplorer') {
            throw 'Restore File Explorer preferences in WinRust Studio before uninstalling.'
        }
        if ((Get-WinRustLiteBackups LocalMachine) -contains 'Original') {
            throw 'Restore Lite mode in WinRust Studio before uninstalling.'
        }
    }
    Initialize-WinRustWindows
    # Restrict our changes to an owned directory. Reject junctions to avoid
    # writing through a redirected Programs, WinRust or topbar directory.
    $parent = Split-Path $dir
    foreach ($path in (Split-Path $parent), $parent, $dir) {
        if ((Test-Path -LiteralPath $path) -and
            ((Get-Item -Force -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Refusing redirected path $path"
        }
    }
    $marker = "$dir\.winrust-user"
    $journal = "$dir\.pending.json"
    if (!(Test-Path -LiteralPath $marker)) {
        if ($remove) { throw 'No per-user installation found.' }
        if ((Test-Path -LiteralPath $dir) -and (Get-ChildItem -Force -LiteralPath $dir)) {
            throw "Directory is not managed by WinRust. Check $dir"
        }
    } elseif ([IO.File]::ReadAllText($marker) -cne 'WinRust-user-v1') {
        throw "Unknown installation in $dir"
    }
    if (Test-Path -LiteralPath $journal) { Undo-WinRustDeployment $dir $journal $folder }

    $running = Get-WinRustProcesses $dir
    $installed = Test-Path -LiteralPath "$dir\topbar.exe" -PathType Leaf
    $prior = @{ installed = $installed; startup = @{}; running = @{} }
    if ($folder) { $prior.tasks = @{}; $prior.sid = $userSid }
    foreach ($name in $components) {
        $exe = "$dir\$name.exe"
        if ((Test-Path -LiteralPath $exe -PathType Leaf) -ne $installed) { throw "Incomplete installation in $dir" }
        if (!$remove -and !(Test-Path -LiteralPath "$payload\$name.exe" -PathType Leaf)) { throw "Missing $name payload" }
        if ($exe.Length -gt 257) { throw 'Path too long for a Run command.' }
        $prior.startup[$name] = Get-WinRustStartup $name $exe
        if ($folder) {
            $prior.tasks[$name] = Get-WinRustTaskState $folder $name $exe
        } elseif (($installed -or $remove) -and !$prior.startup[$name]) {
            throw 'Cannot verify existing logon tasks. Check Task Scheduler and retry.'
        }
        $prior.running[$name] = $running.ContainsKey($name)
    }
    if (!(Test-Path -LiteralPath $marker)) {
        $null = [IO.Directory]::CreateDirectory($dir)
        [IO.File]::WriteAllText($marker, 'WinRust-user-v1')
    }
    # Backups without a pending record belong to a completed operation.
    foreach ($name in $components) {
        $exe = "$dir\$name.exe"
        [IO.File]::Delete("$exe.old")
        [IO.File]::Delete("$exe.new")
        if (!$remove) {
            [IO.File]::Copy("$payload\$name.exe", "$exe.new")
            if ((Get-FileHash -LiteralPath "$exe.new").Hash -ne (Get-FileHash -LiteralPath "$payload\$name.exe").Hash) {
                throw "Payload changed during copy of $name"
            }
        }
    }
    [IO.File]::Delete("$journal.tmp")
    [IO.File]::WriteAllText("$journal.tmp", ($prior | ConvertTo-Json -Compress))
    # Publish the journal before stopping either process. A drain timeout
    # must never trigger a second stop attempt or a forced taskbar exit.
    [IO.File]::Move("$journal.tmp", $journal)
    try {
        Stop-WinRustDesktop $running
    } catch {
        [IO.File]::Delete($journal)
        Start-WinRustDesktop $dir $prior.running
        throw
    }
    try {
        foreach ($name in $components) {
            $exe = "$dir\$name.exe"
            if ($installed) { [IO.File]::Move($exe, "$exe.old") }
            if (!$remove) { [IO.File]::Move("$exe.new", $exe) }
        }
        $logon = Set-WinRustLogon $folder $dir $prior $remove
        if (!$remove) { Start-WinRustDesktop $dir @{ topbar = $true; reshell = $true } }
        [IO.File]::Delete($journal)
    } catch {
        $reason = $_.Exception.Message
        if (Test-Path -LiteralPath $journal) { Undo-WinRustDeployment $dir $journal $folder }
        else { Start-WinRustDesktop $dir $prior.running }
        throw "Restored prior installation. $reason"
    }
    if ($remove) {
        foreach ($name in $components) { [IO.File]::Delete("$dir\$name.exe.old") }
        [IO.File]::Delete($marker)
        if (!(Get-ChildItem -Force -LiteralPath $dir)) { [IO.Directory]::Delete($dir) }
    }
    return $logon
}
