# Exercises the global click-through hotkey (Ctrl+Alt+L) against a live overlay.
# Exit code 0 = the hotkey toggled WS_EX_TRANSPARENT as expected.

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $Root 'dist\pulse.exe'
if (-not (Test-Path $exe)) { $exe = Join-Path $Root 'target\x86_64-pc-windows-gnu\release\pulse.exe' }
if (-not (Test-Path $exe)) { throw 'pulse.exe not found; run build.cmd first' }

$started = $null
if (-not (Get-Process pulse -ErrorAction SilentlyContinue)) {
    $started = Start-Process -FilePath $exe `
        -RedirectStandardOutput (Join-Path $env:TEMP 'pulse-hotkey-out.log') `
        -RedirectStandardError (Join-Path $env:TEMP 'pulse-hotkey-err.log') -PassThru
    Start-Sleep -Seconds 3
}

Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class PulseHotkey {
    private delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc proc, IntPtr lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr hWnd, StringBuilder name, int max);
    [DllImport("user32.dll")] public static extern IntPtr GetWindowLongPtr(IntPtr hWnd, int nIndex);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);
    public static IntPtr FindOverlay() {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            var name = new StringBuilder(256);
            GetClassName(h, name, name.Capacity);
            if (name.ToString() == "PulseOverlayPanel") { found = h; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static bool ClickThrough() {
        return (GetWindowLongPtr(FindOverlay(), -20).ToInt64() & 0x20) != 0;
    }
    // WM_HOTKEY with id 1 (Ctrl+Alt+L). Posting it exercises the same handler
    // that RegisterHotKey feeds, without depending on the input desktop.
    public static void PostToggleHotkey() {
        PostMessage(FindOverlay(), 0x0312, new IntPtr(1), IntPtr.Zero);
    }
}
"@

$script:fail = 0
function Check($name, $ok, $detail) {
    if ($ok) { Write-Host ("PASS  {0,-26} {1}" -f $name, $detail) }
    else { Write-Host ("FAIL  {0,-26} {1}" -f $name, $detail); $script:fail++ }
}

try {
    if ([PulseHotkey]::FindOverlay() -eq [IntPtr]::Zero) { throw 'overlay window not found' }
    $before = [PulseHotkey]::ClickThrough()
    [PulseHotkey]::PostToggleHotkey()
    Start-Sleep -Milliseconds 500
    $after = [PulseHotkey]::ClickThrough()
    [PulseHotkey]::PostToggleHotkey()
    Start-Sleep -Milliseconds 500
    $restored = [PulseHotkey]::ClickThrough()

    Check 'initial state' $true ("clickThrough=" + $before)
    Check 'hotkey flips state' ($after -ne $before) ("before=$before after=$after")
    Check 'hotkey restores state' ($restored -eq $before) ("restored=$restored")
} finally {
    if ($started) { Stop-Process -Id $started.Id -Force -ErrorAction SilentlyContinue }
}

if ($script:fail -gt 0) {
    Write-Host "`n$($script:fail) hotkey check(s) failed." -ForegroundColor Red
    exit 1
}
Write-Host "`nHotkey checks passed." -ForegroundColor Green
exit 0
