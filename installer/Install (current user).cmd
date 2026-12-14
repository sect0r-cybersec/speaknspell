@echo off
rem Installs Speak n Spell (CLAP + VST3) for the current user only. No admin needed.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" -PerUser %*
pause
