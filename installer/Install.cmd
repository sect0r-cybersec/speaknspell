@echo off
rem Installs Speak n Spell (CLAP + VST3) for all users. Windows will ask for admin permission.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
pause
