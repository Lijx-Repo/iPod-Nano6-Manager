[CmdletBinding()]
param(
    [switch]$Clean,
    [switch]$BuildBackend,
    [string]$WslDistribution = 'archlinux'
)

$ErrorActionPreference = 'Stop'
$guiRoot = $PSScriptRoot
$sourceRoot = Join-Path $guiRoot 'src\IpodGui'
$backendRoot = Join-Path $sourceRoot 'backend\win-x64'
$objectRoot = Join-Path $guiRoot 'obj'
$distRoot = Join-Path $guiRoot 'dist\iPod Nano Manager'
$exeName = 'iPod Nano 6 Manager.exe'
$outputExe = Join-Path $distRoot $exeName
$csc = Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$tools = @('add', 'info', 'list', 'clear', 'remove', 'volume', 'check')

function Assert-UnderGuiRoot {
    param([string]$Target)
    $resolvedParent = [IO.Path]::GetFullPath((Split-Path -Parent $Target))
    $resolvedRoot = [IO.Path]::GetFullPath($guiRoot)
    if (-not $resolvedParent.StartsWith($resolvedRoot, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to modify a path outside the GUI workspace: $Target"
    }
}

function Compress-Gzip {
    param([string]$InputPath, [string]$OutputPath)
    $input = [IO.File]::OpenRead($InputPath)
    try {
        $output = [IO.File]::Create($OutputPath)
        try {
            $gzip = New-Object IO.Compression.GZipStream($output, [IO.Compression.CompressionLevel]::Optimal)
            try {
                $input.CopyTo($gzip)
            } finally {
                $gzip.Dispose()
            }
        } finally {
            $output.Dispose()
        }
    } finally {
        $input.Dispose()
    }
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
    & (Join-Path $guiRoot 'build-backend.ps1') -WslDistribution $WslDistribution
    if ($LASTEXITCODE -ne 0) {
        throw 'Native backend build failed.'
    }
}

if ($Clean) {
    foreach ($target in @($objectRoot, (Join-Path $guiRoot 'dist'))) {
        Assert-UnderGuiRoot $target
        if (Test-Path -LiteralPath $target) {
            Remove-Item -LiteralPath $target -Recurse -Force
        }
    }
}

New-Item -ItemType Directory -Path $objectRoot -Force | Out-Null
New-Item -ItemType Directory -Path $distRoot -Force | Out-Null

foreach ($tool in $tools) {
    $backend = Join-Path $backendRoot ("ipodkit-{0}.exe" -f $tool)
    if (-not (Test-Path -LiteralPath $backend)) {
        throw "Missing native Windows backend: $backend. Run .\build.ps1 -Clean -BuildBackend or place prebuilt backends under gui\src\IpodGui\backend\win-x64."
    }
    if ((Get-Item -LiteralPath $backend).Length -lt 100000) {
        throw "Backend is unexpectedly small: $backend"
    }
}

$resourceArguments = @()
foreach ($tool in $tools) {
    $backend = Join-Path $backendRoot ("ipodkit-{0}.exe" -f $tool)
    $compressed = Join-Path $objectRoot ("backend.{0}.gz" -f $tool)
    Compress-Gzip -InputPath $backend -OutputPath $compressed
    $resourceArguments += ("/resource:{0},backend.{1}.gz" -f $compressed, $tool)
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
if ($LASTEXITCODE -ne 0) {
    throw "C# compilation failed with exit code $LASTEXITCODE."
}

$readme = Join-Path $guiRoot 'README.md'
if (Test-Path -LiteralPath $readme) {
    Copy-Item -LiteralPath $readme -Destination (Join-Path $distRoot '使用说明.md') -Force
}

$hash = Get-Sha256 -Path $outputExe
@(
    'iPod nano 6 Manager'
    'Version: 1.1.1'
    ('Built: ' + (Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz'))
    ('SHA256: ' + $hash)
    ''
    'Runtime: .NET Framework 4.x WinForms (Windows x64)'
) | Set-Content -LiteralPath (Join-Path $distRoot 'build-info.txt') -Encoding UTF8

$sizeMb = (Get-Item -LiteralPath $outputExe).Length / 1MB
Write-Host ("BUILD_OK: {0} ({1:N1} MiB)" -f $outputExe, $sizeMb)
Write-Host ("SHA256: {0}" -f $hash)
