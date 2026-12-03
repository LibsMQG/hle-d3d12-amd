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
at three times the RAM). Restart Windows if it asks: a larger page file is usually taken at once,
a smaller one only after a restart. `scripts\setup.ps1` checks the setting and points to this
window, but does not change it.

With 16 GB of RAM, the same window: **48 GB initial and maximum** (49152 MB, the most Windows
allows for one page file there). A page file left to Windows grows by itself, but only once the
commit reaches 90 % of the limit, and only up to three times the RAM and an eighth of its disk (30 GB
on a 240 GB disk): a burst can outrun it, and one PC with 16 GB stood at 42 of its 46.9 GB.

The start window's Memory page (README, "How to run it") works out the size for this PC: before
any start from the card's memory (the title commits about 41-44 GB at its peak with a 24 GB card,
measured, and about 31-34 GB with a 16 GB card, estimated), plus what the PC commits without the
title and 6 GB kept free, less the RAM; after each start made from the window that ran a minute or
more, from what that start measured, the largest kept. Its Set it sets that size (initial, and a
maximum of one and a half times it, up to three times the RAM) through the script below.

`scripts\pagefile.ps1` says what this PC has, what is asked and why, and changes nothing.
`scripts\pagefile.ps1 -Set` sets what is asked: it asks first, then Windows asks for administrator
rights (a page file is a setting of the whole PC, so nothing can set it silently); the larger file
is taken at once where Windows allows it, otherwise at the next restart, and the script says which.
Where Windows was sizing the page file and the script puts the asked one on another drive, the
file Windows was sizing stays sized by Windows.

16 GB of RAM meets a second limit, which no page file moves: the PC's memory shared with the
card, which Windows makes half the RAM (about 7.8 GB). The layer holds some 3.5-3.9 GB there
(measured on 32 GB) besides the windows it keeps in the PC's memory, 4.4-4.9 GB while driving,
and past that budget memory for the card is refused (`0x8007000E`). Turn resizable BAR (Smart
Access Memory) on: on a PC of about 20 GB of RAM or less the layer then puts the windows in the
memory of a card of 16 GB by itself, whatever the preset (`play.ps1` says so before the start,
and says what `scripts\pagefile.ps1` finds: in yellow only when the page file cannot reach what is
asked). The log says at the start whether they could go there,
and warns when the shared memory reaches 90 % of its budget.
32 GB of RAM is what every number in this repository is measured with.

## PowerShell scripts

If PowerShell says running scripts is disabled on this system, allow scripts from your own disk
for your user account (downloaded scripts still need to be unblocked first), then unblock the
scripts of this folder:

```powershell
Set-ExecutionPolicy -Scope CurrentUser RemoteSigned
Get-ChildItem scripts -Recurse -Filter *.ps1 | Unblock-File
```
