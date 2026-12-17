# Сборка Mem Reduct Fast с помощью средств разработки C++ для Windows.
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
if ($LASTEXITCODE) { throw "Ошибка сборки MSBuild. Код $LASTEXITCODE" }

if ($Test -or $Package) {
    & $msbuild @common '/p:CleanupTests=true'
    if ($LASTEXITCODE) { throw "Ошибка сборки тестов. Код $LASTEXITCODE" }

    & (Join-Path $out 'tests\cleanup-tests.exe')
    if ($LASTEXITCODE) { throw "Тесты завершились с ошибкой. Код $LASTEXITCODE" }
}

if (-not $Package) { return }

# В архив входят только программа, переводы, инструкция и лицензия.
Add-Type -AssemblyName System.IO.Compression
$exe = Get-Item -LiteralPath (Join-Path $out 'memreduct-fast.exe')
$version = $exe.VersionInfo.ProductVersion
if ($version -ne (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'VERSION') -Raw).Trim()) {
    throw 'Версия программы не совпадает с файлом VERSION.'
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
        # Маркер включает переносимый режим и сохраняет существующий файл настроек.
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
