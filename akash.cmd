@echo off
rem Double-click this file, or type akash.cmd in a terminal.
setlocal
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0akash.ps1" %*
set "code=%errorlevel%"
rem A window opened by a double click closes at once, before anyone can read it. Such a
rem window was started with /c and a trailing space.
setlocal EnableDelayedExpansion
set "how=!cmdcmdline:"=!"
if "!how:~-1!"==" " if not "!how:/c =!"=="!how!" pause
exit /b %code%
