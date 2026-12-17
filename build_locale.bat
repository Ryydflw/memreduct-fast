@echo off
setlocal
powershell.exe -NoProfile -File "%~dp0tools\build-locale.ps1" %*
exit /b %ERRORLEVEL%
