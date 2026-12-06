# hle-d3d12-amd

A translation layer for Windows on AMD hardware. It runs x86-64 PE executables built for another
platform natively on Windows: their system services are implemented at a high level (HLE), their
GPU command streams are translated to host Direct3D 12, and their precompiled RDNA (GFX10) shaders
are recompiled to DXIL. Tuned and measured for **AMD setups**: an AMD Radeon card with an AMD Ryzen
CPU, on Windows 11 ([the PC below](#the-pc-it-is-measured-on)); `play.ps1 -Tuned` sizes itself to
yours.

Maintained by **libs**. See [Origins](#origins) for what is ours and what is not.

## Results at a glance

`main` at `48e6467` (renderer port 7 on, `play.ps1 -RX7900XTX`) against the tree this project
started from (with its own tuned settings), same PC, same fixed test spot standing still,
diagnostics builds, no errors in the log, picture complete in both. Both at the program's own
output resolution (no upscaler or render scale of ours), no frame generation, ray-traced light off
(see [Known limits](#known-limits)).

| | Starting tree | This project | Gain |
|---|---|---|---|
| Frame time (median) | 78.8 ms (p90 87.7) | **50.0 ms** (p90 51.9) | **-37 %** |
| Frame rate | 12.7 fps | **20.0 fps** | **+57 %** |
| CPU: submitting thread's work per frame | 75.5 ms | **41.0 ms** | **-46 %** |
| CPU: program waiting at presents | 28.1 ms | 8.1 ms | -71 % |
| GPU board power (median) | 273 W | **233 W** | **-40 W** |
| GPU activity / graphics clock | 100 % / 3.08 GHz | 79 % / 2.33 GHz | more frames, less effort |
| Write-combined memory committed | 13.7 GB | 13.8 GB | about the same |
| Process RAM: working set / private | 10.8 / 27.5 GB | 11.0 / 27.3 GB | about the same |
| VRAM in use | 11.0 GB | 12.1 GB | +1.1 GB |

The frame is limited by the CPU thread that turns the program's command lists into Direct3D 12
work, not by the GPU: most of the gain is that thread doing less. Power, activity and clock come
from the card's sensors (4 samples a second); the starting tree also keeps the card's clocks up on
purpose, which is part of the power difference. One run per side (60-67 s): the same build
varies by about 15 ms from run to run.

A release build of the newest tree (2026-11-30: the pass over the heap's buffer views shortened
and begun ahead, see [Milestones](#milestones)) at the same spot: **37.2 ms (26.9 fps)**, p90
38.7 ms, submitting thread 32.4 ms, the card at 267 W and 81 %. The same executable with the pass
off, later the same evening: 39.0 ms (25.6 fps), p90 40.6 ms, one run a side: -1.8 ms, as the pass's
in-run A/B (-1.3 ms). Earlier release runs at that spot: 41.1 ms (24.3 fps), p90 44.5 ms, on
2026-11-28, and 43.1 ms on 2026-11-29 with the tree before this change; the rest of what separates
them from 37.2 is not attributed to a change (other evenings, other programs open, one build
varies from run to run). That is what a player runs; the table above compares diagnostics builds.

Since the column before this one (64.7 ms on `1ef9e07`): `HLE_SKIP_WC_BACK` (-22.9 % in an
in-run A/B), `HLE_CCD` (our threads placed by core complex: far -3.3 %, near another -1.5 %
standing and -14.8 % moving fast), eight list translators (-0.8 % and -3.4 %) and renderer port 7
(-6.2 %). Standing here the frames still come short and long by turns (about 36 and 60 ms): in
the long ones the submitting thread copies about 25 MB of the program's memory, in the short ones
2-7 MB. See [Milestones](#milestones). Redacted excerpts of the logs behind these numbers are in
[run-logs/](run-logs/).

**This repository contains no third-party program files, code or assets.** You need your own,
legally obtained copy of the software you run with it. The asset policy
([docs/asset-policy.md](docs/asset-policy.md)) is checked by `cargo xtask policy` and by the
pre-commit hook (`cargo xtask install-hooks`).

Contents: [Results](#results-at-a-glance) · [PC](#the-pc-it-is-measured-on) ·
[Milestones](#milestones) ·
[Origins](#origins) ·
[Our own work](#our-own-work) ·
[Known limits](#known-limits) ·
[How to run it](#how-to-run-it) ·
[License](#license)

## The PC it is measured on

| | |
|---|---|
| GPU | AMD Radeon RX 7900 XTX, 24 GB |
| CPU | AMD Ryzen 9 5900X |
| RAM | 32 GB DDR4-3600 |
| OS | Windows 11 Pro |

## Milestones

Standing still in one fixed test spot, release or diagnostics build, median frame time; the
program's own output resolution, no frame generation, ray-traced light off.

| Date | Where it stood |
|---|---|
| 2026-11-25 | First run on this PC: menus at 30 fps; entering the 3D scene took about two minutes of pipeline compilation; then 0.1-1.8 fps, with about 16% of the draws dropped for lack of a pipeline. |
| 2026-11-26 | The project's own first line, with its speed switches: 143 ms a frame (7 fps). |
| 2026-11-26 | Rebased on a faster existing tree, with this project's fixes and diagnostics on top: 73 ms (13.6 fps), picture complete once the pipeline cache is built, no errors in the log. |
| 2026-11-27 | Renderer ports 1 and 5, then submit-thread changes and buffers in place: about 70 ms; the submitting thread's work went from ~77 to ~57 ms a frame. |
| 2026-11-27 | Renderer port 2 (descriptor stores tell their slots): **about 68 ms (14.7 fps)**, submitting thread ~51 ms; no picture defects standing, walking or moving fast. |
| 2026-11-27 | Descriptor records compared in place, dynamic bits, prelude pool: **64.7 ms (15.5 fps)**, submitting thread 48 ms, GPU at 199 W instead of the starting tree's 273 W (the first side-by-side measure; [run-logs](run-logs/)). |
| 2026-11-27 | Renderer port 6 on (guards' lock waits 26.4 -> 4.0 ms a frame, frames -2.6 %); `HLE_SOFT_VIEWS=copies` (moving fast: slow frames about halved, p99 457 -> 271 ms). |
| 2026-11-27 | Write-combined memory of 1 MiB and over kept on the card (`HLE_SKIP_WC_BACK`): **about 54 ms (18.4 fps)**, submitting thread ~36 ms, the card waiting for it 22.5 -> 10.0 ms a frame; then `HLE_CCD` (our threads placed by core complex): far -3.3 %, near another -1.5 % standing and -14.8 % moving fast. |
| 2026-11-27 | Light frames above 30 a second (on in `play.ps1`, at up to 60): loading screens 30 -> 59 fps, the pause menu about 55, the map 30 -> 42-50, at their normal speed; the 3D scene stays at the program's 30. |
| 2026-11-27 | Eight list translators on 24 threads, then renderer port 7 on (a round of the heaps' records asked for at the program's submit: the submitting thread's wait for them 6.6 -> 2.4 ms a frame, frames -6.2 % in an in-run A/B): **50.0 ms (20.0 fps)** in [Results at a glance](#results-at-a-glance), submitting thread 41 ms, the program waiting at presents 8 ms. |
| 2026-11-28 | Guarded textures in soft views hashed every 32nd frame instead of every 8th (`HLE_TEXTURE_TURN=32`, -1.1 % in an in-run A/B), the windows in card memory (`HLE_WINDOWS_BAR_MB=6144`: the PC's memory pinned for the card while moving fast 7.7-10.2 -> 4.0-5.3 GB; memory, not speed) and placed views' records no longer growing with every new area. First measure of a **release build** (what a player runs: no diagnostics counters), same spot: **41.1 ms (24.3 fps)**, p90 44.5 ms, submitting thread 32.5 ms, the program waiting at presents 3.4 ms, the card at 240 W and 78 % ([run-logs](run-logs/)). Not an A/B with the row above: that one is a diagnostics build, and runs vary by about 15 ms. |
| 2026-11-29 | New counters (`HLE_SIZING`) found the once-a-second sweep taking 11-12 ms a call on the submitting thread, with the card idle: with the PC's memory pressured, as it is for most of a run on 32 GB, it freed every spare list scratch chunk and the lists made them again within the second. `HLE_CHUNK_TRIM_IDLE=1` frees only those no list took: the sweep's longest call 19-28 -> 5-12 ms, chunks made 2.26 -> 0.05 a frame, frames -0.35 ms on average (lower in 8 of 10 pairs of an in-run A/B), p90 -0.73 ms, free RAM the same. Small, but without a cost. |
| 2026-11-30 | The once-a-frame pass over the heap's buffer views (shaders pick them by a computed index) shortened and begun ahead at the program's present (`HLE_HEAP_PASS_WIDE`, `HLE_HEAP_PASS_EARLY`, on in `-Tuned`): the list that first needs it waited 9.6 -> 1.0 ms at its close, frames **-1.3 ms** in an in-run A/B standing (lower in 8 of 9 pairs), frame to frame 5.6 ms less uneven (9 of 9); moving fast, the pass 33.4 -> 15.5 ms (9 of 9), frames not resolved. Release build, same spot: **37.2 ms (26.9 fps)**, p90 38.7 ms, submitting thread 32.4 ms, the program waiting at presents 2.7 ms, the card at 267 W and 81 % ([run-logs](run-logs/); 184 s, its three minutes 37.5 / 37.2 / 36.4 ms). The same executable with the pass off, the same evening: 39.0 ms (25.6 fps), p90 40.6 (one run a side: -1.8 ms, as the A/B). Not an A/B with the release runs before it (41.1 ms on 2026-11-28, 43.1 ms on 2026-11-29): runs vary. |
| 2026-12-06 | The write watch asked less, on by the build's default: a copy's check that nothing is new leaves out the write journal's pieces whose highest note the copy holds (`HLE_NOTES_MAX`, frames -0.50 ms standing), and a submission's ranges are asked about together only across gaps of 1 MiB (`HLE_ASK_NARROW`, -0.15 ms standing, -1.82 ms moving fast); `-Tuned` no longer asks it early (`HLE_ASK_EARLY`, -0.45 ms standing). Each in an in-run A/B of its own, not measured together. `HLE_PORT_BUFFERS` left `-Tuned`: with it, copies kept old bytes. |

Moving fast through the scene is still far slower (median about 77 ms, p99 about 240 ms, with
everything in `-Tuned` on before `HLE_CCD=near`, which took another 14.8 % off those frames
in its A/B): pipelines met for the first time and memory pressure, see
[Known limits](#known-limits).

## Origins

This is a modified version of an existing GPL-3.0 open-source project, and it includes changes
written by other people in community trees of that project. Their authorship is not ours and we
claim no credit for it. What this repository adds is listed under [Our own work](#our-own-work);
everything else comes from others' GPL-3.0 work, and the license is kept as theirs
([License](#license)).

## Our own work

What libs wrote for this project.

### Diagnostics

All off by default and counting only; release builds have them too.

| Switch | Says |
|---|---|
| `HLE_CPU_STATS=1` | every 5 s, per frame: the submitting thread's waits for work in flight, by what it was about to read and why the card's steps did not take it; how many of the bytes waited for really changed; fills of upload memory by who made them; the write watch's `VirtualQuery` calls |
| `HLE_DISK_STATS=1` | the DirectStorage read report (requests, MB/s, workers) at info level |
| `HLE_MEM_OWNERS=<csv>` | upload and shared buffers with the code that asked for them; every 30 s the write-combined and private memory blocks by size and owner |
| `HLE_CHANGED_BYTES=1` / `intent` | (diagnostics build) how much of what is copied into host copies differs from what they held; with `HLE_INTENT_COUNT=1` also the copies into synced card-only memory (the intent not kept) by where they fell, and the first that took bytes that differ (`intent`: those copies only) |
| `HLE_SIZING=1` / `light` | (diagnostics build) what candidate changes would save before they are made: the front refreshes and the write-watch asking with sparse ranges against one span per copy, the sweep's time by part, list scratch chunks and spare send memory kept, made and freed, `GlobalMemoryStatusEx` calls, physical page numbers given out (`light`: without the costly range counts) |
| `HLE_PORT_DESCRIPTORS_SORT=1` | sorts the view records renderer port 2's stores did not report: by kind, by whether a near slot was reported, by whether the bytes copy a reported record |
| `HLE_PORT_DESCRIPTORS_TRACE=1` | a hardware write-breakpoint tracer (DR0-DR3 on every thread) that names the code writing records port 2 missed |

`diagnostics/` holds the probes and scripts that read these counters and measure the host.

What they showed: the frame is limited by the submitting thread (preparation plus waits for
the card, one after the other), not by RAM or VRAM traffic; port 2's real misses are about
6 records a frame out of 65,000 and none of them is a CPU write through the heap's address.

### Speed and correctness changes

- **Descriptor slot bits** (`4b77a27`): per-slot bits keep two hot locks out of writes that
  change nothing there (-1.9% frame time, in-run A/B).
- **Every change adapted and measured on this tree**: changes made for other trees were adapted
  here (in-place page budget, deferred unmappings, remap marks, modules this tree does not have),
  and switches were added so that each could be measured on this PC.
- **Switches for always-on changes** (`HLE_TAKE_AVX2`, `HLE_PENDING_FLAG`,
  `HLE_WIDE_SMALL`) so each one could be measured: 256 KiB wide jobs turned out slower and
  are now opt-in; port 2 can be flipped inside a run. Changes were measured with the in-run A/B
  (`HLE_AB`), since the same build varies ~15 ms from run to run.
- **Measured defaults in `play.ps1 -Tuned`**: card clocks no longer kept up
  (`HLE_CARD_AWAKE` off); ports 1, 2, 5, 6 and 7 (`HLE_PORT_BUFFERS` off), `HLE_SYNC_IN_PLACE`,
  `HLE_SOFT_VIEWS=copies`, `HLE_TEXTURE_TURN=32`, `HLE_WINDOWS_BAR_MB=6144`, `HLE_WINDOWS_BAR_PCT=28`, `HLE_LIST_LAZY=1`,
  `HLE_POOL_DISCARD_FRESH=1`, `HLE_SHRINK_KEPT=1`, `HLE_POOL_DISCARD_BELOW_MB=0`,
  `HLE_CHUNK_TRIM_IDLE=1`, `HLE_HEAP_PASS_WIDE=1`, `HLE_HEAP_PASS_EARLY=1`, `HLE_KEEP_SHOWN=2`, `HLE_SKIP_WC_BACK`
  and `HLE_CCD=near` on; `HLE_MESH_ONE_DIM=1` in every preset. `HLE_LOW_HOLD=1` (off) is for PCs where the program
  stops before its first frame with os error 8 ([docs/tuning.md](docs/tuning.md), "When something is wrong").
  `-Tuned` sizes the parts that depend on the PC (our helper threads by its logical processors,
  memory kept in place by its RAM, card buffers by its VRAM) and is not tested as such;
  `-RX7900XTX` is the same preset with the exact, measured values of the PC above.
  `play.ps1 -Tuned -List` prints every setting ([How to run it](#how-to-run-it)).
- **The host GPU is made before the program starts** (`HLE_HOST_EARLY`, on): the program's own
  30 s start-up watchdog no longer ends the run while AMD's driver reads its pipeline cache in
  `D3D12CreateDevice` (5 of 46 starts ended this way before).
- **Light frames above 30 a second** (`HLE_FPS`; on in `play.ps1` at 60, `-Fps <N>` for
  another rate, `0` for no limit, `off` or `-Safe` for the program's 30): after
  8 frames in a row of at most 500 draws (videos, loading screens, the pause menu, the map), a
  frame is held only to 1/N s instead of the program's 33.3 ms ticks. The program's own frame limiter
  (`QueryPerformanceCounter` and `Sleep(2)` against its frame interval) is let through for those
  frames, and its simulation's shortest step follows N, so its time keeps to the wall clock.
  Loading screens 30 -> 59 fps, the pause menu about 55, the map 30 -> 42-50; the 3D scene and
  the menus drawn over it stay at 30.
- **CI**: clippy clean with `-D warnings` in both CI variants; tests that share global state
  (watch, call hooks) run one at a time, so the suite no longer fails at random. The CI machine
  has no graphics card (its device is the software adapter, WARP), so the depth-bounds test
  checks the depth-test-off case only on an AMD, NVIDIA or Intel card; before that it failed on every CI run and
  the tests of the other crates never ran there.
- **Memory switches written here, off by default**: memory by the title's declared
  CPU access (`HLE_INTENT_COUNT=1` counts, `HLE_INTENT=1` leaves card-only memory to the card),
  render targets kept on the card first (`HLE_VRAM_PRIORITY=1`), the targets' room given back
  once they settle (`HLE_TARGETS_ROOM_SETTLE=1`) and the card's work settled while the PC's
  memory shared with the card is near its budget (`HLE_SHARED_TIGHT_SETTLE=1`). Each was run
  in game here: none moved the frame rate on this PC beyond the run-to-run noise, and
  `HLE_INTENT=1` was safe on the drive tried but skips too little here to show a gain.
  What each does and what was seen: [docs/tuning.md](docs/tuning.md).
- **The write watch asked less** (on by the build's default; `HLE_NOTES_MAX=0` or
  `HLE_ASK_NARROW=0` turns either off): a copy's check that nothing is new skips the
  write journal's pieces whose highest note the copy holds, and a submission's ranges
  are asked about together only across gaps of 1 MiB instead of 8 MiB. In-run A/Bs:
  frames -0.50 and -0.15 ms standing, the second -1.82 ms moving fast; `-Tuned` no
  longer asks the write watch early (-0.45 ms standing). The numbers per setting are in
  [docs/tuning.md](docs/tuning.md).

## Known limits

- Ray-traced light is off by default: the stages of the program's ray-tracing structure builder (a
  few hundred dispatches a frame) are dropped, and an estimate (`HLE_AMBIENT`) stands in for
  the indirect light. `scripts\play.ps1 -RayTracing` runs the builder
  ([docs/ray-tracing.md](docs/ray-tracing.md)): lit interiors at a cost in card time,
  not yet measured on this tree. These stages are the only dispatches the runs drop, apart from
  pipelines still being compiled.
- Two device methods that create pipelines from native code pieces are not implemented; the program
  then makes the same pipelines through the stream method (measured), so no draw is lost. The 203
  shaders the recompiler cannot translate (geometry shaders of one voxelization pass, three text
  programs, five shadow tracers) are in no pipeline the program draws or dispatches with.
- Moving fast through new areas: pipelines never met in an earlier run are compiled
  when first met (`play.ps1` builds the ones earlier runs drew with before each start, see
  [Caches made ahead](#caches-made-ahead)), and with 32 GB of RAM free memory falls to 1-2 GB. The
  program's memory remapping was 300-850 ms a second; with `HLE_SOFT_VIEWS=copies` (on in `-Tuned`)
  about 120, nearly all of it the program's own mapping calls, and it runs at about 9 fps there.
- Vegetation that vanishes and comes back, and white dots on some walls, happen with every switch of
  `-Tuned` on or off (checked one by one; port 6 also in an in-run A/B in front of an
  interior wall, where its textures looked the same on and off).
- After any change to the shader recompiler, settings that change the translation or another card,
  the shader cache is made again: `play.ps1` does it before the program starts (a few minutes,
  once), instead of several minutes of missing textures in the first run.

## How to run it

See [docs/requirements.md](docs/requirements.md) for the requirements and the page-file setting a
PC of 32 GB or less needs. `scripts\pagefile.ps1` says whether this one has it, and
`scripts\pagefile.ps1 -Set` sets it after asking (Windows then asks for administrator rights).
The start window's Memory tab (below) does the same with the size this PC needs: estimated from
its card before any start, then measured in the starts made from the window.

**The shortest way: double-click [start.cmd](start.cmd)** in this folder (from a normal, not
administrator, session). It is `scripts\setup.ps1 -Play -NoShortcut`: the same steps as below
and then the start window (next paragraph), whose Start starts the title; its own window closes
when the start window opens. `start.cmd -NoLauncher` starts the title at once instead and keeps its
window open so you can read what it did. What you write after it is passed on, so
`start.cmd -Check` only looks.

**The start window: [launcher.cmd](launcher.cmd)**, which opens `target\release\hle-launcher.exe`
([apps/hle-launcher](apps/hle-launcher)) and builds it first when it is not there yet
(`cargo build --release -p hle-launcher`, a minute or two once). `start.cmd` builds and opens it, and
the desktop shortcut opens it (its Files tab makes the shortcut too). It is a window of its own,
with no console: its page is drawn by Edge WebView2 (part of Windows 11; Windows 10 needs
the WebView2 Runtime), built into the exe, and goes nowhere on the network; `scripts\launcher.ps1` is
its engine. Home shows what is ready, what to look at before a start, this start's main choices, the
preload with Preload now (which makes only what is missing of it, without starting the title) and its
bars while a start makes it, the last start's log, and Start. The tabs:

- Display: the console model (full-size or smaller, "The console model" below), the output size
  ("Picture size and shape" below), the window mode, light frames and the resource counter ("The
  resource counter" below);
- Graphics: FSR and frame generation, ray tracing, and the textures' detail;
- Game: PC controls and the opening movies;
- Loading: how much is made ahead of the start (the preload), a preset with what it makes and how
  long it takes: Played (what earlier runs met and the slow pipelines known), the experimental
  Likely and Most likely (also the pipelines a new place is likeliest to ask for), or All (every
  pipeline the title has made, about 84,000: about an hour once, estimated, and a start stopped in
  the middle goes on at the next); and what is still missing of it, counted (`play.ps1 -WarmPlan`,
  which makes nothing and does not start the title).

Expert shows every setting, and five more tabs:

- Engine: the build and the preset; the translated shaders' float math (denormals, a colour clamp,
  bounds on shared memory) and texture decoding, each at the program's default until changed
  ("Engine switches" in [docs/tuning.md](docs/tuning.md)); More, any other setting; and the caches:
  their folder and sizes, and Empty the caches, which removes the shaders' translations and the
  pipeline library after asking (made again by the next start; the list of what the title made,
  which the preload goes by, is kept). How pipelines and shaders are made and kept (the pipeline
  wait, the second library, the translations in one file, shared root signatures) is on Loading;
- Tuning: the presets' measured switches (below and [docs/tuning.md](docs/tuning.md)), named by
  what they do and in groups (the thread that submits to the card; RAM and the card's memory;
  textures and the picture), each at the preset's value until set by hand; one set by hand goes over
  the preset (`play.ps1 -More`), and More on Engine over both;
- Files: your copy, `hle.toml` and AMD's DLLs, each found by itself unless you pick one (Browse, or
  type it; Auto finds it again), and each checked: the executable is the one the title's manifest
  beside it names (`MicrosoftGame.config`), or without one a 64-bit program whose imports are a
  console title's; `hle.toml` has a `[paths]` table, an existing `game_dir` and nothing inside this
  folder; every DLL in AMD's folder is signed by AMD; Get AMD's DLLs ("AMD FidelityFX" below); Log
  file, the logs folder and the choices file; the `play.ps1` line Start runs, with All settings
  (every setting it starts with); and the desktop shortcut;
- Memory: the page file this PC needs for the title (docs/requirements.md): estimated from the
  card's memory before any start, then measured in each start made from the window that ran a
  minute or more (its peak commit, what was left, whether the title held memory back or ran out),
  the largest kept; what the page files reach now; and Set it, which sets the recommended size
  after asking (Windows asks for administrator rights). Home says so when the page file falls short;
- Output: what the start prints, as it prints it, with Stop.

Every choice is a switch of `scripts\play.ps1` (below); a setting's More says what it does and what
it measured. The window keeps them at every change (`%LOCALAPPDATA%\hle\launcher.ini`, or
`-Settings <file>` for another) and shows them again the next time, a path you picked included (one
left to itself is found again). Start runs `scripts\launcher.ps1 -Run`, which runs the `play.ps1`
line they make, its output on the Output tab and, with Log file on, in `%LOCALAPPDATA%\hle\logs`; it
waits while a check fails. The choices take effect at the start, except the window mode (Alt+Enter or
F11 in game) and the resource counter with the numbers panel (F3). While the title runs the window
reads the PC's commit once a second (the Memory tab's measurement) and nothing else, and it comes back
to the front when the title ends. `hle.exe` has to be built first (`start.cmd` once, or the steps
below). Without the window, `scripts\launcher.ps1 -Run` starts the title with the choices kept.

**The same by hand: [scripts/setup.ps1](scripts/setup.ps1)**, from a normal (not administrator)
PowerShell window in this folder:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup.ps1
```

It checks this PC (Windows x64, AVX2, the card, its VRAM and driver, RAM and the page file; it
points to the page-file window but does not change it), offers to install what is missing of
Rust and the MSVC build tools with winget, asks where your own copy of the program is and writes
`hle.toml` (caches and saves next to this folder in `<this folder>-data`, or `-DataDir`),
builds `target\release\hle.exe` and the start window (`hle-launcher.exe`) and makes a desktop
shortcut that opens it, with the preset for this PC (`-RX7900XTX` on the reference build, `-Tuned`
elsewhere; `-Preset` picks another, kept in the window's choices). `-Play` opens the start window at
the end, whose Start starts the title. With
`-NoLauncher` the shortcut starts `play.ps1` instead, and `-Play` starts the title at once. `-Check` only looks
and changes nothing; `-Exe`, `-NoBuild`, `-NoShortcut`, `-Yes` and `-Build diag` are for
scripted use. Nothing of the program is downloaded or copied.

By hand, in short:

```powershell
copy hle.example.toml hle.toml      # then set your paths, outside this folder
cargo build --locked --release -p hle
scripts\play.ps1 -Tuned -Build release -Exe <path of your copy's executable>
```

**Two presets.** `-RX7900XTX` is the measured one: the exact values used for every number in this
README, made for a build like [the PC it is measured on](#the-pc-it-is-measured-on) (RX 7900 XTX
with 24 GB of VRAM, a 12-core / 24-thread Ryzen 9 5900X, 32 GB of RAM). `-Tuned` is the generic
one, **not tested as such on any PC**: the same switches that measured faster, with the parts that
depend on the machine sized to it when it starts. It is a starting point, and these are the
tools to tune it to your PC: `-List` prints every setting it would use, the first line it prints
says what it was sized for, `-Threads <n>` and `-RamGB <n>` size it as for another machine,
`-More @{...}` sets any value by hand, and the in-run A/B (`HLE_AB`, diagnostics build)
compares two values inside one run. Every setting, what it measured and whether it is worth
trying the other way is in [docs/tuning.md](docs/tuning.md); an AI assistant asked about the
presets is pointed there by [CLAUDE.md](CLAUDE.md). Even on the reference PC `-Tuned` is not
`-RX7900XTX`: it leaves the card buffer copies to the build's own VRAM-based limit (about
5,900 MB on a 24 GB card, a quarter of its budget, against the measured 1536 MB), which is not measured.

How `-Tuned` sizes the parts that depend on the machine:

| | 24+ logical processors | 16-23 | 12-15 | 8-11 | under 8 |
|---|---|---|---|---|---|
| Our helper threads (`THIN` / `UNDER` / `LAND_THREADS`) | 8 / 3 / 3 (measured) | 4 / 3 / 3 (measured) | 3 / 2 / 2 | 2 / 1 / 1 | 1 / 1 / 1 |

Memory kept in place (`HLE_INPLACE_MB`): 3072 MB with 32 GB of RAM (measured), 1536 with
16-31 GB, 768 under 16. Card buffer copies (`HLE_CARD_BUFFERS_MB`) are left to the build,
which sizes them by the card's VRAM budget (512 MB up to a 12 GiB budget; 2048 MB under 20 GiB,
that is 16 and 20 GB cards; from 20 GiB a quarter of the budget, at most 8192 MB: about 5,900 MB
on a 24 GB card). "Measured" marks the values of the reference PC; the others follow the same
rule and were not run.

`-RX7900XTX` (old name `-RX7900XT`) keeps those exact values whatever PC runs it. With 12 GB of
VRAM or less, watch "Dedicated GPU memory" in Task Manager: on the PC
above the program uses about 11 GB of it.

**Fullscreen.** Alt+Enter or F11 switches the program's window to borderless fullscreen on its
monitor and back, and it starts in it; `-Windowed` (or `HLE_FULLSCREEN=0` in the
environment) starts it in a window instead. The picture keeps the program's own size and is
scaled to the monitor with its shape: a picture of another shape than the monitor (a 16:9 one on
a 21:9 monitor) gets black bars at its sides, and in a window the window takes the picture's shape
(`HLE_FIT_BARS=0`: stretched to the whole monitor, as before). There is no exclusive fullscreen.

**Picture size and shape.** `HLE_OUTPUT=<w>x<h>` (the start window's Resolution) makes the title
render and lay out its picture at that size in place of its 3840x2160: one of its own sizes,
1280x720, 1664x936, 1920x1080 or 2560x1440, all 16:9; "this screen's size" is the largest of them
that fits the screen. Another shape was tried (3440x1440): the title still presents a 16:9 picture
while its scene is made at the size asked, and the scene comes out broken; a native 21:9 picture
needs the title's mode itself changed, which this tree does not do. Below 3840x2160 the title lays
its interface out too large (menus overlap, seen at 2560x1440): its own 3840x2160, scaled to the
screen, keeps the interface right, and the GPU time is rarely the limit (the CPU is). The program
is DPI-aware per monitor, so a desktop scaled to 125 % or 150 % does not blur the picture or change
the window's size (`HLE_DPI_AWARE=0`: as before).

**The resource counter.** A small counter in a corner of the picture: frames a second (big, green
from 30, amber from 20, red under it), the frame time and the 1 % low, a graph of the last frames
(amber and red bars for the long ones), the card busy, its memory used of its budget, the
processor (the whole PC and the game's share), the RAM (the game's and the PC's load) and how many
pipelines are being made; with frame generation, the frames shown and the game's own. F3 shows and
hides it in game, in both builds, and the next start remembers it (`%LOCALAPPDATA%\hle\hud.txt`);
the first start shows it. `HLE_HUD=1` always shows it at the start, `hidden` starts it hidden, `0`
turns it off (F3 then does nothing); `HLE_HUD_CORNER=top-left|top-right|bottom-left|bottom-right`,
`HLE_HUD_SIZE=0.5..3` (on top of its own scaling with the picture's height), `HLE_HUD_CARD=0` (the
numbers with a thin dark rim, no card behind them) and `HLE_HUD_GRAPH=0` (no graph). The start
window's Display tab has all of them. It is drawn as text into a small picture on the CPU every
half second, copied up when it changed and blended over the frame in one draw; the frame graph and
the numbers come from the program's own clocks and Windows' counters (the card's memory budget,
the processor's and the process's times), not from the title. In the diagnostics build F3 shows the
numbers panel too (`HLE_PANEL=1`), and a counter at the top left goes below it. Not run in game yet.

Windows 10/11 x64, a CPU with AVX2, a Direct3D 12 GPU with shader model 6.6 and mesh shaders,
Rust (the toolchain is pinned) and the MSVC build tools.

### Caches made ahead

Two caches keep the compiling out of the run, and both fill themselves while it runs: every
shader is translated the first time the program asks for it and kept, and every host pipeline is
kept in a pipeline library and the driver's cache; the pipelines a run drew with are started
early, while the next run loads. What a run meets for the first time is compiled then (missing
textures, long frames).

`play.ps1` also makes them ahead before each start (`-Warm auto`, the default), with the same
settings as the run, since a translation is served only under the key it was made with:

- `hle shaders --if-new <the program's folder>` translates every shader there when the shader
  cache key changed (a new translator, settings that change the translation, another card): a
  few minutes once, and nothing read otherwise. It prints the key ("shader cache key ..."); the
  run's log has the same line, and they must say the same. It remembers which files held
  shaders, and while the folder is as it was it reads only those.
- `hle warm --used` makes the host pipelines earlier runs drew with that the driver's cache
  does not have yet, in at most four processes, then once more one at a time those left without
  one. Nothing to do when no run met new pipelines. Then, for at most `-WarmMinutes` (5) at a
  start, those an earlier run or warm took 1 s or more to make, heaviest first, also when no run
  drew with them: in game each would cost as many seconds of frames of half a second.
- With `-WarmNear <places>` (off by default), `hle warm --near` then also makes the pipelines
  near those in the order the title created them, nearest first, within the same minutes: the
  ones a first drive through a place tends to meet (CHANGELOG, 2026-12-02). `-WarmNear 100000`
  (more places than the title has pipelines) makes every pipeline it has made, the nearest
  first: the start window's All, with `-WarmMinutes 1440`.

Two bars show each step while it runs: how many of how many, the time on it and about how long
is left, over the window's text and, when there is something to wait for, in a window of their own
that opens by itself and closes when they are done (`-NoAheadWindow`: not that one). The last
line says how long the start waited for each step.
`-Warm always` translates again whatever the key; `-Warm only` makes them as `auto` does and stops
there, without starting the program; `-Warm off` starts the program at once (scripted
measurements, or when the caches are known to be warm).

### PC controls

With no pad connected the keyboard drives a stand-in pad: W A S D and I J K L the sticks, the
arrows the D-pad, Enter, Backspace, X, Y the face buttons, Q / E the shoulders, Z / C the
triggers, F / H the stick clicks, Esc / Tab Menu and View. `HLE_PC_CONTROLS=1` (or
`HLE_KBM_PC=1`, another name for it; off by default; `play.ps1 ... -More
@{HLE_PC_CONTROLS='1'}`) gives full mouse and keyboard play instead:

| Key | On foot | In a vehicle (after F) |
|---|---|---|
| Mouse | look (right stick) | look |
| Left button | fire (RT) | fire while aiming |
| Right button | aim (LT) | aim (RB) |
| Middle button, C, Caps Lock | RS | RS |
| Wheel | weapon wheel (LB held, the mouse picks) | weapon wheel |
| W / S | left stick | gas / brake (RT / LT) |
| A / D | left stick | steer |
| Space | X (jump) | RB (handbrake) |
| E | D-pad right | LS (horn) |
| H | RS | D-pad right (lights) |

In both: Shift or Enter A, R or Backspace B, X X, F or Y Y, Tab LB, Q RB, Ctrl LS, Esc or P
Menu, V View, the arrows the D-pad (M, Z, G also up, down, left), keypad 8 4 2 6 the left
stick, I J K L the right stick.

- A click into the window starts mouse look (that click presses nothing); `F2`, `` ` `` / `~`
  or `F6` switch it on and off. While it is on the cursor is hidden and held inside the window.
  `Esc` or `P`, another window in front, focus lost, minimized, moved or sized, or a pad
  connected: it stops and the cursor goes free. The mouse is read by the input thread (every
  8 ms, whatever the frame rate); no hook, no raw input.
- `F` (enter or leave a vehicle) switches W / S between the two columns and the window's
  caption says which is on; `F5` puts it right when `F` was pressed with no vehicle near.
  `HLE_AUTO_DRIVE=0` leaves the switching to `F5` alone.
- `HLE_MOUSE_SENS=<x>` (default `2.0`) and `HLE_MOUSE_INVERT_Y=1` set the look.
  `HLE_CAR_AIM` / `HLE_CAR_FIRE` (`LB RB LT RT A B X Y`, default `RB` / `RT`) are what the
  mouse buttons press in a vehicle. `HLE_KEYBINDS=<key>=<target>,...` gives keys other
  targets (`Space=A, B=RT, P=None`): a pad button (`A B X Y LB RB LS RS MENU VIEW DUP DDOWN
  DLEFT DRIGHT`), `LT`, `RT` or `NONE`. A rebound key does only that, a movement key too.

### AMD FidelityFX (optional)

The title can upscale with AMD FidelityFX instead of its own upscaler, and AMD's frame generation
can add frames between the title's. Both are off by default, and the title's own upscaler at 2/3
of the output (as on its console) is what every number in this README was measured with.

AMD's DLLs are **not in this repository**: they are AMD's, under AMD's license (it allows copies in
binary form only, with its notices, and no reverse engineering). Get them from AMD's own
FidelityFX SDK repository (`GPUOpen-LibrariesAndSDKs/FidelityFX-SDK`, linked from AMD's GPUOpen
site), tag `v2.4.0` (FSR SDK 2.4.0), folder `Kits/FidelityFX/signedbin`, and put them in a
folder of your own outside this one. The layouts of the API's descriptions used here come from
that SDK's public headers (MIT).

The start window finds them by itself in a folder beside this one, in Downloads or on the Desktop
(or their `Kits\FidelityFX\signedbin`). Where there are none, its Files tab has **Get AMD's DLLs**,
and Start asks once when FSR is on: after asking, it gets the three DLLs and AMD's license from that
repository and tag into `%LOCALAPPDATA%\hle\fidelityfx`, and keeps them only if each file has the
size and SHA-256 of the one AMD published and each DLL is signed by AMD (else nothing is kept).
`play.ps1` uses that folder when no other is named. Nothing else is downloaded, and the runtime
itself downloads nothing.

| File | Size | What for |
|---|---|---|
| `amd_fidelityfx_upscaler_dx12.dll` | 57,664,272 bytes | the upscaler (FSR 3.1; FSR 4.1 where the DLL offers it for the card: an RX 7000 card was offered 4.1.2) |
| `amd_fidelityfx_framegeneration_dx12.dll` | 29,679,376 bytes | frame generation (only for `-FrameGen`; 3.x: AMD gives its 4.x frame generation to RX 9000 cards only) |
| `amd_fidelityfx_loader_dx12.dll` | 39,184 bytes | AMD's loader, kept beside them |

Keep AMD's license with them (`Kits/FidelityFX/docs/license.md` in the same tag). The runtime
loads a DLL only from that folder (its own dependencies from there and System32), never from the
title's folder, the current folder or PATH, and downloads nothing. Every DLL in that folder must
carry a valid Authenticode signature from Advanced Micro Devices (Windows looks there first for
their dependencies, so keep nothing else there), and the files are held unchanged while they load.
If the folder is missing, a DLL is not signed by AMD, or the upscaler offers nothing for the card,
the log says so and the title
keeps its own upscaler (`-Fsr` and `-FrameGen` then do nothing), in place of a picture that may
stay black. An upscaling that fails on the host is an error in the log, with what to do.

The runtime itself needs a card with shader model 6.6 and mesh shaders (RDNA 2 or newer on AMD), with
or without FSR: the Vega graphics built into Ryzen 4000 and 5000 G processors are not enough.

```powershell
scripts\play.ps1 -Tuned -Exe <your copy's executable> -FidelityFX D:\amd-fidelityfx -Fsr quality
scripts\play.ps1 -Tuned -Exe <your copy's executable> -FidelityFX D:\amd-fidelityfx -Fsr performance -FrameGen
```

- `-Fsr native|quality|balanced|performance` (`HLE_FSR`): the render size over the output
  size is 1, 2/3, 1/1.7 or 1/2; the title takes its jitter and texture detail from the mode.
  Only with AMD's DLLs serving (above); else the title keeps its own upscaler.
- `-FidelityFX <folder>` (`HLE_FIDELITYFX_DIR`, or `fidelityfx_dir` under `[paths]` in
  `hle.toml`): AMD's DLLs above serve the title's FidelityFX on the host GPU.
- `-FsrVersion 3.1` or `4.1` (`HLE_FIDELITYFX_UPSCALER`): which of the upscalers the DLL offers
  for the card (by default the DLL's choice, its newest). The log line `FidelityFX: the host's
  upscaler serves the title's` lists the versions offered: on an RX 7000 card "4.1.2, 3.1.6,
  2.3.4", and 4.1.2, AMD's machine-learning upscaler, is the default. It costs the card more
  than 3.1.6: on a card that is busy already, try `-FsrVersion 3.1`.
- `-FrameGen` (`HLE_FIDELITYFX_FRAMEGEN=1`, only with `-Fsr` and the folder): the swap chain
  becomes AMD's frame generation proxy, which shows a generated frame between two of the title's.
  It raises the frames shown, not the title's frame rate, and holds a frame back, so input
  latency grows by about one of the title's frames. The interface is interpolated with the scene.
  While frames are generated the window's caption adds "N FPS shown (R real + G generated)" (the
  "FPS" field before it stays the title's own frames), and the resource counter (F3) and the panel
  (`HLE_PANEL=1`, diagnostics builds) show the same split.

The frame here is limited by the CPU thread that submits the title's work, not by the card (see
[Results](#results-at-a-glance)): a smaller render size frees card time but is not expected to
raise the frame rate much. Measured on the PC above, standing in the usual test spot, diagnostics
build, the caches made ahead first:

| | Frame time (median) | Frames shown a second | Notes |
|---|---|---|---|
| `-Fsr quality` (FSR 4.1.2, 2560x1440 to 3840x2160) | 46-52 ms (about 48) | about 21 | the card about 70 % busy, as with the title's own upscaler at the same size; picture sharp, no trails |
| `-Fsr performance -FrameGen`, generation on and off in turns of 20 s in one run | on: 47.3-48.5 ms, off: 46.9-48.6 ms | on: about 40, off: about 20 | the title's frames the same both ways; frame generation 3.1.6 on this card |

The first start after a driver install (or after AMD's software was installed) found the driver's
shader cache empty: pipelines were compiled while playing and frames took 300-500 ms. If that
happens, set aside `<cache>\pipelines\warm-done.txt` and start again: `play.ps1` then makes
them before the title starts.

### The console model (optional)

The title can start as the full-size console model (`series-x`, the default, which every other
number in this README was measured with) or as the smaller one (`series-s`): a 1080p picture from
a 720p scene, with the smaller model's memory budgets. The model is picked at the start only.

```powershell
scripts\play.ps1 -Tuned -Exe <your copy's executable> -FidelityFX D:\amd-fidelityfx -Console series-s
```

- `-Console series-x|series-s` (`hle run --console`).
- The smaller model needs AMD's DLLs (above: `-FidelityFX` or `fidelityfx_dir`): the title
  upscales with FidelityFX there, and without them its own console build of it runs, which drew
  a black world on other PCs. `play.ps1` does not start it without them, nor with `-Fsr native`
  or `HLE_OUTPUT` above 1920x1080 (a scene above 720p is past the title's memory budgets there).
  `HLE_RENDER_SCALE` does nothing there and is left out; `-FrameGen` brings `-Fsr quality`.
- In the start window (above) it is the first choice of Graphics, Console model. On the smaller
  model the window names the AMD DLLs it found even with FSR off, takes the screen's size as at
  most 1920x1080, and its Start waits, saying why, while one of the limits above is not met.

Measured on the PC above, diagnostics build, the same build for both models, the caches made
ahead first, standing in the usual test spot for 8 minutes:

| | Full-size | Smaller |
|---|---|---|
| Frame time (median) | 40 ms | 38 ms |
| The submitting thread's work a frame (median) | 35.8 ms | 33.6 ms |
| Private memory at the peak | 30,229 MB | 24,153 MB |
| Card memory in use at the end | 14,105 MB | 11,222 MB |

- It is not a speed setting here: the frame is limited by the CPU thread that submits the title's
  work (above), and a smaller scene frees the card, not that thread.
- Standing, it takes less memory. In a first short drive (under 4 minutes) the smaller model
  already took 32,404 MB of private memory, a little below two full-size drives (about 34,700 MB
  at the same minute, other builds): how much it saves while driving, or on a PC with less RAM or
  card memory, is not measured yet.
- With `-FrameGen` on the smaller model, subtitles in a scene were seen broken (the interface is
  interpolated with the scene, above).

## License

GPL-3.0-or-later, the license of the project this one is a modified version of. See
[LICENSE](LICENSE); the one file that is not covered is named in
[docs/asset-policy.md](docs/asset-policy.md). Code ported from other GPL projects keeps its
license notice in the file it is in.

This project's own changes were made with [Claude Code](https://claude.com/claude-code).
