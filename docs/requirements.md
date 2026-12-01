# Requirements

- Windows 10 or 11, x64.
- A CPU with AVX2.
- A Direct3D 12 GPU with shader model 6.6 and mesh shaders. Tuned and measured on an AMD Radeon
  RX 7900 XTX; other cards are not measured.
- Rust (the toolchain is pinned in `rust-toolchain.toml`) and the MSVC build tools.
  `scripts\setup.ps1` offers to install both with winget.
- Your own, legally obtained copy of the software you run. Nothing of it is in this repository.

## Page file (32 GB of RAM or less)

The process commits more memory than the RAM: 35-40 GB while it runs, more in short bursts
(7 GB in 40 s was measured once). Windows refuses a commit above RAM + page file, and the run
then stops with "no host list for a state prelude" (0x8007000E) or a commit-limit message.

With 32 GB of RAM, raise the page file before the first run: System > About > Advanced system
settings > Performance > Settings > Advanced > Virtual memory > Change. On a disk with room,
"Custom size": **32 GB initial, 88 GB maximum** (32768 and 90112 MB; Windows caps one page file
at three times the RAM). Restart Windows afterwards. `scripts\setup.ps1` checks the setting and
points to this window, but does not change it.

## PowerShell scripts

If PowerShell says running scripts is disabled on this system, allow scripts from your own disk
for your user account (downloaded scripts still need to be unblocked first), then unblock the
scripts of this folder:

```powershell
Set-ExecutionPolicy -Scope CurrentUser RemoteSigned
Get-ChildItem scripts -Recurse -Filter *.ps1 | Unblock-File
```
