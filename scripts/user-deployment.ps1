# Dot-sourced by user-install.ps1 in an ordinary interactive user session.
$components = 'reshell','topbar'
$runKey = 'Software\Microsoft\Windows\CurrentVersion\Run'

function Get-WinRustMachineConflict {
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
    }
    $scheduler = New-Object -ComObject Schedule.Service
    $scheduler.Connect()
    foreach ($task in $scheduler.GetFolder('\').GetTasks(1)) {
        if ($task.Name -in $components) { return $warning }
    }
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

function Undo-WinRustDeployment($dir, $journal) {
    $prior = Get-Content -Raw -Encoding UTF8 -LiteralPath $journal | ConvertFrom-Json
    # Never interpret a damaged record as an empty first installation.
    foreach ($name in $components) {
        if ($prior.installed -isnot [bool] -or $prior.running.$name -isnot [bool] -or
            $prior.startup.$name -isnot [bool]) { throw "Invalid recovery record. Keep $journal and backups." }
        $null = Get-WinRustStartup $name "$dir\$name.exe"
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
        Set-WinRustStartup $name $exe $prior.startup.$name
    }
    Start-WinRustDesktop $dir $prior.running
    [IO.File]::Delete($journal)
}

function Invoke-WinRustDeployment($dir, $payload, $remove) {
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
    if (Test-Path -LiteralPath $journal) { Undo-WinRustDeployment $dir $journal }

    $running = Get-WinRustProcesses $dir
    $installed = Test-Path -LiteralPath "$dir\topbar.exe" -PathType Leaf
    $prior = @{ installed = $installed; startup = @{}; running = @{} }
    foreach ($name in $components) {
        $exe = "$dir\$name.exe"
        if ((Test-Path -LiteralPath $exe -PathType Leaf) -ne $installed) { throw "Incomplete installation in $dir" }
        if (!$remove -and !(Test-Path -LiteralPath "$payload\$name.exe" -PathType Leaf)) { throw "Missing $name payload" }
        if ($exe.Length -gt 257) { throw 'Path too long for a Run command.' }
        $prior.startup[$name] = Get-WinRustStartup $name $exe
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
            Set-WinRustStartup $name $exe (!$remove)
        }
        if (!$remove) { Start-WinRustDesktop $dir @{ topbar = $true; reshell = $true } }
        [IO.File]::Delete($journal)
    } catch {
        $reason = $_.Exception.Message
        if (Test-Path -LiteralPath $journal) { Undo-WinRustDeployment $dir $journal }
        else { Start-WinRustDesktop $dir $prior.running }
        throw "Restored prior installation. $reason"
    }
    if ($remove) {
        foreach ($name in $components) { [IO.File]::Delete("$dir\$name.exe.old") }
        [IO.File]::Delete($marker)
        if (!(Get-ChildItem -Force -LiteralPath $dir)) { [IO.Directory]::Delete($dir) }
    }
}
