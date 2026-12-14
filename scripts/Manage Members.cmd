@echo off
cd /d "%~dp0.."
set "EXE=target\release\colib.exe"
if not exist "%EXE%" (
  if exist "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" (
    call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul
  )
)

echo === CoLib Member Manager ===
if exist "%EXE%" (
  "%EXE%" member list
) else (
  cargo run --offline -- member list
)
echo.
set /p MID=Enter new or existing member id (e.g. alice): 
if "%MID%"=="" exit /b 0
set /p MNAME=Display name (optional): 
set /p MADMIN=Make admin? [y/N]: 
if "%MNAME%"=="" set MNAME=%MID%

if exist "%EXE%" (
  if /i "%MADMIN%"=="y" (
    "%EXE%" member add %MID% --name "%MNAME%" --admin
  ) else (
    "%EXE%" member add %MID% --name "%MNAME%"
  )
) else (
  if /i "%MADMIN%"=="y" (
    cargo run --offline -- member add %MID% --name "%MNAME%" --admin
  ) else (
    cargo run --offline -- member add %MID% --name "%MNAME%"
  )
)
pause
