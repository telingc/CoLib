@echo off
setlocal
cd /d "%~dp0.."
node web\scripts\xavier-lab.mjs --open
if errorlevel 1 pause
