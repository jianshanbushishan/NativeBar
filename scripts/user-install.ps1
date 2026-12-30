# Desktop worker for update-plugin.ps1. No machine installation or elevation.
param(
    [Parameter(Mandatory)][ValidateSet('Preview','Install','Remove')][string]$Mode,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{32}$')][string]$Operation
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$receipt = Join-Path $root "target\user-install-$Operation.json"
$result = @{ id = $Operation; ok = $false; message = '' }
$mutex = $null
$held = $false
try {
    $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Run the per-user setup from an ordinary Windows desktop.'
    }
    . "$PSScriptRoot\user-deployment.ps1"
    $local = [Environment]::GetFolderPath('LocalApplicationData')
    if (!$local -or ![IO.Path]::IsPathRooted($local)) { throw 'Local AppData unavailable.' }
    $destination = Join-Path $local 'Programs\WinRust\topbar'
    $mutex = [Threading.Mutex]::new($false, 'Global\WinRust.Topbar.Operation.v1')
    try { $held = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $held = $true }
    if (!$held) { throw 'Another WinRust operation is running.' }

    $conflict = Get-WinRustMachineConflict
    if ($Mode -eq 'Preview') {
        $result.message = "Per-user destination $destination. HKCU Run only. $conflict"
    } else {
        if ($conflict) { throw $conflict }
        Invoke-WinRustDeployment $destination (Join-Path $root 'payload') ($Mode -eq 'Remove')
        $result.message = "$Mode succeeded for current user at $destination"
    }
    $result.ok = $true
} catch {
    $result.message = $_.Exception.Message
} finally {
    if ($held) { $mutex.ReleaseMutex() }
    if ($mutex) { $mutex.Dispose() }
    [IO.File]::WriteAllText("$receipt.tmp", ($result | ConvertTo-Json -Compress))
    [IO.File]::Move("$receipt.tmp", $receipt)
}
if (!$result.ok) { exit 1 }
