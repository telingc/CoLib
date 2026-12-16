@echo off
cd /d "%~dp0.."
set "EXE=target\release\colib.exe"
if not exist "%EXE%" (
  if exist "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" (
    call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul
  )
)

powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0Manage-Members.ps1"
set "STATUS=%ERRORLEVEL%"
pause
exit /b %STATUS%
