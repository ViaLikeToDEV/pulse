# Exercises uninstall.cmd against a fake install with stubbed system tools.
# Exit code 0 = all checks pass. The stubs prevent real registry, scheduled
# task, process and elevation changes; only the fake install folder is touched.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\verify-uninstall.ps1 [-Keep]

[CmdletBinding()]
param([switch]$Keep)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$uninstaller = Join-Path $Root 'uninstall.cmd'
if (-not (Test-Path $uninstaller)) { throw 'uninstall.cmd not found' }

$script:fail = 0
function Check($name, $ok, $detail) {
    if ($ok) { Write-Host ("PASS  {0,-32} {1}" -f $name, $detail) }
    else { Write-Host ("FAIL  {0,-32} {1}" -f $name, $detail); $script:fail++ }
}
function Info($name, $detail) { Write-Host ("INFO  {0,-32} {1}" -f $name, $detail) }

$tempRoot = Join-Path $env:TEMP ('pulse-uninstall-verify-' + [guid]::NewGuid().ToString('N'))
$stub = Join-Path $tempRoot 'stub tools'
$fakeLocal = Join-Path $tempRoot 'Local AppData'
$fakeTemp = Join-Path $tempRoot 'Fake Temp'
$logPath = Join-Path $tempRoot 'commands.log'
$stateDir = Join-Path $tempRoot 'state'
$workDir = Join-Path $tempRoot 'work'
$dest = Join-Path $fakeLocal 'PulseOverlay'
$helper = Join-Path $fakeTemp 'pulse-uninstall-helper.cmd'
$marker = Join-Path $fakeTemp 'pulse-uninstall-error.txt'
$saved = @{}

function Write-Stub([string]$Name, [string]$Body) {
    $text = $Body -replace "`r`n", "`n" -replace "`n", "`r`n"
    [IO.File]::WriteAllText((Join-Path $stub $Name), $text, [Text.Encoding]::ASCII)
}
function Reset-Test {
    Remove-Item -LiteralPath $dest -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $helper, $marker, $logPath -Force -ErrorAction SilentlyContinue
    Get-ChildItem -LiteralPath $stateDir -Force -ErrorAction SilentlyContinue | Remove-Item -Force -Recurse -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force -Path $stateDir | Out-Null
}
function New-FakeInstall {
    param([switch]$WithUninstaller)
    New-Item -ItemType Directory -Force -Path (Join-Path $dest 'logs') | Out-Null
    $exe = Join-Path $Root 'dist\pulse.exe'
    if (Test-Path -LiteralPath $exe) { Copy-Item -LiteralPath $exe -Destination (Join-Path $dest 'pulse.exe') }
    Set-Content -LiteralPath (Join-Path $dest 'settings.json') -Value '{"schemaVersion":1}' -Encoding ASCII
    Set-Content -LiteralPath (Join-Path $dest 'logs\pulse.log') -Value 'log line' -Encoding ASCII
    if ($WithUninstaller) { Copy-Item -LiteralPath $uninstaller -Destination (Join-Path $dest 'uninstall.cmd') -Force }
}
function Invoke-Uninstaller {
    param([string]$Path, [string]$WorkDir)
    # Use a child cmd process so this PowerShell session never holds the fake
    # install folder as its current directory (that would block deletion).
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $env:ComSpec
    $psi.Arguments = '/d /c ""' + $Path + '""'
    $psi.WorkingDirectory = $WorkDir
    $psi.UseShellExecute = $false
    $proc = [System.Diagnostics.Process]::Start($psi)
    $proc.WaitForExit()
    return $proc.ExitCode
}
function Wait-For {
    param([scriptblock]$Condition, [int]$TimeoutSeconds = 20)
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        if (& $Condition) { return $true }
        Start-Sleep -Milliseconds 250
    }
    return [bool](& $Condition)
}
function Get-LogLines {
    if (Test-Path -LiteralPath $logPath) { return @(Get-Content -LiteralPath $logPath) }
    return @()
}
function Get-LineIndex {
    param($Lines, [string]$Pattern)
    for ($i = 0; $i -lt $Lines.Count; $i++) {
        if ($Lines[$i] -match $Pattern) { return $i }
    }
    return -1
}

$saved = @{
    PATH = $env:PATH; LOCALAPPDATA = $env:LOCALAPPDATA; TEMP = $env:TEMP; TMP = $env:TMP
    STUB_LOG = $env:STUB_LOG; STUB_STATE = $env:STUB_STATE
    STUB_KILL_FAILS = $env:STUB_KILL_FAILS; STUB_DELETE_FAILS = $env:STUB_DELETE_FAILS
    STUB_REG_DELETE_FAILS = $env:STUB_REG_DELETE_FAILS; PULSE_UNINSTALL_SELF = $env:PULSE_UNINSTALL_SELF
}

try {
    New-Item -ItemType Directory -Force -Path $stub, $fakeLocal, $fakeTemp, $stateDir, $workDir | Out-Null

    Write-Stub 'schtasks.cmd' @'
@echo off
>>"%STUB_LOG%" echo schtasks %*
echo %* | find /i "Query" >nul && goto query
echo %* | find /i "Delete" >nul && goto delete
exit /b 0
:query
if exist "%STUB_STATE%\task" exit /b 0
exit /b 1
:delete
if "%STUB_DELETE_FAILS%"=="1" exit /b 1
del /f /q "%STUB_STATE%\task" >nul 2>&1
exit /b 0
'@
    Write-Stub 'taskkill.cmd' @'
@echo off
>>"%STUB_LOG%" echo taskkill %*
if "%STUB_KILL_FAILS%"=="1" exit /b 0
> "%STUB_STATE%\pulse" echo 0
exit /b 0
'@
    Write-Stub 'tasklist.cmd' @'
@echo off
>>"%STUB_LOG%" echo tasklist %*
set "RUNNING=0"
if exist "%STUB_STATE%\pulse" set /p RUNNING=<"%STUB_STATE%\pulse"
if not "%RUNNING%"=="1" goto none
echo pulse.exe                    1234 Console                    1     12,345 K
exit /b 0
:none
echo INFO: No tasks are running which match the specified criteria.
exit /b 0
'@
    Write-Stub 'reg.cmd' @'
@echo off
>>"%STUB_LOG%" echo reg %*
echo %* | find /i "Query" >nul && goto query
echo %* | find /i "Delete" >nul && goto delete
exit /b 0
:query
if exist "%STUB_STATE%\run" exit /b 0
exit /b 1
:delete
if "%STUB_REG_DELETE_FAILS%"=="1" exit /b 1
del /f /q "%STUB_STATE%\run" >nul 2>&1
exit /b 0
'@
    Write-Stub 'powershell.cmd' @'
@echo off
>>"%STUB_LOG%" echo powershell %*
exit /b 0
'@

    $env:PATH = "$stub;$($saved.PATH)"
    $env:LOCALAPPDATA = $fakeLocal
    $env:TEMP = $fakeTemp
    $env:TMP = $fakeTemp
    $env:STUB_LOG = $logPath
    $env:STUB_STATE = $stateDir
    $env:STUB_KILL_FAILS = '0'
    $env:STUB_DELETE_FAILS = '0'
    $env:STUB_REG_DELETE_FAILS = '0'
    Remove-Item Env:\PULSE_UNINSTALL_SELF -ErrorAction SilentlyContinue

    foreach ($tool in @('schtasks', 'taskkill', 'tasklist', 'reg', 'powershell')) {
        $resolved = (& cmd.exe /c "where $tool" 2>$null | Select-Object -First 1)
        if ($resolved) { $resolved = $resolved.Trim() }
        $expected = Join-Path $stub "$tool.cmd"
        $resolvedFull = if ($resolved) { (Get-Item -LiteralPath $resolved).FullName } else { '' }
        $expectedFull = (Get-Item -LiteralPath $expected).FullName
        if ($resolvedFull -ine $expectedFull) {
            throw "stub for $tool is not first on PATH (got '$resolvedFull', expected '$expectedFull')"
        }
    }

    # 1. Run from the kit folder: folder/helper removal and command ordering.
    Write-Host "`n1. Kit-context cleanup" -ForegroundColor Cyan
    Reset-Test
    Set-Content -LiteralPath (Join-Path $stateDir 'pulse') -Value '1' -Encoding ASCII
    Set-Content -LiteralPath (Join-Path $stateDir 'task') -Value 'x' -Encoding ASCII
    Set-Content -LiteralPath (Join-Path $stateDir 'run') -Value 'x' -Encoding ASCII
    New-FakeInstall -WithUninstaller
    $code = Invoke-Uninstaller $uninstaller $workDir
    Check 'exit code 0' ($code -eq 0) "exit=$code"
    $cleaned = Wait-For { -not (Test-Path -LiteralPath $dest) -and -not (Test-Path -LiteralPath $helper) } 15
    Check 'folder and helper removed' $cleaned ("dest=$(Test-Path -LiteralPath $dest) helper=$(Test-Path -LiteralPath $helper)")
    Check 'autostart value removed' (-not (Test-Path -LiteralPath (Join-Path $stateDir 'run'))) 'HKCU Run value deleted'
    Check 'scheduled task removed' (-not (Test-Path -LiteralPath (Join-Path $stateDir 'task'))) 'task deleted'
    Check 'no error marker on success' (-not (Test-Path -LiteralPath $marker)) $marker
    $log = Get-LogLines
    $end = Get-LineIndex $log '^schtasks .*/End'
    $kill = Get-LineIndex $log '^taskkill '
    $delete = Get-LineIndex $log '^schtasks .*/Delete'
    $regDelete = Get-LineIndex $log '^reg .*Delete'
    Check 'task stopped before kill' ($end -ge 0 -and $kill -gt $end) "End=$end taskkill=$kill"
    Check 'task deleted after stop' ($delete -gt $kill) "taskkill=$kill Delete=$delete"
    Check 'autostart delete invoked' ($regDelete -ge 0) "reg delete line=$regDelete"

    # 2. Run the copy installed inside the install folder.
    Write-Host "`n2. Installed-copy cleanup" -ForegroundColor Cyan
    Reset-Test
    New-FakeInstall -WithUninstaller
    $code = Invoke-Uninstaller (Join-Path $dest 'uninstall.cmd') $dest
    Check 'exit code 0' ($code -eq 0) "exit=$code"
    $cleaned = Wait-For { -not (Test-Path -LiteralPath $dest) -and -not (Test-Path -LiteralPath $helper) } 15
    Check 'folder and helper removed' $cleaned ("dest=$(Test-Path -LiteralPath $dest) helper=$(Test-Path -LiteralPath $helper)")
    Check 'no error marker on success' (-not (Test-Path -LiteralPath $marker)) $marker

    # 3. Second run with nothing installed.
    Write-Host "`n3. Idempotent second run" -ForegroundColor Cyan
    Reset-Test
    $code = Invoke-Uninstaller $uninstaller $workDir
    Check 'exit code 0' ($code -eq 0) "exit=$code"
    $settled = Wait-For { -not (Test-Path -LiteralPath $dest) -and -not (Test-Path -LiteralPath $helper) } 10
    Check 'nothing recreated' ($settled -and -not (Test-Path -LiteralPath $dest) -and -not (Test-Path -LiteralPath $helper)) 'folder and helper absent'
    Check 'no error marker' (-not (Test-Path -LiteralPath $marker)) $marker

    # 4. Folder locked by another process: keep retrying, then leave the folder
    #    and a readable marker instead of claiming success.
    Write-Host "`n4. Locked folder reports failure" -ForegroundColor Cyan
    Reset-Test
    New-FakeInstall -WithUninstaller
    $locked = Join-Path $dest 'locked.bin'
    $stream = [IO.File]::Open($locked, [IO.FileMode]::Create, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    try {
        $code = Invoke-Uninstaller (Join-Path $dest 'uninstall.cmd') $dest
        Check 'exit code 0 (cleanup is async)' ($code -eq 0) "exit=$code"
        $finished = Wait-For { -not (Test-Path -LiteralPath $helper) } 25
        Check 'helper removed' $finished ("helper=$(Test-Path -LiteralPath $helper)")
        Check 'locked folder retained' (Test-Path -LiteralPath $dest) ("dest=$(Test-Path -LiteralPath $dest)")
        Check 'error marker written' (Test-Path -LiteralPath $marker) $marker
        if (Test-Path -LiteralPath $marker) {
            $text = Get-Content -LiteralPath $marker -Raw
            Check 'marker names the folder' ($text -match 'PulseOverlay') $text.Trim().Split("`n")[0]
        }
    } finally {
        $stream.Dispose()
    }
    Remove-Item -LiteralPath $dest -Recurse -Force -ErrorAction SilentlyContinue

    # 5. A pulse process that survives taskkill (the elevated bridge) must cause
    #    an elevation request before any cleanup happens.
    Write-Host "`n5. Surviving process requests elevation" -ForegroundColor Cyan
    Reset-Test
    New-FakeInstall
    Set-Content -LiteralPath (Join-Path $stateDir 'pulse') -Value '1' -Encoding ASCII
    Set-Content -LiteralPath (Join-Path $stateDir 'task') -Value 'x' -Encoding ASCII
    Set-Content -LiteralPath (Join-Path $stateDir 'run') -Value 'x' -Encoding ASCII
    $env:STUB_KILL_FAILS = '1'
    $code = Invoke-Uninstaller $uninstaller $workDir
    Check 'exit code 0 after spawning elevation' ($code -eq 0) "exit=$code"
    $log = Get-LogLines
    $ps = Get-LineIndex $log '^powershell '
    Check 'elevation requested' ($ps -ge 0) "powershell line=$ps"
    if ($ps -ge 0) {
        Check 'elevation uses RunAs' ($log[$ps] -match 'RunAs') $log[$ps]
        Check 'elevation passes /elevated' ($log[$ps] -match '/elevated') $log[$ps]
    }
    Check 'folder untouched before elevation' (Test-Path -LiteralPath $dest) ("dest=$(Test-Path -LiteralPath $dest)")
    Check 'task and autostart untouched' ((Test-Path -LiteralPath (Join-Path $stateDir 'run')) -and (Test-Path -LiteralPath (Join-Path $stateDir 'task'))) 'still present'
    Check 'helper not started' (-not (Test-Path -LiteralPath $helper)) ("helper=$(Test-Path -LiteralPath $helper)")
    $env:STUB_KILL_FAILS = '0'

    # 6. Static consistency with the app and with the packaged kit.
    Write-Host "`n6. Names and packaged kit" -ForegroundColor Cyan
    $startup = Get-Content -LiteralPath (Join-Path $Root 'src\startup.rs') -Raw
    $taskName = $null
    $runValue = $null
    if ($startup -match 'const TASK_NAME: &str = "([^"]+)"') { $taskName = $Matches[1] }
    if ($startup -match 'const RUN_VALUE: &str = "([^"]+)"') { $runValue = $Matches[1] }
    $source = Get-Content -LiteralPath $uninstaller -Raw
    Check 'task name matches app' ($taskName -and $source.Contains($taskName)) "TASK_NAME=$taskName"
    Check 'Run value matches app' ($runValue -and $source.Contains($runValue)) "RUN_VALUE=$runValue"

    $kit = Get-ChildItem -LiteralPath (Join-Path $Root 'dist') -Directory -Filter 'pulse-*-windows-x64' -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending | Select-Object -First 1
    if ($kit) {
        $kitUninstaller = Join-Path $kit.FullName 'uninstall.cmd'
        if (Test-Path -LiteralPath $kitUninstaller) {
            $sourceHash = (Get-FileHash -LiteralPath $uninstaller -Algorithm SHA256).Hash
            $kitHash = (Get-FileHash -LiteralPath $kitUninstaller -Algorithm SHA256).Hash
            Check 'kit uninstaller matches source' ($sourceHash -eq $kitHash) 'run package.cmd after editing'
        } else {
            Check 'kit contains uninstall.cmd' $false $kit.FullName
        }
    } else {
        Info 'kit parity' 'no dist kit present; skipped'
    }
} finally {
    foreach ($name in @('PATH', 'LOCALAPPDATA', 'TEMP', 'TMP', 'STUB_LOG', 'STUB_STATE',
            'STUB_KILL_FAILS', 'STUB_DELETE_FAILS', 'STUB_REG_DELETE_FAILS', 'PULSE_UNINSTALL_SELF')) {
        if ($null -eq $saved[$name]) { Remove-Item "Env:$name" -ErrorAction SilentlyContinue }
        else { Set-Item "Env:$name" $saved[$name] }
    }
    if ($Keep) { Write-Host "`nKept test files: $tempRoot" -ForegroundColor Yellow }
    else { Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue }
}

if ($script:fail -gt 0) {
    Write-Host "`n$($script:fail) uninstall check(s) failed." -ForegroundColor Red
    exit 1
}
Write-Host "`nUninstall checks passed." -ForegroundColor Green
exit 0
