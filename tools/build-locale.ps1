# Собирает нумерованные строки интерфейса из файлов перевода в UTF-16 LE.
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
$pack.Add('; Mem Reduct Fast. Файл собран из bin/i18n с помощью tools/build-locale.ps1.')
$pack.Add('; Исходные переводы подготовили Henry++ и участники проекта.')
$files = [IO.Directory]::GetFiles((Join-Path $root 'bin\i18n'), '*.ini')
[Array]::Sort($files, [StringComparer]::Ordinal)
$russian = Join-Path $root 'bin\i18n\Russian.ini'
if ($files -notcontains $russian) { throw 'Отсутствует файл Russian.ini' }
# Русский идёт первым среди переводов. Английский встроен в программу.
$files = @($russian) + @($files | Where-Object { $_ -ne $russian })
foreach ($file in $files) {
    $pack.Add('')
    $seen = @{}
    $section = $null
    foreach ($line in Get-Content -LiteralPath $file -Encoding Unicode) {
        if ($line -match '^\[(.+)\]$') {
            $section = $Matches[1]
            $pack.Add($line)
            if ($Matches[1] -eq 'Russian') { $pack.Add('000=1797465600') }
        } elseif ($line -match '^;') {
            $pack.Add($line)
        } elseif ($line -match '^(IDS_\w+)=(.+)$') {
            $key, $value = $Matches[1], $Matches[2]
            if (!$ids.ContainsKey($key)) { throw "Неизвестный ключ $key в $file" }
            if ($seen.ContainsKey($key)) { throw "Повтор ключа $key в $file" }
            $seen[$key] = $true
            if ($value -ceq $english[$key]) { continue }
            if ($key -eq 'IDS_STATUS_CLEANED') {
                $hasExtraFormat = ($value -creplace '%s', '') -match '%'
                if ($hasExtraFormat -or [regex]::Matches($value, '%s').Count -ne 1) {
                    throw "Ожидается ровно одна подстановка %s для $key в $file"
                }
            }
            $pack.Add(('{0:D3}={1}' -f $ids[$key], $value))
        }
    }
    if ($file -eq $russian) {
        if ($section -cne 'Russian') { throw 'Нужна секция [Russian] в Russian.ini' }
        $missing = @($english.Keys | Where-Object { !$seen.ContainsKey($_) })
        if ($missing.Count) { throw "Пропущены строки русского перевода $($missing -join ', ')" }
        Write-Output "Проверено строк русского перевода — $($seen.Count)"
    }
}

[IO.File]::WriteAllLines((Join-Path $root 'bin\memreduct.lng'), $pack, [Text.Encoding]::Unicode)
Write-Output "Собрано переводов — $($files.Length)"
