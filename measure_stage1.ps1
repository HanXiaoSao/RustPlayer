# measure_stage1.ps1 - GDI+ / FLAC playback memory (states A, B, C)
# Run from the project directory:
#   .\measure_stage1.ps1
#
# The app starts paused, decodes the FLAC into a bounded ring buffer, and
# toggles playback on SPACE (posted as WM_KEYDOWN).

param(
    [string]$ExePath = (Join-Path $PSScriptRoot 'target\release\RustPlayer.exe'),
    [string]$FlacPath = 'C:\Users\haier\Music\AAA音乐\Hip hop\Drake-Controlla.flac',
    [string]$OutDir = (Join-Path $PSScriptRoot 'screenshots')
)

$ErrorActionPreference = 'Stop'

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class RpS1 {
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg,
        IntPtr wParam, IntPtr lParam);
}
"@

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Path $OutDir | Out-Null }

$WM_KEYDOWN = 0x0100
$VK_SPACE = 0x20
$SW_MINIMIZE = 6

function Get-MemMB([System.Diagnostics.Process]$proc) {
    $proc.Refresh()
    [math]::Round($proc.PrivateMemorySize64 / 1MB, 1)
}

function Save-Shot([string]$path) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object System.Drawing.Bitmap($b.Width, $b.Height)
    $gfx = [System.Drawing.Graphics]::FromImage($bmp)
    $gfx.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $gfx.Dispose(); $bmp.Dispose()
}

$p = Start-Process -FilePath $ExePath -ArgumentList "`"$FlacPath`"" -PassThru
for ($i = 0; $i -lt 40 -and $p.MainWindowHandle -eq [IntPtr]::Zero; $i++) {
    Start-Sleep -Milliseconds 250; $p.Refresh()
}
if ($p.MainWindowHandle -eq [IntPtr]::Zero) { throw 'Window handle not available.' }
Start-Sleep -Seconds 2

# A: GDI+ UI up, playback not started
$memA = Get-MemMB $p

# B: play, sample repeatedly to catch the peak
[RpS1]::PostMessage($p.MainWindowHandle, $WM_KEYDOWN, [IntPtr]$VK_SPACE, [IntPtr]::Zero) | Out-Null
Start-Sleep -Seconds 1
$samples = @()
1..6 | ForEach-Object {
    $samples += Get-MemMB $p
    Start-Sleep -Milliseconds 700
}
$memB = ($samples | Measure-Object -Maximum).Maximum
Save-Shot (Join-Path $OutDir 'Stage1_B_playing.png')

# C: pause, minimize, wait
[RpS1]::PostMessage($p.MainWindowHandle, $WM_KEYDOWN, [IntPtr]$VK_SPACE, [IntPtr]::Zero) | Out-Null
[RpS1]::ShowWindow($p.MainWindowHandle, $SW_MINIMIZE) | Out-Null
Start-Sleep -Seconds 5
$memC = Get-MemMB $p

$exeMB = [math]::Round((Get-Item $ExePath).Length / 1MB, 2)
$dpi = (Get-ItemProperty 'HKCU:\Control Panel\Desktop\WindowMetrics' -Name AppliedDPI -ErrorAction SilentlyContinue).AppliedDPI
$scale = if ($dpi) { '{0}%' -f [math]::Round([double]$dpi / 96 * 100) } else { 'unknown' }

""
"Stage 1    Display scaling: $scale"
""
"| State | Description | Private Memory (MB) |"
"| --- | --- | ---: |"
"| A | GDI+ UI idle, not playing | $memA |"
"| B | FLAC playback peak | $memB |"
"| C | Paused and minimized | $memC |"
""
"Peak samples: $($samples -join ', ')"
"Release exe size: $exeMB MB  ($ExePath)"
""
