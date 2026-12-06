@echo off
setlocal EnableExtensions
set "DEST=%LOCALAPPDATA%\PulseOverlay"
set "HELPER=%TEMP%\pulse-uninstall-helper.cmd"
set "ERRFILE=%TEMP%\pulse-uninstall-error.txt"
set "TASK=PulseOverlay-SensorBridge"
set "FAIL=0"
set "ELEVATED="

rem Pulse uninstaller.
rem
rem Exit codes:
rem   0  cleanup started; the install folder is removed after this window closes
rem   1  cleanup could not start (helper copy failed) or elevation was cancelled
rem
rem Internal switches: /elevated (re-launched with UAC), /detached (cleanup helper).

if /i "%~1"=="/elevated" set "ELEVATED=1"
if /i "%~1"=="/detached" goto detached_cleanup

del /f /q "%ERRFILE%" >nul 2>&1

echo Stopping Pulse...
rem Stop the elevated CPU-temperature helper through Task Scheduler first. A
rem normal user token cannot kill that process, and a running bridge keeps
rem pulse.exe locked so the install folder cannot be deleted.
call schtasks /End /TN "%TASK%" >nul 2>&1
ping -n 2 127.0.0.1 >nul
call taskkill /IM pulse.exe /F >nul 2>&1
ping -n 2 127.0.0.1 >nul

call tasklist /FI "IMAGENAME eq pulse.exe" /NH 2>nul | find /i "pulse.exe" >nul
if errorlevel 1 goto stopped
ping -n 3 127.0.0.1 >nul
call tasklist /FI "IMAGENAME eq pulse.exe" /NH 2>nul | find /i "pulse.exe" >nul
if errorlevel 1 goto stopped

if defined ELEVATED (
  echo Warning: pulse.exe is still running after an elevated stop attempt.
  set "FAIL=1"
  goto stopped
)

echo Pulse is still running with administrator rights - requesting elevation...
set "PULSE_UNINSTALL_SELF=%~f0"
call powershell -NoProfile -ExecutionPolicy Bypass -Command "$ErrorActionPreference='Stop'; Start-Process -FilePath $env:PULSE_UNINSTALL_SELF -ArgumentList '/elevated' -Verb RunAs"
if not errorlevel 1 exit /b 0

echo Uninstall cancelled: administrator rights are required to stop the CPU temperature helper.
echo Right-click uninstall.cmd and choose "Run as administrator", then try again.
exit /b 1

:stopped
echo Removing autostart entry...
call reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v PulseOverlay /f >nul 2>&1
call reg query "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v PulseOverlay >nul 2>&1
if not errorlevel 1 goto autostart_failed
goto autostart_done
:autostart_failed
echo Warning: could not remove the autostart entry.
set "FAIL=1"
:autostart_done

echo Removing CPU temperature task (may require administrator)...
call schtasks /Delete /TN "%TASK%" /F >nul 2>&1
call schtasks /Query /TN "%TASK%" >nul 2>&1
if not errorlevel 1 goto task_failed
goto task_done
:task_failed
echo Warning: could not remove the CPU temperature task.
set "FAIL=1"
:task_done

copy /y "%~f0" "%HELPER%" >nul 2>&1
if errorlevel 1 goto helper_failed

echo Removing settings, logs and binaries...
echo Cleanup finished. The install folder is removed a moment after this window closes.
echo If it is still present, see "%ERRFILE%"
pushd "%TEMP%"
start "" /min cmd /c ""%HELPER%" /detached" & exit /b %FAIL%

:helper_failed
echo Could not prepare the cleanup helper in the temporary folder.
echo Close any other uninstall window and try again, or delete the install folder manually.
exit /b 1

:detached_cleanup
ping -n 3 127.0.0.1 >nul
pushd "%TEMP%"
for /l %%i in (1,1,10) do (
  if not exist "%DEST%" goto detached_done
  rmdir /s /q "%DEST%" >nul 2>&1
  ping -n 2 127.0.0.1 >nul
)
if not exist "%DEST%" goto detached_done
> "%ERRFILE%" echo Pulse could not remove:
>>"%ERRFILE%" echo   "%DEST%"
>>"%ERRFILE%" echo.
>>"%ERRFILE%" echo A Pulse process may still be running, or a file in the folder is locked.
>>"%ERRFILE%" echo Sign out of Windows, sign in again, then delete that folder.
>>"%ERRFILE%" echo If it still cannot be deleted, restart Windows and try again.
:detached_done
del /f /q "%~f0" >nul 2>&1
exit /b 0
