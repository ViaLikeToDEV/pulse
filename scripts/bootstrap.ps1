# Bootstrap a self-contained, user-local build environment for Pulse.
#
# Installs (all inside ./tools, no administrator required):
#   * rustup + stable GNU toolchain (x86_64-pc-windows-gnu)
#   * GNU `as` for rustc's dlltool (MSYS2 binutils + runtime DLLs)
#   * the signed PawnIO IntelMSR module blob (fetched, not committed)
#
# Re-runnable: existing pieces are skipped.

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$Tools = Join-Path $Root 'tools'
$env:CARGO_HOME = Join-Path $Tools 'cargo'
$env:RUSTUP_HOME = Join-Path $Tools 'rustup'
New-Item -ItemType Directory -Force -Path $Tools, $env:CARGO_HOME, $env:RUSTUP_HOME | Out-Null

if (-not (Get-Command node -ErrorAction SilentlyContinue)) {
    throw 'Node.js is required for bootstrap downloads (it bypasses the Schannel issue).'
}

function Fetch([string]$mode, [string[]]$rest) {
    & node (Join-Path $PSScriptRoot 'fetch.mjs') $mode @rest
    if ($LASTEXITCODE -ne 0) { throw "download failed: $mode" }
}

$cargo = Join-Path $env:CARGO_HOME 'bin\cargo.exe'
if (-not (Test-Path $cargo)) {
    $rustupInit = Join-Path $Tools 'rustup-init.exe'
    if (-not (Test-Path $rustupInit)) { Fetch 'rustup' @($rustupInit) }
    Write-Host 'Installing Rust (stable GNU toolchain)...'
    & $rustupInit -y --profile minimal --default-host x86_64-pc-windows-gnu --no-modify-path
    if ($LASTEXITCODE -ne 0) { throw 'rustup-init failed' }
}

$toolchain = Get-ChildItem (Join-Path $env:RUSTUP_HOME 'toolchains') -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -like 'stable-*windows-gnu' } | Select-Object -First 1
if (-not $toolchain) { throw 'GNU Rust toolchain not found; delete tools\rustup and re-run bootstrap.' }
$selfContained = Join-Path $toolchain.FullName 'lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained'

$asPath = Join-Path $selfContained 'as.exe'
$asOk = Test-Path $asPath
if ($asOk) {
    & $asPath --version *> $null
    if ($LASTEXITCODE -ne 0) { $asOk = $false }
}
if (-not $asOk) {
    Write-Host 'Fetching GNU assembler (MSYS2 binutils) for dlltool...'
    $deps = Join-Path $Tools 'msys2-deps'
    New-Item -ItemType Directory -Force -Path $deps | Out-Null
    Fetch 'msys2' @($deps,
        'mingw-w64-x86_64-binutils',
        'mingw-w64-x86_64-gettext-runtime',
        'mingw-w64-x86_64-libwinpthread',
        'mingw-w64-x86_64-zlib',
        'mingw-w64-x86_64-zstd',
        'mingw-w64-x86_64-libiconv')
    foreach ($pkg in Get-ChildItem $deps -Filter '*.pkg.tar.zst') {
        $dest = Join-Path $deps $pkg.BaseName
        New-Item -ItemType Directory -Force -Path $dest | Out-Null
        & tar.exe -xf $pkg.FullName -C $dest
        if ($LASTEXITCODE -ne 0) { throw "cannot extract $($pkg.Name)" }
    }
    $binutils = Get-ChildItem $deps -Directory | Where-Object { $_.Name -like '*binutils*' } | Select-Object -First 1
    if (-not $binutils) { throw 'binutils package missing' }
    Copy-Item (Join-Path $binutils.FullName 'mingw64\bin\as.exe') $selfContained -Force
    Get-ChildItem $deps -Recurse -Filter '*.dll' | ForEach-Object {
        Copy-Item $_.FullName $selfContained -Force
    }
    Write-Host 'GNU assembler staged next to dlltool.'
}

$moduleDir = Join-Path $Root 'assets\pawnio'
$moduleFile = Join-Path $moduleDir 'IntelMSR.bin'
if (-not (Test-Path $moduleFile)) {
    Write-Host 'Fetching signed PawnIO IntelMSR module...'
    New-Item -ItemType Directory -Force -Path $moduleDir | Out-Null
    $zip = Join-Path $Tools 'pawnio-modules.zip'
    Fetch 'pawnio' @($zip)
    $extract = Join-Path $Tools 'pawnio-extract'
    New-Item -ItemType Directory -Force -Path $extract | Out-Null
    & tar.exe -xf $zip -C $extract
    if ($LASTEXITCODE -ne 0) { throw 'cannot extract PawnIO modules' }
    Copy-Item (Join-Path $extract 'IntelMSR.bin') $moduleFile -Force
    Copy-Item (Join-Path $extract 'COPYING') $moduleDir -Force
    Write-Host 'IntelMSR.bin staged (LGPL-2.1; see NOTICE).'
}

& $cargo --version
if ($LASTEXITCODE -ne 0) { throw 'cargo is not runnable' }
Write-Host ''
Write-Host 'Bootstrap complete. Next: build.cmd, then run dist\pulse.exe.'
