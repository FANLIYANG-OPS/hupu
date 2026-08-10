@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo Installing Mesa software OpenGL for hupu-crawler...
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup-mesa-windows.ps1"
if errorlevel 1 (
    echo.
    echo Failed. Install 7-Zip from https://www.7-zip.org/ and retry.
    pause
    exit /b 1
)
echo.
pause
