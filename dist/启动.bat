@echo off
chcp 65001 >nul
cd /d "%~dp0"

if exist opengl32.dll (
    set GALLIUM_DRIVER=llvmpipe
    set LIBGL_ALWAYS_SOFTWARE=1
    echo [Mesa] 使用软件 OpenGL 渲染
)

hupu-crawler.exe
if errorlevel 1 (
    echo.
    echo 启动失败。若无 opengl32.dll，请先运行 setup-mesa-windows.ps1
    pause
)
