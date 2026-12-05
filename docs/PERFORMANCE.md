# Performance notes

## Methodology

`pulse.exe --perf <seconds> --out report.json` runs the real overlay loop (window creation,
Direct2D renderer, timer, tray icon) and records:

* **firstFrameMs** — `GetProcessTimes` creation time to the first successful
  `UpdateLayeredWindow` call. This includes process start, D2D/DirectWrite initialization and
  the first paint, but not the later sensor priming.
* **avgTickUs** — mean wall-clock time of `Metrics::sample` + layout + repaint.
* **privateMB / workingSetMB** — `K32GetProcessMemoryInfo` at the end of the run.
* **cpuPercentOfOneCore** — process kernel+user time / process uptime.
* **gdiObjects / userObjects / handleCount** — leak detection.

`scripts\bench.ps1` wraps the mode and enforces the budgets.

## Budgets (release build)

| Metric | Budget |
| --- | --- |
| First frame | ≤ 350 ms |
| Average UI tick | ≤ 8 ms |
| Average sensor sample | ≤ 50 ms |
| Private memory (commit) | ≤ 80 MB |
| Working set | ≤ 110 MB |
| CPU, one core | ≤ 3 % |
| GDI objects | ≤ 64 |

## Measured result

Release build, 30-second self-test on this laptop (i5-12500H + RTX 3050 Laptop), 1000 ms rate,
default rows:

| Metric | Result |
| --- | --- |
| First frame | 95 ms |
| Average UI tick | 2.4 ms |
| Average sensor sample | 3.6 ms |
| Private memory (commit) | 64.1 MB |
| Private working set (Task Manager style) | 51.9 MB |
| Working set (total) | 86.7 MB |
| CPU, one core | 0.87 % |
| GDI / USER objects | 5 / 5 |
| Handles | 282 |
| Release executable | 0.53 MB |

Sensor sampling runs on a dedicated thread and publishes an immutable snapshot, so the UI
thread only copies a struct, rebuilds the layout and repaints. This isolates rare one-off
costs (the first NVML call after the discrete GPU sleeps can block for a few hundred
milliseconds) from the window's message loop. `--perf` reports both `avgTickUs` (UI) and
`avgSampleUs` (sensor thread).

Memory attribution (measured by disabling subsystems):

| Subsystem | Private memory |
| --- | --- |
| Base process + Win32 message loop | ~15 MB |
| Metrics stack (NVML + DXGI + PDH) | ~20 MB |
| DirectWrite font stack + D2D resources | ~15 MB |

NVML (GPU temperature/VRAM/utilization) and DirectWrite (crisp text) dominate. Dropping
either would cut 15–20 MB but also remove GPU temperatures or text quality; both are
deliberate trade-offs for this feature set.

## Sensor costs worth knowing

| Source | Cost | Notes |
| --- | --- | --- |
| CPU / RAM (`GetSystemTimes`, `GlobalMemoryStatusEx`) | microseconds | no admin |
| NVML temperature / utilization / memory | ~0.01–1 ms | utilization occasionally needs one retry while the dGPU is idle |
| NVML **power** (`nvmlDeviceGetPowerUsage`) | **can block ~470 ms** on an idle Optimus GPU | deliberately not polled; only for future opt-in |
| First NVML sample after GPU idle | up to ~500 ms (one-time) | performed during `Metrics::prime`, after the first frame |
| GPU Engine PDH (`\GPU Engine(*engtype_3D)`) | ~2 ms warm, first query ~500 ms | only used for the optional iGPU row, cached for 2 s |
| ACPI thermal zone PDH | < 2 ms | optional SYS row |
| PawnIO MSR read (bridge) | < 1 ms per second | separate helper process |

## Rendering

The overlay keeps a 32-bpp top-down DIB and one D2D DC render target for its lifetime; it
recreates the DIB only when the panel size changes. It repaints only when a rounded displayed
value, row set, DPI, scale, opacity, background/minimal/orientation state, style change or
click-through state changes, so an idle overlay at 1 s updates a handful of times per minute.
Gradient brushes are created only while a repaint is in progress.
