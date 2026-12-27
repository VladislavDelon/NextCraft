@echo off
title NextCraft Launcher
cd /d "%~dp0"

if not exist "nextcraft-launcher.exe" (
    echo ERROR: nextcraft-launcher.exe not found!
    echo Place this BAT file next to the launcher executable.
    pause
    exit /b 1
)

start "" "%~dp0nextcraft-launcher.exe"
exit /b 0
