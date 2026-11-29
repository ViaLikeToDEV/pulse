# Pulse

A tiny, fast resource-monitoring overlay for Windows — a replacement for the OMEN Gaming Hub
overlay without the ads, images, background services or heavy GUI.

```
+------------------------------------------+
| CPU  ██████░░░░  58%   71°C              |
| GPU  ███░░░░░░░  24%   52°C  2.0G        |
| RAM  ███████░░░  63%   10.0G             |
+------------------------------------------+
```

* **Metrics:** CPU %, GPU %, RAM %, GPU temperature, VRAM, optional CPU package temperature and
  ACPI system-zone temperature.
* **Click-through by default:** the mouse passes through the overlay. A hotkey or tray item
  unlocks it for dragging.
* **Flexible:** draggable position (persisted per monitor), opacity, 100–5000 ms update rate,
  per-row toggles, configurable colors/thresholds/hotkeys.
* **Lightweight:** a single ~2 MB executable written in Rust, using Win32 + Direct2D and
  `UpdateLayeredWindow`. No .NET, no Electron/WebView, no network access, no telemetry.

## Requirements

* Windows 10 1809+ / Windows 11, x64.
* NVIDIA GPU for NVML readings (temperature, VRAM, utilization). Intel/AMD GPUs work through
  Windows PDH performance counters. CPU temperature is optional and needs the signed
  [PawnIO](https://pawnio.eu) driver (see below).
* Build-time only: Node.js 18+ (used by the bootstrap downloader) and about 1 GB for the
  user-local Rust toolchain.

## Build

```bat
bootstrap.cmd    :: once: installs a user-local Rust GNU toolchain + build inputs (no admin)
build.cmd        :: release build -> dist\pulse.exe
```

The toolchain lives under `tools\` and never modifies the system. Everything else (GNU assembler
for `dlltool`, the signed PawnIO IntelMSR module) is staged by `bootstrap.cmd`.

If the GNU toolchain cannot link on your machine, install the MSVC Build Tools and run
`rustup default stable-x86_64-pc-windows-msvc`, then swap `x86_64-pc-windows-gnu` for
`x86_64-pc-windows-msvc` in `.cargo/config.toml` and `build.cmd`.

## Run / install

```bat
dist\pulse.exe            :: run directly
install.cmd               :: copy to %LOCALAPPDATA%\PulseOverlay and start
uninstall.cmd             :: stop, remove autostart/task/settings
```

Enable “Start with Windows” in the tray menu (per-user `HKCU\...\Run`, no admin).

## Controls

The overlay is **click-through by default**.

| Action | Default |
| --- | --- |
| Toggle click-through / interactive mode | `Ctrl+Alt+L` |
| Show / hide overlay | `Ctrl+Alt+H` |
| Reload settings | `Ctrl+Alt+R` |
| Drag the panel | Tray → *Drag position*, or `Ctrl+Alt+L`, then drag |
| Right-click menu | Right-click the panel while interactive, or right-click the tray icon |
| Settings file | Tray → *Open settings file* (`%LOCALAPPDATA%\PulseOverlay\settings.json`) |

Tray menu: show/hide, click-through, drag position, opacity (40/55/70/85/100 %), update rate
(100/250/500/1000/2000/5000 ms), position presets and per-monitor moves, row toggles,
CPU-temperature helper, start with Windows, settings, diagnostics, about, exit.

## Configuration

`%LOCALAPPDATA%\PulseOverlay\settings.json` is created on first run and is reloadable live.

```json
{
  "schemaVersion": 1,
  "pollMs": 1000,
  "opacity": 0.85,
  "clickThrough": true,
  "position": { "x": null, "y": null, "monitor": null, "margin": 16, "anchor": "top-right" },
  "scale": 1.0,
  "font": { "family": "Segoe UI", "sizeDip": 13.0 },
  "rows": { "cpu": true, "gpu": true, "igpu": false, "ram": true,
            "cpuTemp": true, "gpuTemp": true, "sysTemp": false, "vram": true },
  "colors": { "bg": "#0B0F14", "text": "#FFFFFF", "label": "#9AA4B2",
              "ok": "#4ADE80", "warn": "#FBBF24", "crit": "#F87171", "track": "#FFFFFF14" },
  "thresholds": { "utilWarn": 70, "utilCrit": 90, "tempWarn": 77, "tempCrit": 90 },
  "hotkeys": { "toggleClickThrough": "Ctrl+Alt+L", "toggleOverlay": "Ctrl+Alt+H",
               "reload": "Ctrl+Alt+R" },
  "startWithWindows": true,
  "cpuTempEnabled": true
}
```

Values are clamped on load; malformed files are backed up as `settings.bad.json`.

## CPU package temperature (optional)

Windows does not expose the CPU package temperature to user mode. Pulse uses the signed
[PawnIO](https://pawnio.eu) driver (the same class of driver used by LibreHardwareMonitor;
it replaces the vulnerable WinRing0 driver) through a small optional elevated helper:

1. Download and run `PawnIO_setup.exe` from <https://pawnio.eu> once (admin).
2. Tray → **CPU temperature → Enable CPU temperature…** (one UAC prompt).
3. Pulse registers a per-user logon task (`PulseOverlay-SensorBridge`) that starts the helper
   elevated without further prompts. It reads `IA32_TEMPERATURE_TARGET` (0x1A2) and
   `IA32_PACKAGE_THERM_STATUS` (0x1B1) and publishes one 128-byte frame per second through
   shared memory.

The overlay itself stays **unelevated** and keeps working when the helper is absent (CPU temp
shows `—`). Disable with *CPU temperature → Disable helper*; `uninstall.cmd` removes the task.

## Performance

Measured with `scripts\bench.ps1` (release build, i5-12500H + RTX 3050 Laptop, 1000 ms rate,
default rows):

| Metric | Result |
| --- | --- |
| First frame | 95 ms |
| Average UI tick | 2.4 ms |
| Average sensor sample | 3.6 ms |
| Private memory (commit) | 64 MB |
| Private working set | 52 MB (87 MB total working set) |
| CPU (one core) | 0.87 % |
| Release executable | 0.53 MB |

Most of the memory is the NVIDIA driver/NVML mapping (~20 MB) and the DirectWrite font stack
(~15 MB); the base overlay is ~15 MB. See [docs/PERFORMANCE.md](docs/PERFORMANCE.md) for
methodology and attribution.

## Verification scripts

```powershell
powershell -ExecutionPolicy Bypass -File scripts\verify-sensors.ps1      # vs nvidia-smi / PDH
powershell -ExecutionPolicy Bypass -File scripts\verify-clickthrough.ps1 # window flags + hit-test
powershell -ExecutionPolicy Bypass -File scripts\bench.ps1 30            # budgets
```

`pulse.exe --diagnose --out report.json` prints a machine-readable snapshot for support.

## Limitations

* **No exclusive-fullscreen support.** Pulse is a topmost layered window (no DLL injection), so
  it overlays the desktop and windowed/borderless games. Exclusive fullscreen is out of scope.
* CPU temperature requires the one-time PawnIO install and admin setup.
* The optional **iGPU row** uses the Windows GPU Engine performance counters. The first query
  can take up to ~0.5 s and instance churn at game launch may cost a few milliseconds; leave it
  off unless you need it.
* The executable is unsigned, so SmartScreen may warn on first run.
* No auto-update, no telemetry, no network calls.

## Layout

```
src/main.rs        mode dispatch (overlay, bridge, setup, diagnose, perf)
src/window.rs      Win32 window, message loop, tray menu, hotkeys, drag/config wiring
src/render.rs      Direct2D/DirectWrite -> DIB -> UpdateLayeredWindow
src/metrics.rs     CPU, RAM, NVML, PDH, DXGI, bridge reader
src/bridge.rs      elevated PawnIO/IntelMSR helper
src/startup.rs     autostart, PawnIO/task management, elevated setup
src/perf.rs        performance recorder + diagnostics
scripts/           bootstrap, verification, benchmark
assets/pawnio/     fetched at build time (see NOTICE)
```

## License

MIT for Pulse. Third-party components and their licenses are listed in [NOTICE](NOTICE).
