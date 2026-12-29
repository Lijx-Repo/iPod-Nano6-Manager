[CmdletBinding()]
param(
    [string]$Version = '1.3.0'
)

$ErrorActionPreference = 'Stop'
$guiRoot = $PSScriptRoot
$repoRoot = Split-Path -Parent $guiRoot
$releaseRoot = Join-Path $repoRoot 'release'
$packageName = "iPod-Nano-6-Manager-$Version-win-x64"
$zip = Join-Path $releaseRoot ($packageName + '.zip')
$extractRoot = Join-Path $guiRoot 'obj\verify-extracted'
$readmeName = -join @([char]0x4F7F, [char]0x7528, [char]0x8BF4, [char]0x660E, [char]0x2E, [char]0x6D, [char]0x64)

function Get-Sha256 {
    param([string]$Path)
    $sha = [Security.Cryptography.SHA256]::Create()
    $stream = [IO.File]::OpenRead($Path)
    try { return ([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-', '').ToLowerInvariant() }
    finally { $stream.Dispose(); $sha.Dispose() }
}

function Assert-PeX64 {
    param([string]$Path)
    $stream = [IO.File]::OpenRead($Path)
    $reader = New-Object IO.BinaryReader($stream)
    try {
        if ($reader.ReadUInt16() -ne 0x5A4D) { throw "Not MZ: $Path" }
        $stream.Position = 0x3C
        $peOffset = $reader.ReadUInt32()
        $stream.Position = $peOffset
        if ($reader.ReadUInt32() -ne 0x00004550) { throw "Missing PE signature: $Path" }
        $machine = $reader.ReadUInt16()
        if ($machine -ne 0x8664) { throw ("Expected x64 PE, got 0x{0:X4}: {1}" -f $machine, $Path) }
    } finally {
        $reader.Dispose()
        $stream.Dispose()
    }
}

if (-not (Test-Path -LiteralPath $zip)) { throw "Release ZIP not found: $zip" }
$resolvedGui = [IO.Path]::GetFullPath($guiRoot)
$resolvedExtractParent = [IO.Path]::GetFullPath((Split-Path -Parent $extractRoot))
if (-not $resolvedExtractParent.StartsWith($resolvedGui, [StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to clear extraction directory outside GUI workspace: $extractRoot"
}
if (Test-Path -LiteralPath $extractRoot) { Remove-Item -LiteralPath $extractRoot -Recurse -Force }
New-Item -ItemType Directory -Path $extractRoot -Force | Out-Null

Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::ExtractToDirectory($zip, $extractRoot)
$packageRoot = Join-Path $extractRoot $packageName
if (-not (Test-Path -LiteralPath $packageRoot)) { throw "ZIP does not contain expected top-level folder: $packageName" }

$manifestPath = Join-Path $packageRoot 'SHA256SUMS.txt'
$entries = @{}
foreach ($line in [IO.File]::ReadAllLines($manifestPath)) {
    if ($line -match '^([0-9a-f]{64})  (.+)$') { $entries[$Matches[2]] = $Matches[1] }
    elseif ($line.Trim()) { throw "Invalid SHA256SUMS line: $line" }
}
$packageFull = [IO.Path]::GetFullPath($packageRoot)
$actualFiles = @(Get-ChildItem -LiteralPath $packageRoot -Recurse -File | Where-Object { $_.Name -ne 'SHA256SUMS.txt' })
if ($entries.Count -ne $actualFiles.Count) { throw "Manifest count $($entries.Count) != extracted file count $($actualFiles.Count)" }
foreach ($file in $actualFiles) {
    $relative = $file.FullName.Substring($packageFull.Length + 1).Replace('\', '/')
    if (-not $entries.ContainsKey($relative)) { throw "File missing from manifest: $relative" }
    $hash = Get-Sha256 $file.FullName
    if ($hash -ne $entries[$relative]) { throw "SHA-256 mismatch: $relative" }
}

$expected = @(
    'iPod Nano 6 Manager.exe', 'build-info.txt', $readmeName, 'LICENSE.txt', 'NOTICE.md',
    'drivers/README.md', 'ipodkit/README.md', 'ipodkit/LICENSE.txt', 'ipodkit/NOTICE.md',
    'licenses/hashab-UNLICENSE.txt', 'licenses/MIT-upstream.txt',
    'ipodkit/licenses/hashab-UNLICENSE.txt', 'ipodkit/licenses/MIT-upstream.txt'
)
foreach ($tool in @('add', 'info', 'list', 'clear', 'remove', 'volume', 'check', 'edit', 'playlist')) {
    $expected += "ipodkit/ipodkit-$tool.exe"
}
foreach ($relative in $expected) {
    $path = Join-Path $packageRoot ($relative.Replace('/', '\'))
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Expected release file missing: $relative" }
    if ($relative.EndsWith('.exe')) { Assert-PeX64 $path }
}

$guiExe = Join-Path $packageRoot 'iPod Nano 6 Manager.exe'
$info = [IO.File]::ReadAllText((Join-Path $packageRoot 'build-info.txt'))
if ($info -notmatch ('SHA256: ([0-9a-f]{64})')) { throw 'build-info.txt has no GUI SHA-256' }
if ($Matches[1] -ne (Get-Sha256 $guiExe)) { throw 'GUI SHA-256 does not match build-info.txt' }

$diag = Join-Path $guiRoot 'obj\release-driver-diag.txt'
if (Test-Path -LiteralPath $diag) { Remove-Item -LiteralPath $diag -Force }
$process = Start-Process -FilePath $guiExe -ArgumentList @('--driver-diagnostics', ('"' + $diag + '"')) -Wait -PassThru -WindowStyle Hidden
if ($process.ExitCode -ne 0) { throw "Packaged GUI driver diagnostics failed with exit code $($process.ExitCode)" }
$diagText = [IO.File]::ReadAllText($diag)
if ($diagText -notmatch 'Process64Bit: True') { throw 'Driver diagnostics process is not 64-bit' }
if ($diagText -notmatch 'ScannedPresentUsbDevices: ([1-9][0-9]*)') { throw 'SetupAPI did not enumerate any USB devices' }
if ($diagText -notmatch 'UsbStorInfPath: .+\.+') { throw 'Windows inbox usbstor.inf was not found' }
if ($diagText -notmatch 'State: (Absent|Ready|UsbStorPending|NeedsUsbStor)') { throw 'Driver state is invalid' }

$zipHash = Get-Sha256 $zip
Write-Host ("VERIFY_RELEASE_OK: {0} files, ZIP SHA256 {1}" -f $actualFiles.Count, $zipHash)
Write-Host ("Driver diagnostics: {0}" -f (($diagText -split "`r?`n" | Where-Object { $_ -match '^(State|ScannedPresentUsbDevices|UsbStorInfPath|AppleInfPath):' }) -join '; '))
