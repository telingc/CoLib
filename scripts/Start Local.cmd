@echo off
cd /d "%~dp0.."
set "EXE=target\release\colib.exe"
if exist "%EXE%" (
  "%EXE%" init-vault
  "%EXE%" serve --mock-ai
  pause
  exit /b 0
)
if exist "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" (
  call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul
)
cargo run --offline -- init-vault
cargo run --offline -- serve --mock-ai
pause
