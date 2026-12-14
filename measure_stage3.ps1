# Stage 3 measurement: state A (loaded, paused) and state B (playing).
# Reports Private Bytes (the metric we track) plus CPU share of the whole machine.
#
#   .\measure_stage3.ps1                       # uses .\test_flac100
#   .\measure_stage3.ps1 -Folder "D:\Music" -Exe .\target\release\RustPlayer.exe
param(
    [string]$Folder = ".\test_flac100",
    [string]$Exe = ".\target\release\RustPlayer.exe",
    [int]$StartIndex = 49
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class W32 {
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
}
"@

function Get-MB($bytes) { [math]::Round($bytes / 1MB, 1) }

$cores = [Environment]::ProcessorCount
$p = Start-Process -FilePath $Exe -ArgumentList @("`"$Folder`"", $StartIndex) -PassThru
Start-Sleep -Seconds 6
$p.Refresh()

Write-Host "Stage 3 - RustPlayer" -ForegroundColor Cyan
Write-Host ("display: {0}x{1} @ {2}%" -f `
    [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width, `
    [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Height, `
    [math]::Round((Get-ItemProperty 'HKCU:\Control Panel\Desktop\WindowMetrics' -ErrorAction SilentlyContinue).AppliedDPI / 96 * 100))
Write-Host ("cores: {0}" -f $cores)
Write-Host ""

# --- state A: paused, playlist loaded -------------------------------------
[W32]::SendMessage($p.MainWindowHandle, 0x0100, [IntPtr]0x20, [IntPtr]0) | Out-Null
Start-Sleep -Milliseconds 800
$p.Refresh()
$memA = $p.PrivateMemorySize64
$t1 = $p.TotalProcessorTime.TotalMilliseconds
Start-Sleep -Seconds 5
$p.Refresh()
$cpuA = ($p.TotalProcessorTime.TotalMilliseconds - $t1) / 5000 / $cores * 100

# --- state B: playing, ticker repaints at 5 Hz ---------------------------
[W32]::SendMessage($p.MainWindowHandle, 0x0100, [IntPtr]0x20, [IntPtr]0) | Out-Null
Start-Sleep -Milliseconds 800
$peakB = 0
$t2 = $p.TotalProcessorTime.TotalMilliseconds
1..15 | ForEach-Object {
    Start-Sleep -Milliseconds 400
    $p.Refresh()
    if ($p.PrivateMemorySize64 -gt $peakB) { $peakB = $p.PrivateMemorySize64 }
}
$cpuB = ($p.TotalProcessorTime.TotalMilliseconds - $t2) / 6000 / $cores * 100

"{0,-6} {1,-34} {2,10} {3,10}" -f "state", "description", "private", "cpu"
"{0,-6} {1,-34} {2,10} {3,10}" -f "A", "100 tracks loaded, paused", "$(Get-MB $memA) MB", ("{0:N2}%" -f $cpuA)
"{0,-6} {1,-34} {2,10} {3,10}" -f "B", "playing (5 Hz repaint)", "$(Get-MB $peakB) MB", ("{0:N2}%" -f $cpuB)
""
"exe: {0:N2} MB" -f ((Get-Item $Exe).Length / 1MB)
""
Read-Host "press ENTER to close the player"
$p.CloseMainWindow() | Out-Null
