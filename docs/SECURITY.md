# Security notes

## Privilege model

* **Overlay (`pulse.exe`, no arguments)** — runs at the user's normal integrity level.
  It has no `requireAdministrator` manifest, no service, no driver access, no injection into
  other processes, no network access and no auto-update.
* **Sensor bridge (`pulse.exe --bridge`)** — only started by a per-user logon scheduled task
  with highest privileges after an explicit one-time setup. It opens
  `\\?\GLOBALROOT\Device\PawnIO`, loads the signed `IntelMSR` module, reads two read-only MSRs
  (0x1A2, 0x1B1) once per second and writes a fixed 128-byte frame to
  `Local\PulseOverlay.Sensors.v1`. It never writes MSRs, renders UI, or touches the network.
* **Setup (`pulse.exe --enable-cpu-temp` / `--disable-cpu-temp`)** — launched with UAC
  (`ShellExecuteExW` verb `runas`). It only registers/removes the logon task and starts/stops the
  bridge. It does not install drivers; the user installs the signed PawnIO driver manually from
  the official site.
* **Uninstaller (`uninstall.cmd`)** — runs unelevated. It asks Task Scheduler to stop the bridge
  and requests UAC (`Start-Process -Verb RunAs`) only if a `pulse.exe` process remains after that,
  which happens only while the elevated CPU-temperature helper is running.

## Kernel driver

CPU package temperature cannot be read from user mode on Windows. Pulse uses
[PawnIO](https://pawnio.eu), a signed, scriptable kernel driver whose modules are signed and
restricted to whitelisted operations. It is the replacement recommended by LibreHardwareMonitor
for the vulnerable WinRing0 driver that Defender flags. Pulse does not bundle or install the
driver; it detects it and links the user to the official installer.

## IPC hardening

The shared-memory frame is read with a seqlock and validated for magic, version, size and age
(≤ 5 s). A malicious writer cannot cause memory unsafety in the overlay: fields are fixed-size
and all temperature values are range-checked before display.

The bridge creates the mapping with a fixed 128-byte size and never maps file contents. If the
default DACL prevents the unelevated reader, the bridge fails gracefully and the overlay shows
`—` rather than elevation.

## Other

* Settings are data-only JSON, loaded with `serde`; malformed files are backed up and replaced.
* No shell or command execution is performed from configuration or sensor data.
* `schtasks.exe` is invoked with fixed arguments, no shell, no window.
* Logs contain only lifecycle events and error strings, never sensor history.
* The executable is unsigned; SmartScreen may warn on first run. Build it yourself to avoid the
  Mark-of-the-Web.
