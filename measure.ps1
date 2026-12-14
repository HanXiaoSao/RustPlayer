# measure.ps1 - RustPlayer memory / lifecycle baseline (states A-E)
# Run in PowerShell 5.1+ from this project directory (the only target is RustPlayer):
#   .\measure.ps1
#   .\measure.ps1 -ProcessName RustPlayer -ExePath .\target\release\RustPlayer.exe
#
# States:
#   A just launched / B minimized 5s / C 1600x1000 / D 100x100 /
#   E explicit COM + GDI resource release (press 'R' inside the app), process still alive.

param(
    [string]$ProcessName = 'RustPlayer',
    [string]$ExePath = (Join-Path $PSScriptRoot 'target\release\RustPlayer.exe'),
    [string]$OutDir = (Join-Path $PSScriptRoot 'screenshots')
)

$ErrorActionPreference = 'Stop'

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class RpWin32 {
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after,
        int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg,
        IntPtr wParam, IntPtr lParam);
}
"@

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Path $OutDir | Out-Null }

$SW_MINIMIZE = 6
$SW_RESTORE = 9
$SWP_SHOWWINDOW = 0x0040
$WM_KEYDOWN = 0x0100
$VK_R = 0x52
$shell = New-Object -ComObject WScript.Shell

function Get-MemMB([System.Diagnostics.Process]$proc) {
    $proc.Refresh()
    [math]::Round($proc.PrivateMemorySize64 / 1MB, 1)
}

function Save-Shot([string]$path) {
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
    $gfx = [System.Drawing.Graphics]::FromImage($bmp)
    $gfx.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
    $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $gfx.Dispose()
    $bmp.Dispose()
}

function Focus-Process([System.Diagnostics.Process]$proc) {
    $shell.AppActivate($proc.Id) | Out-Null
    Start-Sleep -Milliseconds 400
}

function Capture-State([string]$tag, [System.Diagnostics.Process]$app, [System.Diagnostics.Process]$tm) {
    Focus-Process $app
    Save-Shot (Join-Path $OutDir "$($tag)_app.png")
    if ($null -ne $tm) {
        Focus-Process $tm
        Save-Shot (Join-Path $OutDir "$($tag)_taskmgr.png")
    }
}

# --- locate / launch the player -------------------------------------------
$p = Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -eq $p) {
    if (-not (Test-Path $ExePath)) { throw "Release exe not found: $ExePath" }
    $p = Start-Process -FilePath $ExePath -PassThru
    Start-Sleep -Seconds 2
}

for ($i = 0; $i -lt 40 -and $p.MainWindowHandle -eq [IntPtr]::Zero; $i++) {
    Start-Sleep -Milliseconds 250
    $p.Refresh()
}
if ($p.MainWindowHandle -eq [IntPtr]::Zero) { throw "$ProcessName window handle not available." }

# --- locate / launch Task Manager -----------------------------------------
$tm = Get-Process -Name Taskmgr -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -eq $tm) {
    Start-Process taskmgr.exe
    Start-Sleep -Seconds 3
    $tm = Get-Process -Name Taskmgr -ErrorAction SilentlyContinue | Select-Object -First 1
}

# --- display scaling -------------------------------------------------------
$dpi = (Get-ItemProperty 'HKCU:\Control Panel\Desktop\WindowMetrics' -Name AppliedDPI -ErrorAction SilentlyContinue).AppliedDPI
if ($dpi) {
    $scale = '{0}%' -f [math]::Round([double]$dpi / 96 * 100)
} else {
    $scale = 'unknown (check Settings > System > Display > Scale)'
}

# --- A: freshly started, window visible ------------------------------------
Start-Sleep -Seconds 1
$memA = Get-MemMB $p
Capture-State 'A' $p $tm

# --- B: minimized for 5 seconds -------------------------------------------
[RpWin32]::ShowWindow($p.MainWindowHandle, $SW_MINIMIZE) | Out-Null
Start-Sleep -Seconds 5
$memB = Get-MemMB $p
if ($null -ne $tm) {
    Focus-Process $tm
    Save-Shot (Join-Path $OutDir 'B_taskmgr.png')
}
[RpWin32]::ShowWindow($p.MainWindowHandle, $SW_RESTORE) | Out-Null
Start-Sleep -Milliseconds 600

# --- C: window resized to 1200x800 (baseline for the 20MB target) ----------
[RpWin32]::SetWindowPos($p.MainWindowHandle, [IntPtr]::Zero, 60, 60, 1200, 800, $SWP_SHOWWINDOW) | Out-Null
Start-Sleep -Seconds 2
$memC = Get-MemMB $p
Capture-State 'C' $p $tm

# --- D: window shrunk to 100x100 ------------------------------------------
[RpWin32]::SetWindowPos($p.MainWindowHandle, [IntPtr]::Zero, 100, 100, 100, 100, $SWP_SHOWWINDOW) | Out-Null
Start-Sleep -Seconds 2
$memD = Get-MemMB $p
Capture-State 'D' $p $tm

# --- E: explicit Release() of all resources, process still alive ----------
$flag = Join-Path (Get-Location) 'release_done.flag'
if (Test-Path $flag) { Remove-Item $flag -Force }
[RpWin32]::PostMessage($p.MainWindowHandle, $WM_KEYDOWN, [IntPtr]$VK_R, [IntPtr]::Zero) | Out-Null
for ($i = 0; $i -lt 20 -and -not (Test-Path $flag); $i++) {
    # retry: a posted key can be missed while the window is being resized
    [RpWin32]::PostMessage($p.MainWindowHandle, $WM_KEYDOWN, [IntPtr]$VK_R, [IntPtr]::Zero) | Out-Null
    Start-Sleep -Milliseconds 250
}
if (-not (Test-Path $flag)) { Write-Warning 'release_done.flag not seen -- state E may be invalid.' }
Start-Sleep -Seconds 1
$memE = Get-MemMB $p
Capture-State 'E' $p $tm

# --- report ----------------------------------------------------------------
$exeSize = if (Test-Path $ExePath) { [math]::Round((Get-Item $ExePath).Length / 1MB, 2) } else { $null }

""
"Build: $ProcessName    Display scaling: $scale"
""
"| State | Description | Private Memory (MB) |"
"| --- | --- | ---: |"
"| A | Just launched, window visible | $memA |"
"| B | Minimized for 5 seconds | $memB |"
"| C | Window resized to 1200x800 (baseline) | $memC |"
"| D | Window shrunk to 100x100 | $memD |"
"| E | After explicit Resource Release(), still alive | $memE |"
""
if ($null -ne $exeSize) { "Release exe size: $exeSize MB  ($ExePath)" }
"Screenshots: $OutDir"
""
