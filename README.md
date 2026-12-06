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
* **Display modes:** solid panel or a fully transparent text-only background, full rows or
  minimal `CPU 10%` readouts, and a one-line horizontal or stacked vertical arrangement.
* **10 style presets:** Classic (default, the original look), Midnight, Neon, Terminal, Carbon,
  Ocean, Sakura, Amber, Mono and Paper, with every style value editable in `settings.json`.
* **Lightweight:** a single ~2 MB executable written in Rust, using Win32 + Direct2D and
  `UpdateLayeredWindow`. No .NET, no Electron/WebView, no network access, no telemetry.

## Requirements

* Windows 10 1809+ and Windows 11, x64 (the same build runs on both).
* NVIDIA GPU for NVML readings (temperature, VRAM, utilization). Intel/AMD GPUs work through
  Windows PDH performance counters. CPU temperature is optional and needs the signed
  [PawnIO](https://pawnio.eu) driver (see below).
* **Runtime:** nothing beyond Windows itself - no Node.js, Rust, .NET, WebView, Visual C++
  redistributable or administrator rights. The prebuilt executable imports only Windows system
  DLLs.
* Build-time only (never needed to install or run a prebuilt copy): Node.js 18+ (used by the
  bootstrap downloader) and about 1 GB for the user-local Rust toolchain.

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
dist\pulse.exe                   :: run directly
install.cmd                      :: copy to %LOCALAPPDATA%\PulseOverlay and start
install.cmd /startup             :: same, plus start with Windows
install.cmd /no-start            :: copy only
uninstall.cmd                    :: stop helper/overlay, remove autostart/task/settings
```

Enable "Start with Windows" from the tray menu (per-user `HKCU\...\Run`, no admin).

### Install without building

Download `pulse-<version>-windows-x64.zip` from
[GitHub releases](https://github.com/ViaLikeToDEV/pulse/releases), extract it and run
`install.cmd`. No Node.js, Rust, Visual Studio or administrator rights are required; the package
contains the prebuilt executable plus `uninstall.cmd`. The releases also include a standalone
`pulse.exe` for the no-install path. See [docs/INSTALL.md](docs/INSTALL.md) for verification,
optional CPU-temperature setup and troubleshooting.

On a machine that already has `dist\pulse.exe`, the same kit can be produced without compiling
anything:

```bat
package.cmd      :: dist\pulse-<version>-windows-x64.zip (copy only)
```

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
(100/250/500/1000/2000/5000 ms), position presets and per-monitor moves, row toggles, display
modes (background, minimal, horizontal/vertical), 10 style presets, CPU-temperature helper,
start with Windows, settings, diagnostics, about, exit.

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
  "font": { "family": "Segoe UI", "sizeDip": 13.0, "weight": "semibold" },
  "display": { "background": true, "minimal": false, "orientation": "vertical" },
  "panel": { "cornerRadius": 8, "border": true, "borderColor": "#FFFFFF17",
             "borderWidth": 1.0, "gradient": false, "gradientColor": "#1A2330" },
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

### Display modes

All three are under tray → **Display** and in `settings.json`:

* `display.background` (default `true`) — draws the rounded panel, optional gradient and border.
  Set it to `false` for text-only output; the opacity setting still applies to the text.
* `display.minimal` (default `false`) — hides the bars and the temperature/VRAM detail column,
  leaving `LABEL VALUE` (for example `CPU 10%`). The CPU temperature, GPU temperature and VRAM
  row toggles only affect full mode.
* `display.orientation` — `"vertical"` (default, one metric per line) or `"horizontal"` (all
  metrics on one line). Full horizontal mode draws each metric as a compact tile; minimal
  horizontal mode is a single `CPU 10%   GPU 20%   RAM 30%` line.

### Style presets

Tray → **Style** offers ten built-in looks: **Classic** (the default and the original look),
Midnight, Neon, Terminal, Carbon, Ocean, Sakura, Amber, Mono and Paper. Selecting one writes its
colors, font family/weight, corner radius, border and optional gradient into the configuration;
it never changes the display mode, row set or position.

Every style value stays editable in `settings.json`: `colors`, `font.family`, `font.weight`
(`light`, `normal`, `semibold` or `bold`), and the `panel` block. Editing any style value makes
the tray show **Custom**; choosing a preset again restores that preset. Paper is a light theme
and looks best at 85–100 % opacity.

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
powershell -ExecutionPolicy Bypass -File scripts\verify-uninstall.ps1    # uninstall cleanup, stubbed tools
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
src/config.rs      settings schema, validation, load/save
src/theme.rs       built-in style presets
src/window.rs      Win32 window, message loop, tray menu, hotkeys, drag/config wiring
src/render.rs      Direct2D/DirectWrite -> DIB -> UpdateLayeredWindow
src/metrics.rs     CPU, RAM, NVML, PDH, DXGI, bridge reader
src/bridge.rs      elevated PawnIO/IntelMSR helper
src/startup.rs     autostart, PawnIO/task management, elevated setup
src/perf.rs        performance recorder + diagnostics
package.cmd        builds dist\pulse-<version>-windows-x64.zip from dist\pulse.exe
scripts/           bootstrap, packaging, verification, benchmark
docs/              install and performance guides
assets/pawnio/     fetched at build time (see NOTICE)
```

## License

MIT for Pulse. Third-party components and their licenses are listed in [NOTICE](NOTICE).
