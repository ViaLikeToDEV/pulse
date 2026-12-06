# Installing Pulse without building it

Pulse is a single portable executable of about 0.5 MB. Installing it does **not**
require Node.js, Rust, Cargo, Visual Studio, the Windows SDK, an MSI package or
administrator rights. Those tools are only needed to compile Pulse from source.

## Requirements

* 64-bit Windows 10 (1809 or newer) or Windows 11 - the same x64 build runs on both.
* About 2 MB of disk space.
* NVIDIA GPU for temperature, VRAM and NVML utilization readings (optional;
  Intel and AMD GPUs work through Windows performance counters).
* Administrator rights only for the optional CPU package temperature feature
  (PawnIO driver, installed separately).

Pulse uses only Win32, Direct2D, DirectWrite, DXGI and PDH APIs that are present in
both Windows 10 and Windows 11; there is no OS-specific build or download.

## Option A - portable kit (recommended)

1. Download `pulse-<version>-windows-x64.zip` from the
   [GitHub releases](https://github.com/ViaLikeToDEV/pulse/releases).
2. If Windows marked the download, unblock it before extracting:
   right-click the ZIP -> **Properties** -> **Unblock** -> **OK**, or from
   PowerShell:

   ```powershell
   Unblock-File .\pulse-0.1.0-windows-x64.zip
   ```

3. Extract the ZIP and open the folder.
4. Double-click `install.cmd`.

`install.cmd` copies `pulse.exe` and `uninstall.cmd` to
`%LOCALAPPDATA%\PulseOverlay` and starts the overlay. A tray icon appears; the
panel is click-through by default.

Optional switches:

```bat
install.cmd /startup     :: also start Pulse when you sign in
install.cmd /no-start    :: copy the files without launching Pulse
install.cmd /?           :: show help
```

Nothing is written outside `%LOCALAPPDATA%\PulseOverlay` unless `/startup` is
used, which adds one per-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
value.

## Option B - run the exe directly (no install)

Copy `pulse.exe` anywhere (a USB stick, a folder of your choice) and run it. Use the
standalone `pulse.exe` release asset or the copy inside the ZIP.
Settings, logs and position data are stored in
`%LOCALAPPDATA%\PulseOverlay\settings.json` regardless of where the executable
lives. To start with Windows, use tray -> **Start with Windows**.

## Option C - build a kit from a source checkout

On a machine that already has the built binary (`dist\pulse.exe`):

```bat
package.cmd
```

This creates `dist\pulse-<version>-windows-x64.zip` and the matching folder. The
script only copies the existing binary; it never compiles anything and needs no
Node.js or Rust. To rebuild Pulse from source instead, see `bootstrap.cmd` and
`build.cmd` in the repository README.

## Verify the install

```powershell
& "$env:LOCALAPPDATA\PulseOverlay\pulse.exe" --version
& "$env:LOCALAPPDATA\PulseOverlay\pulse.exe" --diagnose
```

The first command prints `pulse 0.1.0`. The diagnostics print a JSON snapshot of
CPU, GPU, memory and temperature readings.

Check the SHA-256 of the executable (release notes list the same value):

```powershell
Get-FileHash .\pulse.exe -Algorithm SHA256
```

## Optional: CPU package temperature

Windows does not expose the CPU package temperature to user mode. Pulse reads it
through the signed [PawnIO](https://pawnio.eu) driver:

1. Install PawnIO once from <https://pawnio.eu> (administrator).
2. Tray -> **CPU temperature** -> **Enable CPU temperature...** and accept the
   UAC prompt.

Pulse registers a per-user logon task (`PulseOverlay-SensorBridge`) for the
elevated helper. The overlay itself stays unelevated and works without it (CPU
temperature shows `-`).

## Uninstall

Run `uninstall.cmd` from the extracted kit, or run
`%LOCALAPPDATA%\PulseOverlay\uninstall.cmd` (the installer copies it there).
It stops the overlay, asks Task Scheduler to stop and remove the optional sensor
task, removes the autostart entry and deletes
`%LOCALAPPDATA%\PulseOverlay` (including `settings.json`). No administrator prompt
is normally needed.

If the elevated CPU temperature helper cannot be stopped, the uninstaller asks for
administrator rights (UAC) before removing anything; cancelling that prompt leaves
the files and settings in place. The folder is removed a moment after the window
closes. If it is still present, read `%TEMP%\pulse-uninstall-error.txt`, sign out of
Windows and back in (the uninstaller removes those first), then delete
the folder.

## Troubleshooting

**SmartScreen / "Windows protected your PC"** - the executable is not code
signed. Choose **More info** -> **Run anyway**, or unblock the ZIP before
extracting. The source is public and each release lists the executable SHA-256.

**Antivirus warning** - unsigned Rust binaries with low reputation sometimes
trigger heuristics. The executable has no network access, no telemetry and no
updater.

**"pulse.exe was not found next to this script"** - you are running a copy of
`install.cmd` without the binary. Extract the whole ZIP (or the whole
repository) and run `install.cmd` from there.

**"Could not replace pulse.exe"** - close Pulse (tray -> **Exit**) and run
`install.cmd` again.

**Uninstall left the folder behind** - a locked file or a still-running CPU
temperature helper can block deletion. Read `%TEMP%\pulse-uninstall-error.txt`,
sign out of Windows and back in, then delete `%LOCALAPPDATA%\PulseOverlay`. If the
sensor task is still listed, run `uninstall.cmd` again as administrator.

**No overlay visible** - check the notification area for the tray icon; the
overlay may be positioned on another monitor or off-screen. Delete the
`position` block in `%LOCALAPPDATA%\PulseOverlay\settings.json` and press
`Ctrl+Alt+R`, or use tray -> **Position**.

**CPU temperature shows "-"** - install PawnIO and enable the helper as
described above. The rest of the overlay works without it.

**32-bit Windows** - not supported; Pulse requires x64.
