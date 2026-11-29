# Runs Pulse's built-in performance self-test and checks the budgets.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\bench.ps1 [seconds]

param([int]$Seconds = 20)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $Root 'dist\pulse.exe'
if (-not (Test-Path $exe)) { $exe = Join-Path $Root 'target\x86_64-pc-windows-gnu\release\pulse.exe' }
if (-not (Test-Path $exe)) { throw 'pulse.exe not found; run build.cmd first' }

$out = Join-Path $env:TEMP ('pulse-perf-' + [guid]::NewGuid().ToString('N') + '.json')
# cmd.exe waits for GUI-subsystem programs; PowerShell's Start-Process -Wait can
# block on inherited handles for windowed apps.
& cmd.exe /c "`"$exe`" --perf $Seconds --out `"$out`""
if ($LASTEXITCODE -ne 0) { throw "perf run exited with $LASTEXITCODE" }
if (-not (Test-Path $out)) { throw 'perf run produced no report' }
$r = Get-Content $out -Raw | ConvertFrom-Json

Write-Host ''
Write-Host 'Pulse performance self-test' -ForegroundColor Cyan
Write-Host ("  first frame : {0} ms" -f $r.firstFrameMs)
Write-Host ("  avg tick    : {0} us" -f $r.avgTickUs)
Write-Host ("  avg sample  : {0} us ({1} samples)" -f $r.avgSampleUs, $r.sampleCount)
Write-Host ("  ticks/paints: {0}/{1}" -f $r.tickCount, $r.paintCount)
Write-Host ("  private RAM : {0} MB (working set {1} MB)" -f $r.privateMB, $r.workingSetMB)
Write-Host ("  CPU (1 core): {0} %" -f $r.cpuPercentOfOneCore)
Write-Host ("  handles     : {0} (GDI {1}, USER {2})" -f $r.handleCount, $r.gdiObjects, $r.userObjects)
Write-Host ''

$script:fail = 0
function Budget($name, $actual, $limit, $unit) {
    $ok = $actual -le $limit
    if ($ok) { Write-Host ("PASS  {0,-22} {1} {2} <= {3}" -f $name, $actual, $unit, $limit) }
    else { Write-Host ("FAIL  {0,-22} {1} {2} > {3}" -f $name, $actual, $unit, $limit); $script:fail++ }
}

Budget 'first frame'        $r.firstFrameMs        350   'ms'
Budget 'avg tick (UI)'      $r.avgTickUs           8000  'us'
Budget 'avg sample'         $r.avgSampleUs         50000 'us'
Budget 'private memory'     $r.privateMB           80    'MB'
Budget 'working set'        $r.workingSetMB        110   'MB'
Budget 'CPU (one core)'     $r.cpuPercentOfOneCore 3.0   '%'
Budget 'GDI objects'        $r.gdiObjects          64    ''

Remove-Item $out -ErrorAction SilentlyContinue
if ($script:fail -gt 0) {
    Write-Host "`n$($script:fail) budget(s) exceeded." -ForegroundColor Red
    exit 1
}
Write-Host "`nAll performance budgets met." -ForegroundColor Green
exit 0
