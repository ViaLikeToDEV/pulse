# Build the portable, toolchain-free Pulse kit from an already-built exe.
#
# This script never compiles anything, never downloads anything and never calls
# node/cargo/rustup. It copies the existing executable plus the installer,
# uninstaller, docs and licenses into a folder and zips it.
#
#   package.cmd
#   package.cmd -Exe C:\path\to\pulse.exe
#   package.cmd -Version 0.1.0
#
# Output:
#   dist\pulse-<version>-windows-x64\      (folder you can copy to a USB stick)
#   dist\pulse-<version>-windows-x64.zip   (same folder, zipped)

[CmdletBinding()]
param(
    [string]$Exe,
    [string]$OutDir,
    [string]$Version
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot

function Fail([string]$Message) {
    Write-Host ''
    Write-Host "package: $Message" -ForegroundColor Red
    Write-Host ''
    exit 1
}

if (-not $Exe) {
    foreach ($candidate in @(
        (Join-Path $repo 'dist\pulse.exe'),
        (Join-Path $repo 'target\x86_64-pc-windows-gnu\release\pulse.exe')
    )) {
        if (Test-Path -LiteralPath $candidate) { $Exe = $candidate; break }
    }
}
if (-not $Exe -or -not (Test-Path -LiteralPath $Exe)) {
    Fail @'
No prebuilt pulse.exe was found.

This script only packages an existing binary. It does not build Pulse and needs
no Node.js, Rust or Visual Studio.

Run it on a machine that already has dist\pulse.exe, or pass one explicitly:
    package.cmd -Exe C:\path\to\pulse.exe

To build Pulse from source on a developer machine, see bootstrap.cmd and
build.cmd in the repository README.
'@
}

$Exe = (Resolve-Path -LiteralPath $Exe).Path
if (-not $OutDir) { $OutDir = Join-Path $repo 'dist' }
$OutDir = [IO.Path]::GetFullPath($OutDir)

# The kit targets 64-bit Windows, so refuse to package a non-AMD64 image.
$stream = [IO.File]::OpenRead($Exe)
try {
    $reader = New-Object IO.BinaryReader($stream)
    $stream.Position = 0x3C
    $peOffset = $reader.ReadInt32()
    $stream.Position = $peOffset + 4
    $machine = $reader.ReadUInt16()
} finally {
    $stream.Dispose()
}
if ($machine -ne 0x8664) {
    Fail ("'{0}' is not an x64 executable (PE machine 0x{1:X4})." -f $Exe, $machine)
}

# Prove the binary actually runs and read its version, unless -Version was given.
$raw = (& $Exe --version 2>&1 | Out-String).Trim()
if ($raw -notmatch '^pulse\s+(\S+)$') {
    Fail ("'{0} --version' did not print 'pulse <version>'; got: {1}" -f $Exe, $raw)
}
$exeVersion = $Matches[1]
if ($VerbosePreference -ne 'SilentlyContinue') { Write-Host "Binary reports pulse $exeVersion" }
if (-not $Version) { $Version = $exeVersion }

$name = "pulse-$Version-windows-x64"
$stage = Join-Path $OutDir $name
$zip = Join-Path $OutDir "$name.zip"

New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage -Force | Out-Null

Copy-Item -LiteralPath $Exe -Destination (Join-Path $stage 'pulse.exe') -Force

$required = @(
    @{ Source = 'install.cmd';      Destination = 'install.cmd' },
    @{ Source = 'uninstall.cmd';    Destination = 'uninstall.cmd' },
    @{ Source = 'LICENSE';          Destination = 'LICENSE' },
    @{ Source = 'NOTICE';           Destination = 'NOTICE' },
    @{ Source = 'docs\INSTALL.md';  Destination = 'INSTALL.txt' },
    @{ Source = 'assets\pawnio\COPYING'; Destination = 'COPYING.PawnIO' }
)
foreach ($item in $required) {
    $source = Join-Path $repo $item.Source
    if (-not (Test-Path -LiteralPath $source)) { Fail "Missing required file: $source" }
    Copy-Item -LiteralPath $source -Destination (Join-Path $stage $item.Destination) -Force
}

$hash = (Get-FileHash -LiteralPath (Join-Path $stage 'pulse.exe') -Algorithm SHA256).Hash
Set-Content -LiteralPath (Join-Path $stage 'pulse.exe.sha256') -Value ("{0}  pulse.exe" -f $hash) -Encoding ASCII

if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -LiteralPath $stage -DestinationPath $zip -CompressionLevel Optimal

$size = (Get-Item -LiteralPath $zip).Length
Write-Host ''
Write-Host "Portable kit ready - no build tools were used."
Write-Host "  folder: $stage"
Write-Host "  zip:    $zip ($("{0:N0}" -f $size) bytes)"
Write-Host "  sha256: $hash"
Write-Host ''
Write-Host "Copy the zip to a 64-bit Windows 10/11 machine, extract it and run install.cmd"
Write-Host "(optional: install.cmd /startup to start Pulse at sign-in)."
