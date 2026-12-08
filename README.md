# hle-d3d12-amd

A translation layer for Windows on AMD hardware. It runs x86-64 PE executables built for another
platform natively on Windows: their system services are implemented at a high level (HLE), their
GPU command streams are translated to host Direct3D 12, and their precompiled RDNA shaders are
recompiled to DXIL. Tuned for **AMD setups**: an AMD Radeon card with an AMD Ryzen CPU, on Windows 11.
You need your own copy of the title it runs; its program files are not in this repository.

Maintained by **libs**.

## Origins

This is a modified version of an existing GPL-3.0 open-source project, and it includes changes
written by other people in community trees of that project. Their authorship is not ours and we
claim no credit for it. What this repository adds on top: the generic preset from a scan of the card,
the RAM and the processors (`HLE_PRESET`), the compile panel at the top (percentage, made/total, pace,
time left), the panels' and the F10 menu's colours, the F10 row for empty lists, Italian, the title's
own language for its text and subtitles (`HLE_GAME_LANGUAGE`), the switches that turn each pipeline fix
off alone (`HLE_ASYNC_PIPELINES`, the range lock), the start window (`launcher.cmd`) and
`scripts\play.ps1`. Everything else comes from others' GPL-3.0 work, and the
license is kept as theirs ([LICENSE](LICENSE), GPL-3.0-or-later). Code ported from other projects
keeps its license notice in the file it is in.

This project's own changes were made with [Claude Code](https://claude.com/claude-code).

## Install (no Git, no Rust)

1. Download **[hle-d3d12-amd-setup.exe](https://github.com/LibsMQG/hle-d3d12-amd/releases/latest/download/hle-d3d12-amd-setup.exe)**
   from the [latest release](https://github.com/LibsMQG/hle-d3d12-amd/releases/latest) (under 1 MB).
2. Run it. It shows the newest release, its size and SHA-256, and its own SHA-256. Press **Install**.
3. It downloads the release's zip, checks its size and SHA-256, unpacks it into
   `%LOCALAPPDATA%\Programs\hle-d3d12-amd` (no administrator rights), makes the desktop shortcut and opens the
   start window.
4. In the start window, point it at the folder of your copy of the title if it does not find it by itself.
   Anything else a start needs comes with one click: **Get it** for the Agility SDK and the Visual C++ runtime,
   **Get them** for AMD's FSR files.
5. Press **Start**. Later updates show up in the start window: one click, checked the same way.

Windows may say that the publisher is unknown ("Windows protected your PC": More info, Run anyway): the program
is not signed with a paid certificate. The checks below are how you can tell it is the file published here.

## Safety: how to check it

- **SHA-256.** Every release lists the SHA-256 of `hle-d3d12-amd-setup.exe` and of the zip in its notes and in
  `SHA256SUMS.txt`. Compare it with the file you downloaded:

  ```powershell
  Get-FileHash .\hle-d3d12-amd-setup.exe
  ```

  The setup shows its own SHA-256 too, before it does anything. It is the same program as
  `target\release\hle-launcher.exe` in the zip (same bytes, same hash).
- **Antivirus scan.** Each release's notes give the result of a Windows Security scan of the files and a
  [VirusTotal](https://www.virustotal.com) link for each SHA-256, so you can see what many antivirus engines say.
  You can also upload the file there yourself. [SECURITY.md](SECURITY.md) keeps every release's SHA-256 and scan
  results in one table, and says how to report a security problem.
- **What it downloads, and from where.** The copy: only this repository's releases, checked by size and SHA-256
  against `hle-release.json` (a zip that differs is thrown away, and nothing is installed). The Agility SDK: its
  package from nuget.org, checked by size, SHA-512 and the maker's digital signature. The Visual C++ runtime: the
  maker's installer from aka.ms, checked by its digital signature (Windows asks before it installs). AMD's FSR
  files: AMD's FidelityFX SDK on GitHub (GPUOpen).
- **What it changes.** Its own folder (`%LOCALAPPDATA%\Programs\hle-d3d12-amd`), its settings, caches and logs
  (`%LOCALAPPDATA%\hle`), the desktop shortcut. No administrator rights, no service, nothing that starts with
  Windows. To remove it: delete those two folders and the shortcut.
- **The source.** Everything in the release is built from this repository: `cargo build --locked --release`
  here and in `launcher`, then `scripts/make-release.ps1` (see Build). The release notes name the commit.

## Build

Rust from `rust-toolchain.toml` (run cargo inside this folder), Windows 10/11, the Windows SDK.

```powershell
cargo build --locked --release
```

The engine is `target\release\hle.exe`. Beside it goes the D3D12 Agility SDK (`target\release\D3D12\
D3D12Core.dll`, `D3D12SDKLayers.dll`); without it the engine uses Windows' own Direct3D 12.

The start window has its own workspace in `launcher\`:

```powershell
cd launcher; cargo build --locked --release
```

## Start

`launcher.cmd` (double-click) opens the start window, `target\release\hle-launcher.exe`. Pick the choices,
press **Start** on Home. The choices are kept in `%LOCALAPPDATA%\hle\launcher.ini`; a start's output, with
Log file on, in `%LOCALAPPDATA%\hle\logs\run-<date>-<time>.log`.

Where your copy, the caches and the saves are: `[paths]` of `hle.toml` (`game_dir`, `cache_dir`,
`data_dir`), the settings file the window points at. Without a `game_dir` the window looks for your copy
itself (the games folder of each drive that the console app's .GamingRoot names, Steam libraries,
Desktop, Documents, Downloads, fixed and USB drives); where it looked is in `%LOCALAPPDATA%\hle\logs\game-search.log`, and **Browse…** on Home picks
it by hand.

**Updates**: when the window opens it compares the commit it was built from with the newest one of this
repository (git over https, no account). If there is something new, Home says so and the **Updates** tab
lists the changes; **Update now**, after you confirm it, moves this folder forward (`git merge --ff-only`),
builds the engine and the window (`cargo build --locked --release`, with a progress bar) and restarts the
window. If a step fails, the version you had stays. It needs what a first build needs (Git, Rust, the Build
Tools for Visual Studio with C++), and a folder made with `git clone`.

The first start makes every pipeline the title will ask for while the title waits at its menu (the panel at
the top of the picture counts them; on an RX 7900 XTX with a Ryzen 9 5900X about 14 minutes for 60,619
pipelines). The next starts load them from the cache. In game, **F10** opens the settings menu, **F9** the
performance panel.

All the engine's settings: [docs/environment-variables.md](docs/environment-variables.md).
