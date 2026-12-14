@echo off
rem Removes the all-users install. Add -PerUser to remove a current-user install instead.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" -Uninstall %*
pause
