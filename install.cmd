@echo off
setlocal
set "ROOT=%~dp0"
if not exist "%ROOT%dist\pulse.exe" (
  echo dist\pulse.exe not found. Run build.cmd first.
  exit /b 1
)
set "DEST=%LOCALAPPDATA%\PulseOverlay"
if not exist "%DEST%" mkdir "%DEST%"
copy /y "%ROOT%dist\pulse.exe" "%DEST%\pulse.exe" >nul
if errorlevel 1 exit /b 1
echo Installed to %DEST%\pulse.exe
start "" "%DEST%\pulse.exe"
exit /b 0
