# Convert the checked-in UTF-16 language sources to routine's numbered INI format.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$ids = @{}
$english = @{}
foreach ($line in Get-Content -LiteralPath (Join-Path $root 'src\resource.h')) {
    if ($line -match '^#define\s+(IDS_\w+)\s+(\d+)$') {
        $ids[$Matches[1]] = [int]$Matches[2]
    }
}
foreach ($line in Get-Content -LiteralPath (Join-Path $root 'src\resource.rc')) {
    if ($line -match '^\s+(IDS_\w+)\s+"(.*)"$') {
        $english[$Matches[1]] = $Matches[2].Replace('""', '"')
    }
}

$pack = [Collections.Generic.List[string]]::new()
$pack.Add('; Mem Reduct Fast - generated from bin/i18n by tools/build-locale.ps1')
$pack.Add('; Original translations by Henry++ and contributors.')
$files = [IO.Directory]::GetFiles((Join-Path $root 'bin\i18n'), '*.ini')
[Array]::Sort($files, [StringComparer]::Ordinal)
foreach ($file in $files) {
    $pack.Add('')
    $seen = @{}
    foreach ($line in Get-Content -LiteralPath $file -Encoding Unicode) {
        if ($line -match '^\[(.+)\]$') {
            $pack.Add($line)
            if ($Matches[1] -eq 'Russian') { $pack.Add('000=1797465600') }
        } elseif ($line -match '^;') {
            $pack.Add($line)
        } elseif ($line -match '^(IDS_\w+)=(.+)$') {
            $key, $value = $Matches[1], $Matches[2]
            if (!$ids.ContainsKey($key)) { throw "Unknown key $key in $file" }
            if ($seen.ContainsKey($key)) { throw "Duplicate key $key in $file" }
            $seen[$key] = $true
            if ($value -ceq $english[$key]) { continue }
            if ($key -eq 'IDS_STATUS_CLEANED') {
                $hasExtraFormat = ($value -creplace '%s', '') -match '%'
                if ($hasExtraFormat -or [regex]::Matches($value, '%s').Count -ne 1) {
                    throw "Expected one %s substitution for $key in $file"
                }
            }
            $pack.Add(('{0:D3}={1}' -f $ids[$key], $value))
        }
    }
}

[IO.File]::WriteAllLines((Join-Path $root 'bin\memreduct.lng'), $pack, [Text.Encoding]::Unicode)
Write-Output "Generated $($files.Length) translations"
