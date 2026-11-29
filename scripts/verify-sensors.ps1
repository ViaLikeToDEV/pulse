# Cross-checks Pulse sensor readings against independent sources.
# Exit code 0 = all checks pass.

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $Root 'dist\pulse.exe'
if (-not (Test-Path $exe)) { $exe = Join-Path $Root 'target\x86_64-pc-windows-gnu\release\pulse.exe' }
if (-not (Test-Path $exe)) { throw 'pulse.exe not found; run build.cmd first' }

$out = Join-Path $env:TEMP ('pulse-diag-' + [guid]::NewGuid().ToString('N') + '.json')
& cmd.exe /c "`"$exe`" --diagnose --out `"$out`""
if ($LASTEXITCODE -ne 0) { throw "diagnose exited with $LASTEXITCODE" }
if (-not (Test-Path $out)) { throw 'diagnose produced no output file' }
$diag = Get-Content $out -Raw | ConvertFrom-Json

$script:fail = 0
function Check($name, $ok, $detail) {
    if ($ok) { Write-Host ("PASS  {0,-30} {1}" -f $name, $detail) }
    else { Write-Host ("FAIL  {0,-30} {1}" -f $name, $detail); $script:fail++ }
}
function Info($name, $detail) { Write-Host ("INFO  {0,-30} {1}" -f $name, $detail) }

$s = $diag.sensors
Check 'cpu percent in range' ($s.cpuPercent -ge 0 -and $s.cpuPercent -le 100) ("cpu=" + $s.cpuPercent)
Check 'ram percent in range' ($s.ram.percent -ge 0 -and $s.ram.percent -le 100) ("ram=" + $s.ram.percent)
Check 'ram total plausible' ($s.ram.totalGb -ge 2 -and $s.ram.totalGb -le 1024) ("totalGb=" + $s.ram.totalGb)

# GPU: compare with nvidia-smi when present.
$smi = 'C:\Windows\System32\nvidia-smi.exe'
if (Test-Path $smi) {
    $raw = & $smi --query-gpu=temperature.gpu,utilization.gpu,memory.used --format=csv,noheader 2>$null | Select-Object -First 1
    if ($raw) {
        $parts = $raw -split ',' | ForEach-Object { $_.Trim() }
        $temp = [double]$parts[0]
        $util = [double]($parts[1] -replace '%', '')
        $vram = [double]($parts[2] -replace ' MiB', '')
        $g = $s.gpu
        if ($null -ne $g.tempC) {
            Check 'gpu temp vs nvidia-smi' ([math]::Abs($g.tempC - $temp) -le 3) ("pulse=$($g.tempC) smi=$temp")
        } else { Check 'gpu temp present' $false 'pulse reported null' }
        if ($null -ne $g.percent) {
            Check 'gpu util vs nvidia-smi' ([math]::Abs($g.percent - $util) -le 10) ("pulse=$($g.percent) smi=$util")
        } else { Check 'gpu util present' $false 'pulse reported null' }
        if ($null -ne $g.vramUsedMb) {
            Check 'vram vs nvidia-smi' ([math]::Abs($g.vramUsedMb - $vram) -le 256) ("pulse=$($g.vramUsedMb)MiB smi=$vram")
        }
    } else { Info 'nvidia-smi' 'no output, skipped GPU cross-check' }
} else { Info 'nvidia-smi' 'not available, skipped GPU cross-check' }

# ACPI thermal zone: compare against the PDH counter via Get-Counter.
try {
    $sample = (Get-Counter '\Thermal Zone Information(*)\Temperature' -ErrorAction Stop).CounterSamples | Select-Object -First 1
    if ($sample -and $null -ne $s.temperatures.sysC) {
        $expected = $sample.CookedValue - 273.15
        Check 'ACPI temp vs counter' ([math]::Abs($s.temperatures.sysC - $expected) -le 6) ("pulse=$($s.temperatures.sysC) counter=$([math]::Round($expected,1))")
    } elseif (-not $sample) { Info 'ACPI temperature' 'counter unavailable' }
} catch { Info 'ACPI temperature' 'counter unavailable' }

# CPU package temperature is optional (requires the PawnIO helper).
if ($null -eq $s.temperatures.cpuPackageC) {
    Info 'CPU package temperature' 'unavailable (enable the PawnIO helper in the tray menu)'
} else {
    Check 'cpu temp plausible' ($s.temperatures.cpuPackageC -ge 15 -and $s.temperatures.cpuPackageC -le 115) ("cpuPackageC=" + $s.temperatures.cpuPackageC)
    Info 'CPU temp source' $s.temperatures.cpuSource
}

Info 'adapters' (($diag.adapters | ForEach-Object { $_.name }) -join '; ')
Info 'sample timings (us)' ("first=" + $diag.timingsUs.sample1 + " second=" + $diag.timingsUs.sample2 + " third=" + $diag.timingsUs.sample3)
Remove-Item $out -ErrorAction SilentlyContinue

if ($script:fail -gt 0) {
    Write-Host "`n$($script:fail) check(s) failed." -ForegroundColor Red
    exit 1
}
Write-Host "`nAll sensor checks passed." -ForegroundColor Green
exit 0
