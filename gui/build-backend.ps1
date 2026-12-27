[CmdletBinding()]
param()

# Builds ipodkit natively on Windows with Rust (MSVC) and Visual Studio Build
# Tools. This script never invokes WSL, a Linux VM, or a cross compiler.
$ErrorActionPreference = 'Stop'
$guiRoot = $PSScriptRoot
$repoRoot = Split-Path -Parent $guiRoot
if (-not (Test-Path -LiteralPath (Join-Path $repoRoot 'Cargo.toml'))) {
    $vendoredRepo = Join-Path $repoRoot 'research-ipodkit'
    if (Test-Path -LiteralPath (Join-Path $vendoredRepo 'Cargo.toml')) { $repoRoot = $vendoredRepo }
}
if (-not (Test-Path -LiteralPath (Join-Path $repoRoot 'Cargo.toml'))) {
    throw "Cargo.toml was not found in the GUI parent directory: $repoRoot"
}
$backendRoot = Join-Path $guiRoot 'src\IpodGui\backend\win-x64'
$objectRoot = Join-Path $guiRoot 'obj'
$target = 'x86_64-pc-windows-msvc'
$tools = @('add', 'info', 'list', 'clear', 'remove', 'volume', 'check', 'edit', 'playlist')

$cargoCandidates = @(
    (Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'),
    (Join-Path $env:ProgramFiles 'Rust\bin\cargo.exe')
)
$cargo = $cargoCandidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (-not $cargo) {
    $command = Get-Command cargo.exe -ErrorAction SilentlyContinue
    if ($command) { $cargo = $command.Source }
}
if (-not $cargo) {
    throw 'Native Rust toolchain not found. Install rustup with the stable-x86_64-pc-windows-msvc toolchain, then run this script again.'
}

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path -LiteralPath $vswhere)) {
    throw 'Visual Studio Installer (vswhere.exe) was not found. Install Visual Studio Build Tools with the Desktop development with C++ workload.'
}
$vsPath = (& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or -not $vsPath) {
    throw 'MSVC C++ build tools were not found. In Visual Studio Installer, enable Desktop development with C++ (MSVC v143/v145 and a Windows SDK).'
}
$devCommand = Join-Path $vsPath 'VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path -LiteralPath $devCommand)) {
    throw "MSVC environment script was not found: $devCommand"
}

New-Item -ItemType Directory -Path $objectRoot -Force | Out-Null
New-Item -ItemType Directory -Path $backendRoot -Force | Out-Null
$batch = Join-Path $objectRoot 'native-backend-build.cmd'
$targetDir = Join-Path $repoRoot 'target'
$batchLines = @(
    '@echo off',
    ('call "{0}" >nul' -f $devCommand),
    'if errorlevel 1 exit /b 91',
    ('set "CARGO_TARGET_DIR={0}"' -f $targetDir),
    'set "RUSTFLAGS=-C target-feature=+crt-static"',
    ('cd /d "{0}"' -f $repoRoot),
    ('"{0}" build --release --locked --target {1} --bins' -f $cargo, $target)
)
Set-Content -LiteralPath $batch -Value $batchLines -Encoding ASCII

Write-Host 'Building native Windows ipodkit with Rust/MSVC (no WSL)...'
& $env:ComSpec /d /s /c "`"$batch`""
if ($LASTEXITCODE -ne 0) {
    throw "Native Windows ipodkit build failed with exit code $LASTEXITCODE."
}

$drop = Join-Path $targetDir "$target\release"
foreach ($tool in $tools) {
    $name = "ipodkit-$tool.exe"
    $source = Join-Path $drop $name
    if (-not (Test-Path -LiteralPath $source)) {
        throw "Native build did not produce $source"
    }
    if ((Get-Item -LiteralPath $source).Length -lt 100000) {
        throw "Native build output is unexpectedly small: $source"
    }
    $bytes = [IO.File]::ReadAllBytes($source)
    if ($bytes.Length -lt 2 -or $bytes[0] -ne 0x4d -or $bytes[1] -ne 0x5a) {
        throw "Build output is not a Windows PE executable: $source"
    }
    Copy-Item -LiteralPath $source -Destination (Join-Path $backendRoot $name) -Force
}

Write-Host ('NATIVE_BACKEND_BUILD_OK: {0} tools ({1})' -f $tools.Count, $target)
