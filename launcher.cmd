@echo off
rem  launcher.cmd -- double-click: the start window, target\release\hle-launcher.exe: the choices of
rem  a start, kept for the next time in %LOCALAPPDATA%\hle\launcher.ini, and Start. Every choice is a
rem  switch of scripts\play.ps1; Start runs it through scripts\launcher.ps1 with no console window
rem  (the window's Output tab shows what it prints; its Files tab makes a desktop shortcut).
rem  Not built yet: scripts\launcher.ps1 builds it first, here (cargo build --locked --release in
rem  launcher\, its own workspace; a minute or two once). hle.exe itself: README.md, "Build".
rem  Run it from a normal window, not as administrator: the driver keeps its shader cache
rem  elsewhere for administrators.
setlocal
if not exist "%~dp0scripts\launcher.ps1" (
  echo This file belongs in the repository folder, next to Cargo.toml.
  echo.
  pause
  exit /b 1
)
if exist "%~dp0target\release\hle-launcher.exe" (
  start "" /D "%~dp0" "%~dp0target\release\hle-launcher.exe"
  exit /b 0
)
rem  PowerShell's Process-scope policy, inherited by what it starts: the scripts run on any PC's default.
set "PSExecutionPolicyPreference=Bypass"
powershell -NoProfile -File "%~dp0scripts\launcher.ps1"
if errorlevel 1 (
  echo.
  pause
  exit /b 1
)
exit /b 0
