@echo off
rem  start.cmd -- double-click to play: it sets up what is missing, builds, and starts the title.
rem  It runs scripts\setup.ps1 -Play -NoShortcut, which checks this PC (Windows x64, AVX2, the
rem  card, RAM, the page file), offers to install Rust and the MSVC build tools with winget,
rem  writes hle.toml from the path of your own copy, builds target\release\hle.exe and
rem  then starts scripts\play.ps1 with the preset for this PC. Nothing of the title is
rem  downloaded or copied: you need your own copy of the software.
rem  Anything written after the file name is passed on to setup.ps1, for example:
rem    start.cmd -Check            only looks, changes nothing, starts nothing
rem    start.cmd -Preset Safe      without the newer, faster ways
rem    start.cmd -Build diag       the measurement build (needs -NoBuild or a diag build)
rem  Run it from a normal window, not as administrator: the driver keeps its shader cache
rem  elsewhere for administrators.
setlocal
cd /d "%~dp0"
if not exist "%~dp0scripts\setup.ps1" (
  echo This file belongs in the repository folder, next to Cargo.toml.
  echo.
  pause
  exit /b 1
)
title hle-d3d12-amd
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\setup.ps1" -Play -NoShortcut %*
set "RC=%ERRORLEVEL%"
echo.
if not "%RC%"=="0" echo Stopped with code %RC%: see what is marked FAIL above.
pause
exit /b %RC%
