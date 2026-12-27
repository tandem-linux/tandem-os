@echo off
setlocal
rem Keep this shortcut pinned to the tested disk. Never choose the last build by date.
set "pwsh=%ProgramFiles%\PowerShell\7\pwsh.exe"
if not exist "%pwsh%" (
  echo PowerShell 7 is required. See README.md.
  pause
  exit /b 1
)
"%pwsh%" -NoProfile -File "%~dp0login.ps1" gpu build debian13-20261228-053026-JjfEF9 open
if errorlevel 1 (
  echo Could not open the tested login VM. See README.md.
  pause
  exit /b 1
)
