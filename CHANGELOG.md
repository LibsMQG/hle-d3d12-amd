# Changelog

What is new, in broad lines, newest first. The launcher's Updates shows the versions here that the copy it
updates has not got yet. Each version is a `## ` line (date and name) with `- ` lines under it.

## 2026-12-08 Launcher and updates

- Home fits the window: every choice of the start is changed right there, the warnings are always in view,
  and the game's folder is shown with Browse and Search again.
- The launcher finds the game by itself on other PCs too: the console app's games folder on every drive,
  Steam libraries, Desktop, Documents and Downloads (also when moved), USB drives.
- Clearer settings: every choice says what it changes in game, in plain English, with its default.
- Updates: the launcher checks this repository when it opens (no account) and, after you confirm, updates and
  builds itself, with a progress bar; if a step fails, the version you had stays.
- In game, F10 menu: Quit game, the normal way out (the game saves as on the console).
- Log file is off by default; turn it on before a start you want to report.
- Ready-made releases: hle-d3d12-amd-setup.exe installs the newest one with no Git and no Rust (checked by
  its SHA-256, no administrator rights), and the launcher of such a copy updates itself from the next ones.
- One click gets the Agility SDK and the Visual C++ runtime, each checked before it is put in place.
