@echo off
setlocal
set "ROOT=%~dp0"
set "CARGO_HOME=%ROOT%tools\cargo"
set "RUSTUP_HOME=%ROOT%tools\rustup"
set "MINGW="
for /d %%D in ("%RUSTUP_HOME%\toolchains\stable-*windows-gnu") do set "MINGW=%%~fD\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained"
set "ASBIN=%ROOT%tools\msys2-binutils\mingw64\bin"
set "PATH=%MINGW%;%ASBIN%;%CARGO_HOME%\bin;%PATH%"
"%CARGO_HOME%\bin\cargo.exe" build --release %*
if errorlevel 1 exit /b 1
if not exist "%ROOT%dist" mkdir "%ROOT%dist"
copy /y "%ROOT%target\x86_64-pc-windows-gnu\release\pulse.exe" "%ROOT%dist\pulse.exe" >nul
for %%A in ("%ROOT%\dist\pulse.exe") do echo Built dist\pulse.exe - %%~zA bytes
