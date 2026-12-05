@echo off
setlocal EnableExtensions
set "DEST=%LOCALAPPDATA%\PulseOverlay"
set "HELPER=%TEMP%\pulse-uninstall-helper.cmd"

rem The detached helper only waits for this window to close, then removes the
rem folder. It runs from %TEMP% so the folder is not its working directory.
if /i "%~1"=="/detached" goto detached_cleanup

echo Stopping Pulse...
taskkill /IM pulse.exe /F >nul 2>&1
echo Removing autostart entry...
reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v PulseOverlay /f >nul 2>&1
echo Removing CPU temperature task (may require administrator)...
schtasks /Delete /TN "PulseOverlay-SensorBridge" /F >nul 2>&1

copy /y "%~f0" "%HELPER%" >nul 2>&1
echo Removing settings, logs and binaries...
echo Uninstalled. The install folder is removed a moment after this window closes.
echo If it is still present, delete: %DEST%
pushd "%TEMP%"
start "" /min cmd /c ""%HELPER%" /detached" & exit /b 0

:detached_cleanup
ping -n 3 127.0.0.1 >nul
pushd "%TEMP%"
for /l %%i in (1,1,10) do (
  if not exist "%DEST%" goto detached_done
  rmdir /s /q "%DEST%" >nul 2>&1
  ping -n 2 127.0.0.1 >nul
)
:detached_done
del /f /q "%~f0" >nul 2>&1
exit /b 0
