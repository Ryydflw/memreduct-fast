# Mem Reduct Fast. Rebuild locally with the Visual Studio C++ desktop tools.
[CmdletBinding()]
param(
    [switch]$Test,
    [switch]$Analyze,
    [switch]$Package
)

$ErrorActionPreference = 'Stop'
$finder = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (Test-Path -LiteralPath $finder) {
    $msbuild = & $finder -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'MSBuild\**\Bin\MSBuild.exe' |
        Select-Object -First 1
}
if (-not $msbuild) {
    $msbuild = (Get-Command MSBuild.exe -ErrorAction Stop).Source
}

$solution = Join-Path $PSScriptRoot 'memreduct.sln'
$out = Join-Path $PSScriptRoot 'bin\64'
$common = @($solution, '/nologo', '/t:Rebuild', '/p:Configuration=Release', '/p:Platform=x64', '/verbosity:minimal')
& $msbuild @common "/p:RunCodeAnalysis=$($Analyze.IsPresent)"
if ($LASTEXITCODE) { throw "MSBuild returned $LASTEXITCODE" }

if ($Test -or $Package) {
    & $msbuild @common '/p:CleanupTests=true'
    if ($LASTEXITCODE) { throw "Test build returned $LASTEXITCODE" }

    & (Join-Path $out 'tests\cleanup-tests.exe')
    if ($LASTEXITCODE) { throw "Tests returned $LASTEXITCODE" }
}

if (-not $Package) { return }

# Only distribute the release executable, its translation file and public documentation.
Add-Type -AssemblyName System.IO.Compression
$exe = Get-Item -LiteralPath (Join-Path $out 'memreduct-fast.exe')
$version = $exe.VersionInfo.ProductVersion
if ($version -ne (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'VERSION') -Raw).Trim()) {
    throw 'The executable version and VERSION differ.'
}
$archive = Join-Path $out "MemReductFast-$version-x64.zip"
$entries = [ordered]@{
    'memreduct-fast.exe' = $exe.FullName
    'memreduct-fast.lng' = (Join-Path $out 'memreduct-fast.lng')
    'Readme.txt' = (Join-Path $PSScriptRoot 'bin\Readme.txt')
    'License.txt' = (Join-Path $PSScriptRoot 'LICENSE')
}
$stream = [IO.File]::Open($archive, [IO.FileMode]::Create, [IO.FileAccess]::Write)
try {
    $zip = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create)
    try {
        $timestamp = [DateTimeOffset]::new(2026, 12, 17, 0, 0, 0, [TimeSpan]::Zero)
        foreach ($pair in $entries.GetEnumerator()) {
            $entry = $zip.CreateEntry("MemReductFast/$($pair.Key)", [IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime = $timestamp
            $contents = [IO.File]::ReadAllBytes($pair.Value)
            $target = $entry.Open()
            try {
                $target.Write($contents, 0, $contents.Length)
            } finally {
                $target.Dispose()
            }
        }
        # The marker selects portable mode without replacing an existing user INI.
        $entry = $zip.CreateEntry('MemReductFast/portable.dat')
        $entry.LastWriteTime = $timestamp
    } finally {
        $zip.Dispose()
    }
} finally {
    $stream.Dispose()
}
$sha256 = [Security.Cryptography.SHA256]::Create()
try {
    $digest = $sha256.ComputeHash([IO.File]::ReadAllBytes($archive))
    $sum = [BitConverter]::ToString($digest).Replace('-', '').ToLowerInvariant()
} finally {
    $sha256.Dispose()
}
$checksum = "$sum  $([IO.Path]::GetFileName($archive))"
Set-Content -LiteralPath (Join-Path $out 'SHA256SUMS.txt') -Value $checksum -Encoding Ascii
Write-Output $checksum
