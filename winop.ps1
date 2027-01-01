param([int]$Action = 9)  # 9=SW_RESTORE, 6=SW_MINIMIZE, 3=SW_MAXIMIZE
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class U32b {
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$p = Get-Process nextcraft-launcher -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { Write-Output "no process"; exit }
if ($Action -eq 99) {
    # resize to WxH centered: pass via env NCW, NCH
    $w = [int]$env:NCW; $h = [int]$env:NCH
    Add-Type -AssemblyName System.Windows.Forms
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $x = $b.X + [int](($b.Width - $w) / 2); $y = $b.Y + [int](($b.Height - $h) / 2)
    [U32b]::ShowWindow($p.MainWindowHandle, 9) | Out-Null
    [U32b]::SetWindowPos($p.MainWindowHandle, [IntPtr]::Zero, $x, $y, $w, $h, 0x0040) | Out-Null
    Write-Output "resized to ${w}x${h} at $x,$y"
} else {
    [U32b]::ShowWindow($p.MainWindowHandle, $Action) | Out-Null
    Write-Output "ShowWindow $Action done"
}
Start-Sleep -Milliseconds 400
$r = New-Object U32b+RECT
[U32b]::GetWindowRect($p.MainWindowHandle, [ref]$r) | Out-Null
Write-Output ("now {0}x{1} at {2},{3} zoomed={4}" -f ($r.Right-$r.Left), ($r.Bottom-$r.Top), $r.Left, $r.Top, [U32b]::IsZoomed($p.MainWindowHandle))
