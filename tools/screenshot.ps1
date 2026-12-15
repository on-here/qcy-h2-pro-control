param([string]$Process = "qcy-control", [string]$Out = "$env:TEMP\qcy_window.png", [switch]$Tray)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class WinShot {
  public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int max);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint owner);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
}
"@
if ($Tray) {
  Add-Type @"
using System;
using System.Runtime.InteropServices;
public class ScreenSize {
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
}
"@
  $sw = [ScreenSize]::GetSystemMetrics(0)
  $sh = [ScreenSize]::GetSystemMetrics(1)
  $tw = 520
  $th = 60
  $bmp = New-Object System.Drawing.Bitmap($tw, $th)
  $graphics = [System.Drawing.Graphics]::FromImage($bmp)
  $graphics.CopyFromScreen($sw - $tw, $sh - $th, 0, 0, $bmp.Size)
  $bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
  Write-Output "$Out ${tw}x${th}"
  exit 0
}

$target = Get-Process $Process -ErrorAction SilentlyContinue
if (-not $target) { Write-Output "NO_PROCESS"; exit 1 }
$ids = $target | ForEach-Object { $_.Id }
$script:handle = [IntPtr]::Zero
$callback = {
  param($hWnd, $lParam)
  $owner = 0
  [void][WinShot]::GetWindowThreadProcessId($hWnd, [ref]$owner)
  if ($ids -contains $owner -and [WinShot]::IsWindowVisible($hWnd)) {
    $sb = New-Object System.Text.StringBuilder 256
    [void][WinShot]::GetWindowTextW($hWnd, $sb, 256)
    if ($sb.ToString().Length -gt 0) { $script:handle = $hWnd; return $false }
  }
  return $true
}
[void][WinShot]::EnumWindows($callback, [IntPtr]::Zero)
if ($script:handle -eq [IntPtr]::Zero) { Write-Output "NO_WINDOW"; exit 1 }
$rect = New-Object WinShot+RECT
[void][WinShot]::GetWindowRect($script:handle, [ref]$rect)
$width = $rect.Right - $rect.Left
$height = $rect.Bottom - $rect.Top
$bmp = New-Object System.Drawing.Bitmap($width, $height)
$graphics = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $graphics.GetHdc()
$ok = [WinShot]::PrintWindow($script:handle, $hdc, 2)
$graphics.ReleaseHdc($hdc)
if (-not $ok) {
  $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bmp.Size)
}
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
Write-Output "$Out ${width}x${height}"
