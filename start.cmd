@echo off
rem  start.cmd -- double-click to play: it sets up what is missing, builds, and opens the start
rem  window, whose Start starts the title.
rem  It runs scripts\setup.ps1 -Play -NoShortcut, which checks this PC (Windows x64, AVX2, the
rem  card, RAM, the page file), offers to install Rust and the MSVC build tools with winget,
rem  writes hle.toml from the path of your own copy, builds target\release\hle.exe and
rem  then builds and opens the start window (target\release\hle-launcher.exe), whose Start
rem  starts scripts\play.ps1 with the choices made there (the preset for this PC at first).
rem  Nothing of the title is downloaded or copied: you need your own copy of the software.
rem  Anything written after the file name is passed on to setup.ps1, for example:
rem    start.cmd -Check            only looks, changes nothing, starts nothing
rem    start.cmd -Preset Safe      without the newer, faster ways
rem    start.cmd -Build diag       the measurement build (needs -NoBuild or a diag build)
rem    start.cmd -NoLauncher       starts the title at once, without the start window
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
rem  10: setup.ps1 handed over to the start window, which shows the rest itself.
if "%RC%"=="10" exit /b 0
echo.
if not "%RC%"=="0" echo Stopped with code %RC%: see what is marked FAIL above.
pause
exit /b %RC%
