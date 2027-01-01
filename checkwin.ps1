Add-Type @"
using System;
using System.Runtime.InteropServices;
public class U32 {
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$p = Get-Process nextcraft-launcher -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { Write-Output "no process"; exit }
$r = New-Object U32+RECT
[U32]::GetWindowRect($p.MainWindowHandle, [ref]$r) | Out-Null
$w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
$zoomed = [U32]::IsZoomed($p.MainWindowHandle)
Add-Type -AssemblyName System.Windows.Forms
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
Write-Output ("title='{0}' size={1}x{2} pos={3},{4} zoomed={5} screen={6}x{7}" -f $p.MainWindowTitle, $w, $h, $r.Left, $r.Top, $zoomed, $b.Width, $b.Height)
