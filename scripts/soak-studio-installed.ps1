# Foreground test. Only run when the user has asked to exercise installed Studio.
# Opens real windows on the interactive desktop. No product launch, global input,
# settings edits or desktop switches. -Cycles 0 only validates the target.
param(
    [Parameter(Mandatory)][int]$NativeBarId,
    [ValidateRange(0,120)][int]$Cycles = 0,
    [ValidateRange(1,600)][int]$Settle = 30,
    [string]$Log = 'target\studio-interactive.csv'
)
$ErrorActionPreference = 'Stop'
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class InstalledStudio {
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    static extern IntPtr FindWindow(string cls, IntPtr title);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    static extern uint RegisterWindowMessage(string msg);
    [DllImport("user32.dll",SetLastError=true)]
    static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, UIntPtr wp, IntPtr lp, uint flags, uint ms, out UIntPtr result);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint flags);
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref Input last);
    [StructLayout(LayoutKind.Sequential)]
    struct Input { public uint size, tick; }
    public static uint LastInput() {
        Input last = new Input { size = 8 };
        if (!GetLastInputInfo(ref last)) throw new Exception("Cannot verify idle desktop");
        return last.tick;
    }
    public static IntPtr Window(string cls, int pid) {
        IntPtr h = FindWindow(cls,IntPtr.Zero);
        uint owner;
        if (h != IntPtr.Zero && (GetWindowThreadProcessId(h,out owner)==0 || owner!=pid))
            throw new Exception("Unexpected owner: " + cls);
        return h;
    }
    public static void Send(IntPtr h, uint msg, uint anchor) {
        UIntPtr result;
        if (h==IntPtr.Zero || SendMessageTimeout(h,msg,(UIntPtr)anchor,IntPtr.Zero,msg==16 ? 3u : 0x23u,3000,out result)==IntPtr.Zero)
            throw new Exception("Studio request failed: " + msg + ", Win32 " + Marshal.GetLastWin32Error());
    }
    public static void Open(IntPtr h, uint anchor) {
        uint id = RegisterWindowMessage("NativeBarOpenSettings");
        if(id==0) throw new Exception("Studio IPC unavailable");
        Send(h,id,anchor);
    }
}
"@

$bar = Get-Process -Id $NativeBarId
$installed = Join-Path $env:ProgramFiles 'NativeBar\NativeBar.exe'
if ($bar.Path -ne $installed) { throw "Expected installed NativeBar.exe" }
$hash = (Get-FileHash -LiteralPath $installed).Hash
$main = [InstalledStudio]::Window('NativeBar',$NativeBarId)
[InstalledStudio]::Send($main,0,0)
function Get-StudioWindow {
    [InstalledStudio]::Window('NativeBarStudio',$NativeBarId)
}
function Confirm-ClosedStudio {
    if ((Get-StudioWindow) -ne [IntPtr]::Zero) { throw 'Studio already open. Leaving it alone.' }
    if ($bar.HasExited -or [InstalledStudio]::Window('NativeBar',$NativeBarId) -ne $main) { throw 'NativeBar changed' }
}
Confirm-ClosedStudio
Write-Host "Installed NativeBar PID $NativeBarId SHA256 $hash"
if ($Cycles -eq 0) { return }
if (Test-Path -LiteralPath $Log) { throw "Log exists: $Log" }

$timer = [Diagnostics.Stopwatch]::StartNew()
function Write-StudioSample([string]$phase, [int]$cycle, [int]$dpi=0) {
    $bar.Refresh()
    if ($bar.HasExited) { throw 'NativeBar exited' }
    [pscustomobject]@{
        Seconds=[Math]::Round($timer.Elapsed.TotalSeconds,3)
        Process=$NativeBarId; SHA256=$hash; Phase=$phase; Cycle=$cycle; Dpi=$dpi
        Private=$bar.PrivateMemorySize64; WorkingSet=$bar.WorkingSet64
        Handles=$bar.HandleCount; Threads=$bar.Threads.Count
        User=[InstalledStudio]::GetGuiResources($bar.Handle,1)
        Gdi=[InstalledStudio]::GetGuiResources($bar.Handle,0)
        CpuMs=$bar.TotalProcessorTime.TotalMilliseconds
    } | Export-Csv -LiteralPath $Log -NoTypeInformation -Append -Encoding utf8
}

Write-StudioSample initial 0
$inputTick = [InstalledStudio]::LastInput()
Start-Sleep -Seconds 1
for ($i=1; $i -le $Cycles; $i++) {
    Confirm-ClosedStudio
    if ([InstalledStudio]::LastInput() -ne $inputTick) { throw 'User input detected. Stopping.' }
    [InstalledStudio]::Open($main,(($i-1)%12))
    $w = Get-StudioWindow
    if (![InstalledStudio]::IsWindowVisible($w)) { throw 'Studio did not open' }
    Start-Sleep -Milliseconds 180
    if ($w -ne (Get-StudioWindow)) { throw 'Studio window changed' }
    [InstalledStudio]::Send($w,0,0)
    Write-StudioSample open $i ([InstalledStudio]::GetDpiForWindow($w))
    if ([InstalledStudio]::LastInput() -ne $inputTick -or $w -ne (Get-StudioWindow)) {
        throw 'Input or window changed. Leaving Studio alone.'
    }
    # WM_CLOSE destroys its recipient. SMTO_ERRORONEXIT would report a false failure.
    [InstalledStudio]::Send($w,16,0)
    Confirm-ClosedStudio
    Write-StudioSample closed $i
}
for ($second=1; $second -le $Settle; $second++) {
    Start-Sleep -Seconds 1
    Confirm-ClosedStudio
    [InstalledStudio]::Send($main,0,0)
    Write-StudioSample settled $Cycles
}
Write-Host "Completed $Cycles cycles, $Settle settled samples. $Log"
