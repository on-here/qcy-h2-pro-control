param([string]$Process = "qcy-control")
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class WinList {
  public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int max);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
}
"@
$target = Get-Process $Process -ErrorAction SilentlyContinue
if (-not $target) { Write-Output "NO_PROCESS"; exit 1 }
$ids = $target | ForEach-Object { $_.Id }
$found = @()
$callback = {
  param($hWnd, $lParam)
  $owner = 0
  [void][WinList]::GetWindowThreadProcessId($hWnd, [ref]$owner)
  if ($ids -contains $owner) {
    $sb = New-Object System.Text.StringBuilder 256
    [void][WinList]::GetWindowTextW($hWnd, $sb, 256)
    $script:found += "{0} visible={1} title='{2}'" -f $hWnd, [WinList]::IsWindowVisible($hWnd), $sb.ToString()
  }
  return $true
}
[void][WinList]::EnumWindows($callback, [IntPtr]::Zero)
$found | ForEach-Object { Write-Output $_ }
if ($found.Count -eq 0) { Write-Output "NO_WINDOWS" }
