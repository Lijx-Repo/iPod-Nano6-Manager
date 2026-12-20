[CmdletBinding()]
param(
    [string]$WslDistribution = 'archlinux'
)

$ErrorActionPreference = 'Stop'
$guiRoot = $PSScriptRoot
$repoRoot = Split-Path -Parent $guiRoot
$backendRoot = Join-Path $guiRoot 'src\IpodGui\backend\win-x64'
$targetRoot = '/root/target-ipodkit-win/x86_64-pc-windows-gnu/release'
$tools = @('add', 'info', 'list', 'clear', 'remove', 'volume', 'check')

$windowsRepoPath = $repoRoot.Replace('\', '/')
$wslRepoPath = (& wsl.exe -d $WslDistribution -- wslpath -a $windowsRepoPath | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or -not $wslRepoPath.StartsWith('/')) {
    throw "Unable to resolve repository path in WSL distribution '$WslDistribution'."
}

$cargoCommand = @'
set -e
export CARGO_TARGET_DIR=/root/target-ipodkit-win
export CARGO_SOURCE_CRATES_IO_REPLACE_WITH=tuna
export CARGO_SOURCE_TUNA_REGISTRY=sparse+https://mirrors.tuna.tsinghua.edu.cn/crates.io-index/
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc
export AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar
cargo build --release --target x86_64-pc-windows-gnu
'@
$cargoCommand = "cd '$wslRepoPath'`n" + ($cargoCommand -replace "`r`n", "`n")
foreach ($tool in $tools) {
    $exeName = "ipodkit-$tool.exe"
    $cargoCommand += "`nx86_64-w64-mingw32-strip --strip-all '/root/target-ipodkit-win/x86_64-pc-windows-gnu/release/$exeName'"
    $cargoCommand += "`ncp '/root/target-ipodkit-win/x86_64-pc-windows-gnu/release/$exeName' '$wslRepoPath/gui/src/IpodGui/backend/win-x64/$exeName'"
}

New-Item -ItemType Directory -Path $backendRoot -Force | Out-Null
Write-Host "Building native Windows backends through WSL '$WslDistribution'..."
& wsl.exe -d $WslDistribution -- bash -lc $cargoCommand
if ($LASTEXITCODE -ne 0) {
    throw "Backend build failed with exit code $LASTEXITCODE."
}

foreach ($tool in $tools) {
    $path = Join-Path $backendRoot ("ipodkit-{0}.exe" -f $tool)
    if (-not (Test-Path -LiteralPath $path)) {
        throw "Backend build did not produce $path"
    }
}
Write-Host 'BACKEND_BUILD_OK'
