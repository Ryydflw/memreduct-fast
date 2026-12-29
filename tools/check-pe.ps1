# Static baseline check for known incompatible imports. Does not replace VM tests.
param([Parameter(Mandatory)][string]$File, [ValidateSet('x64','x86')][string]$Arch)
$ErrorActionPreference='Stop'
$vs = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio/Installer/vswhere.exe'
$dump = & $vs -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe' | Select-Object -First 1
if (!$dump) { $dump = (Get-Command dumpbin.exe).Source }
$imports = & $dump /nologo /imports $File
if ($LASTEXITCODE) { throw 'dumpbin failed' }
$bytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $File).Path)
$pe = [BitConverter]::ToInt32($bytes,60)
$expected = if ($Arch -eq 'x64') {0x8664} else {0x14c}
if ([BitConverter]::ToUInt16($bytes,$pe+4) -ne $expected) { throw 'Architecture mismatch' }
$opt = $pe + 24
$subsystem = [Version]::new([BitConverter]::ToUInt16($bytes,$opt+48),[BitConverter]::ToUInt16($bytes,$opt+50))
if ($subsystem -gt [Version]'6.1' -or [BitConverter]::ToUInt16($bytes,$opt+68) -ne 2) { throw 'Unexpected subsystem' }
$dlls = @($imports | ForEach-Object { if ($_ -match '^\s+([a-zA-Z0-9_.-]+\.dll)\s*$') { $Matches[1] } })
if (!$dlls.Count) { throw 'No imports found' }
foreach ($dll in $dlls) {
    if ($dll -notin 'ntdll.dll','kernel32.dll','advapi32.dll','shell32.dll','user32.dll','winhttp.dll','gdi32.dll','dwmapi.dll','uxtheme.dll','comctl32.dll','comdlg32.dll','psapi.dll','bcrypt.dll') {throw "Review new dependency $dll"}
}
$blocked = 'WaitOnAddress|WakeByAddress(All|Single)|GetSystemTimePreciseAsFileTime|GetCurrentThreadStackLimits|GetDpiFor(Window|System)|GetSystemMetricsForDpi|SetThreadDescription|GetTempPath2W|SetDefaultDllDirectories|CreateFile2|GetOverlappedResultEx|SetProcessDpiAwareness(Context)?|GetProcessInformation|IsWow64Process2|GetThreadDescription|GetSystemCpuSetInformation|GetMachineTypeAttributes'
if ($imports -match "\s($blocked)\s*$") { throw 'Found an import newer than Windows 7' }
foreach ($encoding in [Text.Encoding]::UTF8,[Text.Encoding]::Unicode) {
    if ($encoding.GetString($bytes) -match '(?i)[A-Z]:\\Users\\') { throw 'Private build path embedded' }
}
Write-Host "$Arch GUI $subsystem · $($dlls.Count) system DLLs · $($bytes.Length) bytes"
