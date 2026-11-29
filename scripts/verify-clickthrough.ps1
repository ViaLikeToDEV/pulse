# Verifies the overlay window is layered, topmost, visible and click-through.
# Exit code 0 = all checks pass.

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $Root 'dist\pulse.exe'
if (-not (Test-Path $exe)) { $exe = Join-Path $Root 'target\x86_64-pc-windows-gnu\release\pulse.exe' }
if (-not (Test-Path $exe)) { throw 'pulse.exe not found; run build.cmd first' }

$started = $null
if (-not (Get-Process pulse -ErrorAction SilentlyContinue)) {
    $started = Start-Process -FilePath $exe -PassThru
    Start-Sleep -Seconds 2
}

Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class PulseProbe {
    private delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc proc, IntPtr lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr hWnd, StringBuilder name, int max);
    [DllImport("user32.dll")] public static extern IntPtr GetWindowLongPtr(IntPtr hWnd, int nIndex);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)]
    public struct POINT { public int X, Y; }
    public static IntPtr FindByClass(string className) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            var name = new StringBuilder(256);
            GetClassName(h, name, name.Capacity);
            if (name.ToString() == className) { found = h; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
"@

$script:fail = 0
function Check($name, $ok, $detail) {
    if ($ok) { Write-Host ("PASS  {0,-24} {1}" -f $name, $detail) }
    else { Write-Host ("FAIL  {0,-24} {1}" -f $name, $detail); $script:fail++ }
}

try {
    $hwnd = [PulseProbe]::FindByClass('PulseOverlayPanel')
    if ($hwnd -eq [IntPtr]::Zero) { throw 'overlay window not found (is click-through disabled?)' }

    $ex = [PulseProbe]::GetWindowLongPtr($hwnd, -20).ToInt64()
    $visible = [PulseProbe]::IsWindowVisible($hwnd)
    $rect = New-Object PulseProbe+RECT
    [void][PulseProbe]::GetWindowRect($hwnd, [ref]$rect)
    $width = $rect.Right - $rect.Left
    $height = $rect.Bottom - $rect.Top
    $pt = New-Object PulseProbe+POINT
    $pt.X = [int](($rect.Left + $rect.Right) / 2)
    $pt.Y = [int](($rect.Top + $rect.Bottom) / 2)
    $under = [PulseProbe]::WindowFromPoint($pt)

    Check 'window visible' ([bool]$visible) ("hwnd=0x{0:X}" -f $hwnd.ToInt64())
    Check 'WS_EX_LAYERED' (($ex -band 0x00080000) -ne 0) ("exstyle=0x{0:X8}" -f $ex)
    Check 'WS_EX_TOPMOST' (($ex -band 0x00000008) -ne 0) 'topmost'
    Check 'WS_EX_TOOLWINDOW' (($ex -band 0x00000080) -ne 0) 'hidden from Alt-Tab'
    Check 'WS_EX_NOACTIVATE' (($ex -band 0x08000000) -ne 0) 'does not steal focus'
    Check 'window size sensible' ($width -gt 100 -and $height -gt 40) ("${width}x${height}")
    if (($ex -band 0x00000020) -ne 0) {
        Check 'click-through' ($under -ne $hwnd) ("WindowFromPoint -> 0x{0:X}" -f $under.ToInt64())
    } else {
        Check 'click-through' $false 'WS_EX_TRANSPARENT is not set (interactive/drag mode is on)'
    }
} finally {
    if ($started) { Stop-Process -Id $started.Id -Force -ErrorAction SilentlyContinue }
}

if ($script:fail -gt 0) {
    Write-Host "`n$($script:fail) check(s) failed." -ForegroundColor Red
    exit 1
}
Write-Host "`nOverlay window checks passed." -ForegroundColor Green
exit 0
