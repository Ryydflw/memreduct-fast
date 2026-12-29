# Mem Reduct Fast. GPL-3.0-only. PowerShell 7, Rust 1.77.2 MSVC.
[CmdletBinding()]
param([switch]$Test,[switch]$Analyze,[switch]$Package,[switch]$DesktopTests)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
function Invoke-CargoChecked {
    & cargo @args
    if ($LASTEXITCODE) { throw "cargo $args failed ($LASTEXITCODE)" }
}
function Get-Digest([string]$path) {
    (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
}
function New-PortableArchive([string]$file, [System.Collections.IDictionary]$files) {
    $stream = [IO.File]::Create($file)
    try {
        $zip = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($pair in $files.GetEnumerator()) {
                $entry = $zip.CreateEntry("MemReductFast/$($pair.Key)", [IO.Compression.CompressionLevel]::Optimal)
                $entry.LastWriteTime = [DateTimeOffset]::new(2026,12,29,0,0,0,[TimeSpan]::Zero)
                $dest = $entry.Open()
                try {
                    if ($pair.Value) {
                        $src = [IO.File]::OpenRead($pair.Value)
                        try { $src.CopyTo($dest) } finally { $src.Dispose() }
                    }
                } finally { $dest.Dispose() }
            }
        } finally { $zip.Dispose() }
    } finally { $stream.Dispose() }
}

Push-Location -LiteralPath $PSScriptRoot
try {
    if ((rustc --version) -notmatch '^rustc 1\.77\.2 ') { throw 'Use the pinned Rust 1.77.2 toolchain for Windows 7 compatibility.' }
    $version = (Get-Content -LiteralPath VERSION -Raw).Trim()
    $policy = Get-Content -LiteralPath release-policy.txt
    if ($policy[1] -cne "release=$version") { throw 'Check release-policy.txt' }
    $out = Join-Path $PSScriptRoot 'dist'
    if ($Analyze) { Invoke-CargoChecked fmt '--' --check }
    if ($Package) {
        if ((git status --porcelain) -or $LASTEXITCODE) { throw 'Package a clean commit only.' }
        [void][IO.Directory]::CreateDirectory($out)
        $source = Join-Path $out "MemReductFast-$version-source.zip"
        & git archive --format=zip "--prefix=MemReductFast-$version/" "--output=$source" HEAD
        if ($LASTEXITCODE) {throw 'git archive failed'}
        $sums = [System.Collections.Generic.List[string]]::new()
        $sums.Add("$(Get-Digest $source)  $([IO.Path]::GetFileName($source))")
    }
    foreach ($arch in 'x64','x86') {
        $target = if ($arch -eq 'x64') {'x86_64-pc-windows-msvc'} else {'i686-pc-windows-msvc'}
        if ($Analyze) { Invoke-CargoChecked clippy --locked --target $target --all-targets '--' -D warnings }
        if ($Test -or $Package -or $DesktopTests) {
            Invoke-CargoChecked test --locked --target $target '--' --test-threads=1
        }
        if ($DesktopTests) {
            Invoke-CargoChecked test --locked --target $target ui_tests::private_desktop '--' --ignored --nocapture --test-threads=1
        }
        $log = & cargo build --locked --release --target $target --message-format=json-render-diagnostics
        if ($LASTEXITCODE) { throw "Build failed for $target" }
        $events = $log | ForEach-Object { ConvertFrom-Json -InputObject $_ }
        $generated = ($events | Where-Object { $_.reason -eq 'build-script-executed' -and $_.package_id -like '*memreduct-fast*' } | Select-Object -Last 1).out_dir
        $pack = Join-Path $generated 'memreduct-fast.lng'
        $exe = Join-Path $PSScriptRoot "target/$target/release/memreduct-fast.exe"
        if ((Get-Item -LiteralPath $exe).VersionInfo.FileVersion -cne $version) { throw 'Wrong PE version' }
        if ($Analyze -or $Package) { & ./tools/check-pe.ps1 -File $exe -Arch $arch }
        if (!$Package) { continue }
        $single = Join-Path $out 'memreduct-fast.exe'
        $lng = Join-Path $out 'memreduct-fast.lng'
        if ($arch -eq 'x64') {
            Copy-Item -LiteralPath $exe -Destination $single
            Copy-Item -LiteralPath $pack -Destination $lng
            $sums.Add("$(Get-Digest $single)  memreduct-fast.exe")
        }
        if ((Get-Digest $lng) -ne (Get-Digest $pack)) { throw 'Language packs differ' }
        $sum = Join-Path $generated 'SHA256SUMS.txt'
        Set-Content -LiteralPath $sum -Encoding ascii -Value @("$(Get-Digest $exe)  memreduct-fast.exe","$(Get-Digest $pack)  memreduct-fast.lng","$(Get-Digest $source)  $([IO.Path]::GetFileName($source))")
        $files = [ordered]@{
            'memreduct-fast.exe' = $exe
            'memreduct-fast.lng' = $pack
            'portable.dat' = $null
            'Readme.txt' = (Join-Path $PSScriptRoot 'bin/Readme.txt')
            'License.txt' = (Join-Path $PSScriptRoot 'LICENSE')
            'Notices.txt' = (Join-Path $PSScriptRoot 'Notices.txt')
            'SHA256SUMS.txt' = $sum
        }
        $files.Add([IO.Path]::GetFileName($source),$source)
        $zip = Join-Path $out "MemReductFast-$arch.zip"
        New-PortableArchive $zip $files
        $sums.Add("$(Get-Digest $zip)  $([IO.Path]::GetFileName($zip))")
    }
    if ($Package) {
        Set-Content -LiteralPath (Join-Path $out 'SHA256SUMS.txt') -Value $sums -Encoding ascii
        $sums
    }
} finally { Pop-Location }
