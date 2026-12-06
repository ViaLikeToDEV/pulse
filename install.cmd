@echo off
setlocal EnableExtensions

rem Pulse portable installer - copies a prebuilt pulse.exe, no build tools needed.
rem
rem Usage: install.cmd [/startup] [/no-start] [/help]
rem   /startup   also start Pulse when the user signs in (per-user HKCU Run entry)
rem   /no-start  copy the files only, do not launch Pulse
rem   /help      show this help

set "ROOT=%~dp0"
set "DEST=%LOCALAPPDATA%\PulseOverlay"
set "STARTUP="
set "NOSTART="

:parse
if "%~1"=="" goto after_parse
if /i "%~1"=="/?" goto usage
if /i "%~1"=="/help" goto usage
if /i "%~1"=="/startup" set "STARTUP=1"
if /i "%~1"=="/no-start" set "NOSTART=1"
shift
goto parse

:usage
echo Usage: install.cmd [/startup] [/no-start]
echo.
echo Installs the prebuilt Pulse overlay to %%LOCALAPPDATA%%\PulseOverlay.
echo No Node.js, Rust, Visual Studio or administrator rights are needed.
echo.
echo   /startup   also start Pulse when you sign in
echo   /no-start  copy the files only, do not start Pulse
exit /b 0

:after_parse

if /i "%PROCESSOR_ARCHITECTURE%"=="x86" if not defined PROCESSOR_ARCHITEW6432 (
  echo Pulse requires 64-bit Windows 10 ^(1809 or newer^) or Windows 11.
  exit /b 1
)

set "SRC="
if exist "%ROOT%pulse.exe" set "SRC=%ROOT%pulse.exe"
if not defined SRC if exist "%ROOT%dist\pulse.exe" set "SRC=%ROOT%dist\pulse.exe"
if not defined SRC (
  echo pulse.exe was not found next to this script or in dist\.
  echo.
  echo This installer only copies a prebuilt binary - it does not build Pulse.
  echo Download the portable kit from the Releases page, or place pulse.exe
  echo next to install.cmd and run it again.
  exit /b 1
)

echo Stopping any running Pulse...
taskkill /IM pulse.exe /F >nul 2>&1
ping -n 2 127.0.0.1 >nul

if not exist "%DEST%" mkdir "%DEST%" >nul 2>&1
if not exist "%DEST%" (
  echo Could not create "%DEST%".
  exit /b 1
)

echo Installing to %DEST% ...
copy /y "%SRC%" "%DEST%\pulse.exe" >nul 2>&1
if errorlevel 1 (
  ping -n 3 127.0.0.1 >nul
  copy /y "%SRC%" "%DEST%\pulse.exe" >nul 2>&1
)
if errorlevel 1 (
  echo Could not replace "%DEST%\pulse.exe" - close Pulse and try again.
  exit /b 1
)

if exist "%ROOT%uninstall.cmd" (
  copy /y "%ROOT%uninstall.cmd" "%DEST%\uninstall.cmd" >nul 2>&1
  if not exist "%DEST%\uninstall.cmd" echo Warning: could not copy uninstall.cmd to the install folder.
) else (
  echo Warning: uninstall.cmd is missing from this kit.
  echo Uninstalling later will need the copy from the release ZIP.
)

if defined STARTUP (
  echo Enabling start with Windows...
  start "" /wait "%DEST%\pulse.exe" --autostart on
  if errorlevel 1 echo Warning: could not enable start with Windows.
)

if defined NOSTART (
  echo Installed. Pulse was not started because /no-start was given.
  exit /b 0
)

echo Starting Pulse...
start "" "%DEST%\pulse.exe"
echo.
echo Installed. No build tools were used.
echo   overlay:   %DEST%\pulse.exe
echo   settings:  %DEST%\settings.json
echo   hotkeys:   Ctrl+Alt+L interactive, Ctrl+Alt+H show/hide, Ctrl+Alt+R reload
echo   uninstall: uninstall.cmd ^(also copied to the install folder^)
exit /b 0
