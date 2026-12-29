[CmdletBinding()]
param(
    [switch]$Clean,
    [switch]$BuildBackend,
    [switch]$Package
)

$ErrorActionPreference = 'Stop'
$guiRoot = $PSScriptRoot
$repoRoot = Split-Path -Parent $guiRoot
if (-not (Test-Path -LiteralPath (Join-Path $repoRoot 'Cargo.toml'))) {
    $vendoredRepo = Join-Path $repoRoot 'research-ipodkit'
    if (Test-Path -LiteralPath (Join-Path $vendoredRepo 'Cargo.toml')) { $repoRoot = $vendoredRepo }
}
$releaseBase = Split-Path -Parent $guiRoot
$sourceRoot = Join-Path $guiRoot 'src\IpodGui'
$backendRoot = Join-Path $sourceRoot 'backend\win-x64'
$objectRoot = Join-Path $guiRoot 'obj'
$distRoot = Join-Path $guiRoot 'dist\iPod Nano Manager'
$exeName = 'iPod Nano 6 Manager.exe'
$outputExe = Join-Path $distRoot $exeName
$csc = Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$version = '1.3.0'
# Windows PowerShell 5.1 reads BOM-less scripts as ANSI. Keep this script pure
# ASCII and construct the Chinese documentation filename from Unicode code points.
$readmeName = -join @([char]0x4F7F, [char]0x7528, [char]0x8BF4, [char]0x660E, [char]0x2E, [char]0x6D, [char]0x64)
$embeddedTools = @('add', 'info', 'list', 'clear', 'remove', 'volume', 'check')
$nativeTools = @('add', 'info', 'list', 'clear', 'remove', 'volume', 'check', 'edit', 'playlist')

function Assert-UnderPath {
    param([string]$Target, [string]$Root, [string]$Label)
    $resolvedParent = [IO.Path]::GetFullPath((Split-Path -Parent $Target))
    $resolvedRoot = [IO.Path]::GetFullPath($Root)
    if (-not $resolvedParent.StartsWith($resolvedRoot, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to modify a path outside ${Label}: $Target"
    }
}

function Compress-Gzip {
    param([string]$InputPath, [string]$OutputPath)
    $input = [IO.File]::OpenRead($InputPath)
    try {
        $output = [IO.File]::Create($OutputPath)
        try {
            $gzip = New-Object IO.Compression.GZipStream($output, [IO.Compression.CompressionLevel]::Optimal)
            try { $input.CopyTo($gzip) } finally { $gzip.Dispose() }
        } finally { $output.Dispose() }
    } finally { $input.Dispose() }
}

function Get-Sha256 {
    param([string]$Path)
    $sha = [Security.Cryptography.SHA256]::Create()
    $stream = [IO.File]::OpenRead($Path)
    try {
        return ([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-', '').ToLowerInvariant()
    } finally {
        $stream.Dispose()
        $sha.Dispose()
    }
}

if (-not (Test-Path -LiteralPath $csc)) {
    throw "Windows .NET Framework C# compiler was not found: $csc"
}

if ($BuildBackend) {
    & (Join-Path $guiRoot 'build-backend.ps1')
    if ($LASTEXITCODE -ne 0) { throw 'Native Windows ipodkit backend build failed.' }
}

if ($Clean) {
    foreach ($target in @($objectRoot, (Join-Path $guiRoot 'dist'))) {
        Assert-UnderPath $target $guiRoot 'GUI workspace'
        if (Test-Path -LiteralPath $target) { Remove-Item -LiteralPath $target -Recurse -Force }
    }
}

New-Item -ItemType Directory -Path $objectRoot -Force | Out-Null
New-Item -ItemType Directory -Path $distRoot -Force | Out-Null

foreach ($tool in $nativeTools) {
    $backend = Join-Path $backendRoot ("ipodkit-{0}.exe" -f $tool)
    if (-not (Test-Path -LiteralPath $backend)) {
        throw "Missing native Windows backend: $backend. Run .\build.ps1 -Clean -BuildBackend or place prebuilt backends under gui\src\IpodGui\backend\win-x64."
    }
    if ((Get-Item -LiteralPath $backend).Length -lt 100000) { throw "Backend is unexpectedly small: $backend" }
}

$resourceArguments = @()
foreach ($tool in $nativeTools) {
    $backend = Join-Path $backendRoot ("ipodkit-{0}.exe" -f $tool)
    $compressed = Join-Path $objectRoot ("backend.{0}.gz" -f $tool)
    Compress-Gzip -InputPath $backend -OutputPath $compressed
    if ($embeddedTools -contains $tool) {
        $resourceArguments += ("/resource:{0},backend.{1}.gz" -f $compressed, $tool)
    }
}

$sources = @(Get-ChildItem -LiteralPath $sourceRoot -Filter '*.cs' -File | Sort-Object Name | ForEach-Object { $_.FullName })
$compilerArguments = @(
    '/nologo',
    '/target:winexe',
    '/platform:x64',
    '/optimize+',
    '/debug-',
    ('/win32manifest:' + (Join-Path $sourceRoot 'app.manifest')),
    ('/out:' + $outputExe),
    '/r:System.dll',
    '/r:System.Core.dll',
    '/r:System.Drawing.dll',
    '/r:System.Windows.Forms.dll'
) + $resourceArguments + $sources

Write-Host 'Building native Windows GUI...'
& $csc @compilerArguments
if ($LASTEXITCODE -ne 0) { throw "C# compilation failed with exit code $LASTEXITCODE." }

Copy-Item -LiteralPath (Join-Path $guiRoot 'README.md') -Destination (Join-Path $distRoot $readmeName) -Force
$hash = Get-Sha256 -Path $outputExe
@(
    'iPod nano 6 Manager'
    ('Version: ' + $version)
    ('Built: ' + (Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz'))
    ('SHA256: ' + $hash)
    ''
    'Runtime: .NET Framework 4.x WinForms (Windows x64)'
    'Backends: native Windows ipodkit (Rust/MSVC, static CRT), embedded'
    'Drivers: inbox Microsoft USBSTOR with UAC-assisted selection; Apple driver not redistributed'
) | Set-Content -LiteralPath (Join-Path $distRoot 'build-info.txt') -Encoding UTF8

$sizeMb = (Get-Item -LiteralPath $outputExe).Length / 1MB
Write-Host ("BUILD_OK: {0} ({1:N1} MiB)" -f $outputExe, $sizeMb)
Write-Host ("SHA256: {0}" -f $hash)

if ($Package) {
    $releaseRoot = Join-Path $releaseBase 'release'
    $packageName = "iPod-Nano-6-Manager-$version-win-x64"
    $staging = Join-Path $releaseRoot $packageName
    $zip = Join-Path $releaseRoot ($packageName + '.zip')
    Assert-UnderPath $staging $releaseRoot 'release directory'
    if (Test-Path -LiteralPath $releaseRoot) {
        if (Test-Path -LiteralPath $staging) { Remove-Item -LiteralPath $staging -Recurse -Force }
        if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
    }
    New-Item -ItemType Directory -Path $staging -Force | Out-Null

    Copy-Item -LiteralPath $outputExe -Destination (Join-Path $staging $exeName)
    Copy-Item -LiteralPath (Join-Path $distRoot $readmeName) -Destination (Join-Path $staging $readmeName)
    Copy-Item -LiteralPath (Join-Path $distRoot 'build-info.txt') -Destination (Join-Path $staging 'build-info.txt')
    Copy-Item -LiteralPath (Join-Path $repoRoot 'LICENSE') -Destination (Join-Path $staging 'LICENSE.txt')
    Copy-Item -LiteralPath (Join-Path $repoRoot 'NOTICE.md') -Destination (Join-Path $staging 'NOTICE.md')
    $licenseRoot = Join-Path $staging 'licenses'
    New-Item -ItemType Directory -Path $licenseRoot -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $repoRoot 'third_party\hashab\LICENSE') -Destination (Join-Path $licenseRoot 'hashab-UNLICENSE.txt')
    Copy-Item -LiteralPath (Join-Path $repoRoot 'LICENSES\MIT-upstream.txt') -Destination (Join-Path $licenseRoot 'MIT-upstream.txt')

    $cliRoot = Join-Path $staging 'ipodkit'
    New-Item -ItemType Directory -Path $cliRoot -Force | Out-Null
    foreach ($tool in $nativeTools) {
        Copy-Item -LiteralPath (Join-Path $backendRoot ("ipodkit-{0}.exe" -f $tool)) -Destination $cliRoot
    }
    Copy-Item -LiteralPath (Join-Path $guiRoot 'IPODKIT_CLI_ZH.md') -Destination (Join-Path $cliRoot 'README.md')
    Copy-Item -LiteralPath (Join-Path $repoRoot 'LICENSE') -Destination (Join-Path $cliRoot 'LICENSE.txt')
    Copy-Item -LiteralPath (Join-Path $repoRoot 'NOTICE.md') -Destination (Join-Path $cliRoot 'NOTICE.md')
    $cliLicenseRoot = Join-Path $cliRoot 'licenses'
    New-Item -ItemType Directory -Path $cliLicenseRoot -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $licenseRoot 'hashab-UNLICENSE.txt') -Destination (Join-Path $cliLicenseRoot 'hashab-UNLICENSE.txt')
    Copy-Item -LiteralPath (Join-Path $licenseRoot 'MIT-upstream.txt') -Destination (Join-Path $cliLicenseRoot 'MIT-upstream.txt')

    $driverRoot = Join-Path $staging 'drivers'
    New-Item -ItemType Directory -Path $driverRoot -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $guiRoot 'DRIVERS_ZH.md') -Destination (Join-Path $driverRoot 'README.md')

    # SHA256SUMS covers every shipped file except itself.
    $checksumPath = Join-Path $staging 'SHA256SUMS.txt'
    $stagingFull = [IO.Path]::GetFullPath($staging)
    $lines = @(Get-ChildItem -LiteralPath $staging -Recurse -File | Sort-Object FullName | ForEach-Object {
        $relative = $_.FullName.Substring($stagingFull.Length + 1).Replace('\', '/')
        '{0}  {1}' -f (Get-Sha256 $_.FullName), $relative
    })
    # Paths may contain Chinese; write UTF-8 without BOM as required by sha256sum.
    [IO.File]::WriteAllLines($checksumPath, [string[]]$lines, (New-Object System.Text.UTF8Encoding($false)))

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($staging, $zip, [IO.Compression.CompressionLevel]::Optimal, $true)
    $zipHash = Get-Sha256 $zip
    Write-Host ("PACKAGE_OK: {0} ({1:N1} MiB)" -f $zip, ((Get-Item -LiteralPath $zip).Length / 1MB))
    Write-Host ("ZIP_SHA256: {0}" -f $zipHash)
}
