@echo off
rem  launcher.cmd -- double-click: a window with the choices of a start, kept for the next time,
rem  and the start itself. It runs scripts\launcher.ps1 (its first lines say what it does); the
rem  choices are kept in %LOCALAPPDATA%\hle\launcher.ini. Every choice is a switch of
rem  scripts\play.ps1, and Start runs play.ps1 with them, its output on the window's Output page:
rem  no console window stays open (PowerShell starts minimized and hidden; the desktop shortcut the
rem  window's Paths page makes opens it with no console at all).
rem  hle.exe is built first: start.cmd once, or README.md, "How to run it".
rem  Run it from a normal window, not as administrator: the driver keeps its shader cache
rem  elsewhere for administrators.
setlocal
if not exist "%~dp0scripts\launcher.ps1" (
  echo This file belongs in the repository folder, next to Cargo.toml.
  echo.
  pause
  exit /b 1
)
start "" /min powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "%~dp0scripts\launcher.ps1"
exit /b 0
