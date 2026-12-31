# Read only. Observe these processes, never launch or restart the shell.
param([ValidateRange(1,86400)][int]$Seconds=900,[ValidateRange(1,600)][int]$Every=5,
      [string]$Log='target\NativeBar-observe.csv')
$ErrorActionPreference='Stop'
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class NativeBarObserve {
    [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint kind);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls,IntPtr title);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, UIntPtr wp, IntPtr lp, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w,out uint pid);
    public static int Ping(int pid) {
        var h = FindWindow("NativeBar", IntPtr.Zero);
        uint owner; GetWindowThreadProcessId(h, out owner);
        if (h == IntPtr.Zero || pid != owner) return -1;
        UIntPtr result;
        return SendMessageTimeout(h, 0, UIntPtr.Zero, IntPtr.Zero, 3, 500, out result) == IntPtr.Zero ? 0 : 1;
    }
}
"@
$procs = @(Get-Process -Name NativeBar,NativeBarHost -ErrorAction SilentlyContinue)
if (!$procs.Count) { throw 'No running product found' }
if (Test-Path -LiteralPath $Log) { throw "Already exists $Log" }
$null = New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Log)
$watch = [Diagnostics.Stopwatch]::StartNew()
for ($tick=0; ; $tick+=$Every) {
    foreach ($p in $procs) {
        $p.Refresh()
        if ($p.HasExited) { throw "Process exited $($p.Id)" }
        $ping = if ($p.ProcessName -eq 'NativeBar') { [NativeBarObserve]::Ping($p.Id) } else { -2 }
        [pscustomobject]@{
            Time=(Get-Date -Format o); Name=$p.ProcessName; Process=$p.Id; Start=$p.StartTime.ToString('o')
            Seconds=[Math]::Round($watch.Elapsed.TotalSeconds,3); CpuMs=$p.TotalProcessorTime.TotalMilliseconds
            Private=$p.PrivateMemorySize64; WorkingSet=$p.WorkingSet64; Handles=$p.HandleCount; Threads=$p.Threads.Count
            User=[NativeBarObserve]::GetGuiResources($p.Handle,1); Gdi=[NativeBarObserve]::GetGuiResources($p.Handle,0); Ping=$ping
        } | Export-Csv -LiteralPath $Log -NoTypeInformation -Append -Encoding utf8
    }
    if ($tick -ge $Seconds) { break }
    Start-Sleep -Milliseconds ([Math]::Max(1,[int](1000*([Math]::Min($tick+$Every,$Seconds)-$watch.Elapsed.TotalSeconds))))
}
