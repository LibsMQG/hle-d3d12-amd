# Tuning: which preset, and what each setting is worth

This page is for people tuning their own PC, and for an AI assistant (Claude or another) asked
"which settings should I use?". It lists every setting the presets in
[`scripts/play.ps1`](../scripts/play.ps1) turn on, what each one does, what it measured, and
whether it is worth trying the other way. The numbers come from the runs behind this tree's
commits; the logs of the main ones are in [run-logs/](../run-logs/README.md).

**Where the numbers come from.** One PC: RX 7900 XTX 24 GB, Ryzen 9 5900X (12 cores, 24
threads, two core complexes), 32 GB of RAM, Windows 11 Pro. Most are in-run A/Bs
(`HLE_AB`, below): the switch turned on and off every 20 s inside one run, standing still in
one fixed test spot unless the row says driving. "Frames -3.3 %" means the median frame time
of the phases with the switch on, against the neighbouring phases with it off. The same build
varies by about 15 ms from run to run, so numbers from separate runs are weaker and say so.

## For an assistant: how to recommend

1. Ask for the PC: CPU model (logical processors, one or two core complexes, X3D or not, two
   kinds of cores or not), RAM in GB, graphics card and its VRAM, and what matters most to
   them (standing frame rate, driving, memory use, or just a picture without defects).
   `scripts\field\census.ps1` reports all of that, and the commit limit with it (it asks
   permission first, starts nothing and needs no build): [scripts/field](../scripts/field/README.md).
2. Pick the preset:
   - a PC like the reference one (24 GB AMD card, 12 or more cores in two core complexes,
     32 GB of RAM): `-RX7900XTX`, the measured set;
   - any other PC: `-Tuned`. It sizes threads, memory kept in place and card buffers to the
     PC; only the reference PC's sizes were measured, the others follow the same rule.
   - something wrong (crash, device lost, picture defects): `-Safe` first, then the
     [troubleshooting](#when-something-is-wrong) rows.
3. Tell them to run `scripts\play.ps1 -Tuned -List -Exe <their exe>` and read the first line:
   it says what the preset was sized for and every value it will start with.
4. Name the few settings that matter most on their PC (the tables below say which), and that
   the way to know is an in-run A/B on their own PC, not a guess: numbers here are of one PC.
5. Say plainly what is not measured: `-Tuned` as a whole on any PC, every NVIDIA and Intel
   card, CPUs below 16 threads, cards below 24 GB.

## Presets

| Switch of `play.ps1` | What it is |
|---|---|
| (none) | The base line below: the inherited settings every preset starts from. |
| `-RX7900XTX` (old name `-RX7900XT`) | `-Tuned` with the exact values measured on the reference PC, whatever PC runs it. Every number in the README is of it. |
| `-Tuned` | The same switches, the PC-dependent parts sized to the PC at start. Not tested as such on any PC; a starting point. |
| `-Safe` | Without the newer, faster ways: one part per joined submission, no list thinning, no uploads ahead, page compares on the submitting thread, no landing echo; light frames left at the title's 30. The first thing to try when something is wrong. |
| `-RayTracing` | The title's ray-tracing structure builder on (`HLE_BVH_BUILDER=1`): lit interiors, about a third slower; not yet measured on this tree. |
| `-Fps <n>` / `-Fps off` | Light frames (at most 500 draws: videos, loading, pause, map) at up to n a second; 60 by default, `off` leaves the title's 30. |
| `-SkipMovies once` / `all` | Skips the opening movies; `all` also the looping menu backgrounds (they stay dark). |
| `-Threads <n>`, `-RamGB <n>` | With `-Tuned`: size it as for another machine. |
| `-More @{NAME='value'}` | Any setting by hand, on top of the preset. |
| `-Warm auto` / `always` / `only` / `off` | Caches made ahead before the title starts, with the run's settings (README, "Caches made ahead"), with bars showing each step: `auto` (default) translates every shader only when the cache key changed and makes the pipelines earlier runs drew with that the driver lacks, then, within `-WarmMinutes`, those known to take 1 s or more, heaviest first; `always` translates again; `only` makes them and does not start the title; `off` starts at once. Scripted measurements may want `off` so a start is not held up. |
| `-WarmNear <places>` / `-WarmMinutes <m>` | Also the pipelines near those earlier runs drew with (order of creation), nearest first, into the driver's cache; with the heavy ones, at most `<m>` minutes a start (default 0 = off, 5; `-WarmMinutes 0`: neither heavy nor near ones). Offline: 20 places held 91-92 % of a later drive's new pipelines, about 13,500 more to make (about 40 min on a cold driver cache, once per translator or driver; estimated) and about 3 GB more of driver cache. One drive: 93.6 % of its 373 new pipelines lay within 20 places, but the driver's cache had 295 of them from an earlier drive; of the other 78 the near ones had 65 ready. **The gain in game is not measured cleanly yet.** Worth trying where first drives through new places stutter. |
| `-WarmNear 100000 -WarmMinutes 1440` | Every pipeline the title has made (about 84,000), nearest first, with no time limit: the start window's All. About an hour once (estimated, not measured); a start stopped in the middle goes on at the next. |
| `HLE_OUTPUT=<w>x<h>` | The title's output size in place of 3840x2160: one of its own sizes, all 16:9 (1280x720, 1664x936, 1920x1080, 2560x1440). Below 3840x2160 the title lays its interface out too large (menus overlap, seen at 2560x1440). Another shape (3440x1440) breaks the scene and is refused. Not measured. |
| `HLE_FIT_BARS=0` | The 16:9 picture stretched to a monitor of another shape, as before, without black bars. |
| `HLE_DPI_AWARE=0` | Not DPI-aware: on a desktop scaled to 125 % or more Windows scales the window, as before. |
| `-List` | Prints the settings and stops. |

## Settings in `-Tuned` / `-RX7900XTX`, by weight

Ordered by what they measured on the reference PC. "Try off?" says whether turning it off is
worth an A/B on another PC.

| Setting | Value | What it does | Measured (reference PC) | Try off? |
|---|---|---|---|---|
| `HLE_SKIP_WC_BACK` | `1` | What shaders write to the title's write-combined memory (written by its CPU, never read back) is not fetched back from the card, for buffers of 1 MiB and more. | In-run A/B, 12 pairs: frames 70.1 -> 54.4 ms (-22.9 % median), submitting thread 55.2 -> 35.8 ms; drives without errors or defects. **The biggest single gain.** | Only for picture defects (dark rooms were the small buffers, already left out). |
| `HLE_CCD` | `near` | On a CPU with two core complexes, our submitting thread and helpers stay beside the title's threads; only the list translators go to the other complex. `far` sends all of ours away. | far against none: -3.3 % (17 of 18 pairs). near against far: -1.5 % standing (p90 -6.6 %), **-14.8 % driving** (p90 -13.7 %, the title's waits at presents -35 %). | No effect on one complex, X3D or two kinds of cores. On other two-complex CPUs, A/B `near` against `far`. |
| Renderer ports 1 and 5: `HLE_PORT_CONSTANTS`, `HLE_PORT_CBV` | `1` | The title's 174 MB ring of constants read and written by the card where it is; constant buffers read in place. | Submitting thread 76-78 -> 60-63 ms a frame (two runs each). Port 5 starts the first run from a cold shader cache. | No. |
| `HLE_PORT_JOURNAL` (port 7) | `1` | A round of the heaps' records asked for at the title's submit, so it runs while the submission waits in the line; the journal's notes in parts with locks of their own. | In-run A/B with eight list translators, 10 pairs standing: the submitting thread's wait for the heaps' records 6.6 -> 2.4 ms a frame, frames -6.2 % median (8 of 9 pairs lower, one even), p90 -1.8 ms. With four translators it was neutral (the submitting thread waited for translation then). One drive with the same A/B: the wait 5.9 -> 3.0 ms, frames within the drive's noise, no error or new defect. | Yes with fewer list translators: it pays only where the submitting thread sets the frame. |
| `HLE_HEAP_PASS_WIDE`, `HLE_HEAP_PASS_EARLY` | `1` (not with `-Safe`) | The once-a-frame pass over the heap's buffer views: noted and its copies' references taken by the threads that look, and most of the next frame's begun at the title's present; the list that first needs it waits less at its close, the submitting thread for that list, the card runs out of work less. `EARLY` needs `WIDE`. | In-run A/B standing with eight translators, 9 pairs of 15 s phases: frames 44.65 -> 43.2 ms (-1.3 ms median, 8 of 9), frame to frame 5.6 ms less uneven (9 of 9), the list's close waits 9.6 -> 1.0 ms; p90 -0.75. Driving, 9 pairs: the pass 33.4 -> 15.5 ms (9 of 9), frames -0.6 ms unresolved. | Only for a picture defect that comes and goes: `WIDE=0` is off both. |
| `HLE_PORT_GUARD` (port 6) | `1` | The guards' lock shared, each block changed under its own claim. | In-run A/B: lock waits 26.4 -> 4.0 ms a frame, frames -2.6 % (6 of 7). Cleared of the house-texture doubt by a later A/B. | No. |
| `HLE_PORT_DESCRIPTORS` (port 2) | `1` | The title's descriptor stores tell which slots they wrote, instead of the whole view heap being asked every round. | In-run A/B: heap records 27.9 -> 19.3 ms, submitting thread 55.2 -> 50.9 ms, frames -1.5 % (6 of 7). | No. |
| `HLE_SOFT_VIEWS` | `copies` | The views of the title's batch page-mapping copies kept in our books and mapped only when touched. | Two drives: remapping 316 -> 118 ms a second, p99 457 -> 271 ms, time in 250 ms+ frames 13.3 -> 5.4 %; median the same. **Driving only.** | Only for picture defects (`off`). |
| `HLE_SECTION_MB` | `256` | The title's 6.1 GB page pool, one allocation of physical pages, made of sections of 256 MB (25 of them) instead of one; an allocation of 256 MB or less (the 185 MB 32-bit graphics heap renderer port 1 needs as one stretch) stays whole. Windows keeps a section's views in one list under one lock and walks it when it puts large pages together again; every map and unmap of a view of that section waits meanwhile, and the pool has some hundred thousand views of one page. The line "title page pool in 25 sections of 256 MB (HLE_SECTION_MB)" at the start says it acted. | Five drives from the same save and route (diagnostics build): without it, in all three, periods near the city where a remapping call is 5-15 times slower (up to 914 µs against 46-99 with it), a call of the title's held up to 3.2 s, texture uploads down to a fifth, and cars whose textures had not come missing; with it, in two, none. Frames in the scene the same (74.0 ms without, 71 and 74 with; p90 94 against 87 and 87), kernel time per ms of frame the same (1.93 without, 2.07 and 1.81 with), renderer port 1 in place the same (197-200 MB). A community measurement on another PC (one run each): one section 51.7-53.8 ms or runs turning to 80-111 ms after 2 minutes; 256 MB 55.2 ms; 64 MB 63-64 ms (port 1 in place 1,465 MB against 1,828). **Driving only.** | Only for a picture defect or a "XMemAllocatePhysicalPages failed" line (`0`). Not under 256: 64 measured worse. |
| `HLE_TEXTURE_TURN` | `32` | A guarded texture wholly in those views, unwritten per the guard and never found changed behind it, hashed every 32nd frame instead of every 8th; hot textures and videos keep the short turn. | In-run A/B with port 7, 11 pairs standing: textures hashed 17.3 -> 5.5 MB a frame, the submitting thread's work -1.4 ms a frame, frames -1.1 % median of the pairs (8 of 11 lower), p90 61.0 -> 58.3 ms; no change the guard missed, no picture defect (a loading screen included). Driving not measured. | Only for a picture that changes late (`8`). |
| Helper threads `HLE_THIN_THREADS` / `UNDER_THREADS` / `LAND_THREADS` | 8 / 3 / 3 (`-Tuned`: by logical processors, 8/3/3 from 24, 4/3/3 from 16) | Our threads that translate list calls, compare title bytes and land copies. | On 24 threads with `HLE_CCD=near` (in-run A/B, standing, two runs): eight translators against four, frames -0.8% and -3.4% median, p90 -7% and -9%, the submitting thread's wait for untranslated lists 24-26 -> 11 ms a frame, a third more of the translators' work. On 16 threads 8/6 were too many: free roam 6-13 ms less preparing a frame with 4/3/3. Smaller counts for fewer processors are not measured. | **Yes on CPUs under 24 threads, or with one core complex**: one step up or down, A/B by runs. |
| `HLE_SYNC_IN_PLACE` | `1` | Heap records read where they are and compared with AVX2, no copy of each page first. | In-run A/B, 19 pairs: reading and comparing 4.6 -> 3.3 ms, lower in every pair; frames within noise. | No. |
| `HLE_CHUNK_TRIM_IDLE` | `1` | With the PC's memory pressured (under 3 GB free: most of a run on 32 GB), the once-a-second sweep lets go only of the list scratch chunks no list took since the sweep before; before, of all of them, and the lists made them again within the second. | In-run A/B, 10 pairs standing: the sweep 0.43 -> 0.10 ms a frame, its longest call 19-28 -> 5-12 ms, chunks made 2.26 -> 0.05 a frame, the submitting thread -0.26 ms, the recording threads -2.9 ms, frames -0.35 ms (8 of 10 pairs lower), p90 -0.73 ms; free RAM the same. | No. |
| `HLE_POOL_DISCARD`, `HLE_FILL_TITLE`, `HLE_PARTIAL_DELTA` | `1` | Pool pages given back when free RAM is low; the title's fills not waiting behind flights; only changed texture levels sent again. | Free roam, walking's slowest tenth 7.7 -> 14.1 fps (an older line). | No. |
| `HLE_PRELUDE_POOL` | `1` | One shared pool of preludes instead of one command allocator (~1.5 MB, never freed) per list. | Write-combined memory 13.93 -> 12.43 GB (-1.5 GB); frames +1.6 % (within the 2 % kept). **Memory, not speed.** | Only if frames matter more than 1.5 GB (`0`). |
| `HLE_WINDOWS_BAR_MB` | `6144` | The windows (1 MiB copies of title memory the card reads) in card memory the CPU maps (resizable BAR) instead of the PC's memory, up to 20 % of the card's budget (`HLE_WINDOWS_BAR_PCT`), none under a budget of 17 GiB (a 20 GB card and up: on 16 GB and less they stay in the PC's memory, where the card's room is the texture copies'), except on a PC whose memory shared with the card has a budget under 10 GiB (about 20 GB of RAM or less: Windows makes it half the RAM, and windows kept there fill it), where a card from a 12 GiB budget takes them and they are on without the setting (6144 MB, 28 %; `0` keeps them off); they make room by letting the longest idle texture copies go. | Drives: the PC's memory pinned for the card 7.7-10.2 -> 4.0-5.3 GB; at the world's load free RAM 0.9-2.0 -> 5.2 GB; texture copies made again 1.4-2 %; frames within the drives' noise; no picture defect. **Memory, not speed.** | Off by itself without BAR, and on cards under 20 GB but for a 16 GB card on a PC of 20 GB of RAM or less (not measured: no such PC here). A 20 GB card: measured on a 24 GB one only. |
| `HLE_WINDOWS_BAR_PCT` | `28` | The share of the card's budget the windows in card memory may take (20 by itself): with it all of them fit, none stays in the PC's memory. | Release drive: free RAM 1.1-2.7 -> 2.6-3.9 GB in the first minutes driving, with the four rows below. | Takes that much more of the card; measured on a 24 GB card only. |
| `HLE_LIST_LAZY` | `1` | Lists of ours (with `HLE_THIN=1`) hold a host list only while they record; a submission takes it and leaves none, the next reset takes an idle one. | About 400 fewer host lists (1,240-1,310 alive against 1,556-1,565), each 1-2 MB of the driver's memory; the line's thread no longer makes and closes one per list. | Frames not compared in a drive yet. |
| `HLE_POOL_DISCARD_FRESH` | `1` | A pool page DirectStorage wrote again after its unmapping is kept when its discard comes due (before, it was reset with its new bytes). | Counted 0 in the drives so far: a safety net. | None seen. |
| `HLE_SHRINK_KEPT` | `1` | Host lists' tables a burst grew, and per-thread read buffers over 8 MiB, given back instead of kept for the run. | Part of the RAM above; not measured alone. | A table grows again on its next big recording. |
| `HLE_POOL_DISCARD_BELOW_MB` | `0` | The pool discard from the load on, not only under 4 GB of free RAM. | At most a few hundred MB at the load. | None seen. |
| `HLE_HEAP_SYNC_EARLY`, `HLE_JOIN_PARTS`, `HLE_JOIN_LISTS`, `HLE_TITLE_PRIORITIES` | `1`, `16`, `96`, `1` | Heap records every 1 ms, longer joined submissions, the title's idle threads below normal. | Measured on an older line for 20 fps on a 7800X3D (CHANGELOG.md); not re-measured here one by one. | `JOIN_PARTS` is A/B-able; the rest by runs. |
| `HLE_INPLACE`, `HLE_INPLACE_MB` | `1`, `3072` (`-Tuned`: 3072 / 1536 / 768 by RAM) | Windows of title memory in private memory used in place; up to this much locked into RAM. | 3072 measured with 32 GB; the smaller sizes are not measured. | **Yes with 16 GB of RAM or less**: lower it if the PC pages. |
| `HLE_CARD_BUFFERS_MIN_MB`, `HLE_CARD_BUFFERS_MB` | `1`, `1536` (`-RX7900XTX` only) | Copies of title buffers in VRAM, for shader-write compares on the card. `-Tuned` leaves it to the build, by the card's budget: 16 MiB / 512 MB up to 12 GiB (12 GB cards), 4 MiB / 2048 MB under 20 GiB (16 and 20 GB cards), 1 MiB / a quarter of the budget, at most 8192 MB, from 20 GiB (about 5,900 MB on a 24 GB card). | 1536 MB is the measured value; the build's sizes are not measured. | **Yes with 12 GB of VRAM or less**: watch "Dedicated GPU memory" (the title uses ~11 GB). |
| `HLE_ROOT_WINDOW_MB`, `HLE_WINDOW_KB`, `HLE_TEXTURE_STAGE_MS` | `12`, `1024`, `80` | Smaller windows of title memory (about 5 GB less committed), smaller texture steps at scene cuts. | Memory, from older lines. | No. |
| `HLE_PIPELINE_BOOK` | `1` | The pipelines the title creates are written down, for `hle warm`. | Tool for warming the cache. | No. |

## Settings in every preset (the base line)

Inherited from the tree this project started from; kept because the picture was complete
with them. Not re-measured one by one on this tree.

| Setting | Value | What it does |
|---|---|---|
| `HLE_FPS` | `60` | Light frames at up to 60 a second (the title's own limiter let through, its shortest simulation step following). Loading 30 -> 59 fps, pause 51-60, map 30 -> 42-50, game time 989-1012 ms a second; the world unchanged. |
| `HLE_RELAY` | `2` | Card-side copies relayed back in two stages (walls of the first room drawn in every run with it). **`0` if a DXGI device reset appears.** |
| `HLE_TEXTURE_NO_WAIT`, `HLE_RELAY_COPY`, `HLE_JOIN_COPIES`, `HLE_CARD_REHASH_RUNS`, `HLE_CARD_STEPS=2` | `1` | Texture fills and copies without extra waits; joined copies; landings told to the guards. |
| `HLE_INDIRECT_WINDOW`, `HLE_INDIRECT_BATCH=2` | `1` | Indirect draw arguments read through a window and batched. |
| `HLE_WIDE_BACK`, `HLE_MAP_THREADS` | `1` | Wide fetch-backs; page mapping on one thread. |
| `HLE_SHOW_AFTER` | `1` | Textures with page faults in the last tenth of a second shown a frame later. |
| `HLE_AMBIENT` | `0.8` | Estimate of the indirect light while ray tracing is off. |
| `HLE_THIN`, `HLE_JOIN_PARTS=8`, `HLE_UPLOAD_AHEAD` | `1` | List thinning, joined submissions, textures uploaded ahead of the lists (off with `-Safe`). |
| `HLE_KEEP_SHOWN` | `2` (the build's default is `1`; `-Safe` keeps `1`) | A slot written with another texture keeps showing the one it showed, of any kind of the same dimension, until the new one is made and uploaded; with `1` only one of the same kind in another place or size is kept, and the others read zeros, then the neutral texture. Measured once, blind, driving from the same save on the same road: with `2` no grey or missing textures were seen and loading looked a little quicker; with `1`, a flicker on the road's textures, a long frame and a car with missing textures. With `2`, 98,405 more slot changes kept their picture; no wrong texture was seen; no errors either way; texture uploads the same (2.8 ms, 31 MB a frame). One pair of runs only. |
| `HLE_HOST_EARLY` | on (build default) | The host GPU device made before the title starts, so its 30 s start-up watchdog does not end the run while AMD's driver reads its cache. |
| `HLE_NOTES_MAX` | on (build default; `0` walks every note) | A copy's check that nothing is new leaves out the 4 MiB pieces of the write journal whose highest note the copy holds, instead of walking each note; the answers are the same. In-run A/B in the cell, 16 pairs: notes walked 106,666 -> 35,144 a frame, the submitting thread's refreshes -0.48 ms a frame (16 of 16), frames -0.50 ms median (15 of 16), p90 -0.52 ms. Driving not measured. |
| `HLE_ASK_NARROW` | on (build default; `0` asks across gaps of 8 MiB as before) | A submission's ranges are asked about together only across gaps of 1 MiB (`HLE_ASK_NARROW_KB`) instead of 8 MiB: fewer MB walked and fewer written pages reset that no range holds, for a few more kernel calls; nothing is seen later. In-run A/Bs of 20 s phases: in the cell (23 comparisons) MB asked -231 a frame (23 of 23), frames -0.15 ms median (15 of 23); driving (24 comparisons) MB asked -284 a frame (24 of 24), kernel calls +75, frames -1.82 ms median (-2.3 %, 13 of 24). The copies' verifier of the line it was measured on found no miss in its phases while driving. |

## Measured, and left off

| Setting | Measured | Why off |
|---|---|---|
| `HLE_CARD_AWAKE` | Card at 100 % all the time, about 100 W more. | No frame gain worth it; `dynamic` (awake only while the submitting thread waits) is being tried. |
| `HLE_BUFFER_SKIP_WAIT`, `HLE_SYNC_FINE` | Frames -1.4 % and -1.6 %, inside the noise. | The resident waits are not on the submitting thread and guard against device losses; `SYNC_FINE` to try in the city. |
| `HLE_LANE_CORE` | +0.4 % on top of `HLE_CCD` (5 of 12 pairs). | No gain. |
| `HLE_ASK_EARLY` | In-run A/B in the cell (2026-12-04, 20 pairs): without it frames -0.45 ms median (-1.2 %, lower in 14 of 20 pairs, higher in 1), p90 -0.47 ms; all threads' waits for the write watch's held ranges -1.69 ms a frame (20 of 20); the submitting thread asks the write watch as long either way (5.8 ms a frame). Turned around (21 pairs): +0.35 ms with it. | Its rounds (~300 pieces, 5 ms a frame) save the submissions nothing and make them wait. Was in `-Tuned` (`2`) until then. Driving and loading not measured. |
| `HLE_SWEEP_CHUNKED` | The sweep's look over the title's textures a chunk at a time and outside the table's lock, at most 128 MB let go a look. The look itself: 19.6-35.0 ms without it against 2.1-9.9 ms with it (4 looks against 18, no overlap), the same bytes let go (642-770 MB a phase against 685-779), the card no higher. But the frames do not move: where the room rule runs at all (driving, the card full) the scene itself makes 12-29 frames over the median +20 ms every 5 s, with peaks of 107-267, so one stall of 30 ms is one of twenty; and standing still the look has nothing to let go (copies are kept 600 s). | No frame gain to be had: the whole sweep is 0.07 ms a frame of a 40 ms submitting thread. Kept for the pathological case (after a long stand still thousands of copies pass the 600 s mark at once: 46.5 ms in one look without it, 3.6 ms with it). Before it goes into a preset: the card past 95 % of its budget has never run in game. |
| `HLE_PORT_BUFFERS` | Port 1 also for title buffers above 4 GiB lying in one stretch of a section (about 80 small ones, 15 MB): the submitting thread's snapshots 4.5 -> 2.6 ms a frame, 10 MB a frame less compared (an older line, standing, four runs). But the title shows the same pages inside bigger buffers (9-64 MB) that get a copy, and the card's writes into the placed ones do not reach those copies. Verifier drives (2026-12-05, a line with a copies' verifier, `HLE_LEVER_VERIFY`, not on this one): 143 misses with it (168-209 per million comparisons), 0 in about 800,000 comparisons without it. | Copies the card reads keep old bytes (no picture defect seen in those drives). Was in `-Tuned` (`1`) until then. A variant placing only the buffers whose pages no other buffer shows (`HLE_PORT_ALONE`, on that line only) had 0 misses but placed 1.2 % of these buffers' bytes. |
| `HLE_LIST_POOL_IDLE_S` | At 10 s most lists let go were made again within minutes. | Churn. |
| `HLE_TITLE_FPS` | The whole title at N, the world too. | Off by default: the world at the title's own rate. |
| `HLE_BVH_BUILDER` (`-RayTracing`) | About a third slower, lit interiors. | Not measured on this tree yet (issue 2). |

Being ported, off until measured: driving pipeline waits and texture queue order, the vegetation
flicker fix, light without ray tracing, FSR and frame generation.

Written here and measured once in game:

| Setting | What it is | State |
|---|---|---|
| `HLE_MESH_ONE_DIM=1` | An indirect mesh record runs as its first count alone, `(x, 1, 1)`. A console mesh dispatch is one-dimensional and a direct one has always run so; the counts after the first are whatever the title's pass left there. Its terrain tessellation stores them as `(n, 0, 0)`, which multiplied out ran no group at all: beaches and terrain could be shaded black. The only records it changes are those whose second or third count is zero. | Off in the layer itself; `scripts/play.ps1` turns it on. Measured in game on a beach on foot, one run each way from the same save: off, the wet shore is black in stripes; on, it is drawn right. The log shows 0 records refused a frame in both runs and no errors or warnings. Not tried driving. Records it changes charge the list's budget where they charged nothing, so a long list could reach its cap sooner: watch the records refused a frame in the log. |
| `HLE_VRAM_PRIORITY=1` | The card copies the host itself writes (render targets, depth buffers, textures shaders write through unordered views; not reserved ones) and the memory ray-tracing shaders reach by address (its directory and each arena) are asked to stay on the card first (`SetResidencyPriority`, high): past the card's budget, Windows moves other memory out before them. A line at the first ask and at every power of two, `vram priority (HLE_VRAM_PRIORITY)`, with the asks the driver refused. | Off by default. One drive here (diagnostics build, 2026-12-05, about 3 minutes in the world, with the two settles below on): 10 lines, no ask refused; frame rate and memory as without it, within the noise (the card's memory was never full: at most 19,502 MB in use). Where it could help: a card whose memory is full (12 GB or less, or a high `HLE_CARD_BUFFERS_MB`), where a target moved out costs a long frame. What to look at: long frames and the card's use in `memory housekeeping`, one run each way from the same save. Ported from a community change. |
| `HLE_TARGETS_ROOM_SETTLE=1` | The room the texture queue leaves for render targets (`HLE_CARD_ROOM_FOR_TARGETS_MB`, 3,072 MB, less what the targets hold) is given back once they stop growing: from 10 s after they reach a floor, at most 256 MB stays kept. The floor is half of that room, or 768 MB while the world is drawn, told by the draw rate (1,000 draws a frame or more for 20 s; out again after 5 s under it), because at 1280x720 and 1920x1080 the targets never reach half. Under the floor the 10 s start again. | Off by default. One drive here (2026-12-05, with the switches above and below): it never acted, no line. Without it, at outputs under 3840x2160, where the targets hold less (about 1.0-1.5 GiB at 1280x720-1920x1080, the community change's counts), the rest of the 3,072 MB is never the textures'. What to look at: texture copies let go for room and textures shown late in `memory housekeeping`, at 1080p or 1440p. Ported from a community change (its settle rule, and a later fix's floor for the world). |
| `HLE_SHARED_TIGHT_SETTLE=1` | While the PC's memory shared with the card is near its budget (from 90 % until under 85 %: the warning's own look, once a second), a submission sent ahead settles the card's work in the air, at most once every 250 ms and never twice for one submission. Flights in the air hold command memory and copies the next allocations want there, and past the budget the system refuses memory to the card and the run ends (`E_OUTOFMEMORY`). A line at the first settle and at every power of two, `shared tight settle (HLE_SHARED_TIGHT_SETTLE)`. | Off by default. One drive here (2026-12-05, with the two above): it never acted, no line, as expected: this PC's 32 GB never came near the budget (no warning in any run). For PCs of 16 GB of RAM or less whose runs end with `E_OUTOFMEMORY`. Each settle costs the overlap of the card's work with the next submission. Ported from a community change (there: its own look at the budget, with a percent of its own). |
| `HLE_INTENT_COUNT=1` | The title's allocator of resource memory (its heaps 0 and 2) and its freeing are hooked (the bytes of both, and where they jump, checked first: any other image is left alone, with a warning) and tell the layer, for each buffer and texture placed there, how the title declares the CPU uses it: 0 the card only, 1 the CPU writes, 2 the CPU reads, 3 both. A line every 5 s, `memory by intent (HLE_INTENT_COUNT=1)`, counts a frame, by those classes and memory never told of, what the layer does: refreshes and the MB of their ranges, bytes copied up, shader writes followed (MB of their ranges), textures copied back; what the runtime's streaming, what shaders wrote put back (told again once it is in) and writes seen at the other addresses of the same pages let go of memory brought up; with the two safety counts for `HLE_INTENT=1`: bytes copied into card-only memory after it was brought up whole (the CPU changed it after all), split by where they fell (after a landing of what shaders wrote, on pages shown at other addresses, else the first time in the allocation or again; the first 32 of a run and one in 1,024 after in a line of their own, `copied into synced card-only memory`), and our CPU copies that read card-only memory. Nothing that is done changes. | Off by default. Run in game here on eight drives (diagnostics build, 2026-12-05/06): the hook takes, and our CPU copies that read card-only memory stayed 0 in all. Copies into card-only memory after it was brought up whole, with the fixes of 2026-12-05/06: about 100 every 5 s while driving, and about 130 MB when the world first loads; with `HLE_CHANGED_BYTES=intent` all of them (392 MB in one drive) took the very bytes already there, so on that drive the title did not write that memory after all. |
| `HLE_INTENT=1` | `HLE_INTENT_COUNT=1`, and the conservative mode: card-only memory on 4 KiB pages of its own, once brought up whole, is not refreshed again (no step, no asking the kernel, no copy) until something of ours writes there or at another address of the same pages (the runtime's streaming and what shaders wrote put back included), it is remapped, unmapped or freed, or another allocation lands on it; what shaders write in it stays on the card (no snapshot, compare or copy back); a picked view's writes in it are not declared; and a texture in memory the CPU never reads (access 0 or 1) is not copied back. The line adds what was skipped. It holds for the whole run (no `HLE_AB`): card-only memory the card wrote while it was on is right only on the card. | Off by default. One drive here (diagnostics build, 2026-12-06, after the counting drives above): no missing or stale surfaces seen, and our CPU copies that read card-only memory stayed 0. No gain that shows: it skipped 9 % of the refreshes of card-only memory, 16 % of the shader writes followed there and the textures copied back from it (3.9 a frame), while about 9 of every 10 MB copied up are memory never told of, which it does not touch; what it skipped is worth about 1-1.5 ms a frame (an estimate), under the 5-10 ms that drives differ by; copying back stayed at 6.5 ms a frame, mostly memory the CPU reads. On another PC, only after an `HLE_INTENT_COUNT=1` run with both safety counts at 0 in the same places, or with the diagnostics build's `HLE_CHANGED_BYTES=intent` showing those copies bring no new bytes. Where it comes from: a community project measured on its PC 98.5 % of the memory of these heaps (956 of 971 MB) never read by the CPU, copies back 8.8 -> 0.5 ms a frame and compare passes 42-44 -> 1. Missing or stale surfaces: `HLE_INTENT` off first. |

Written here, not run in game yet:

| Setting | What it is | State |
|---|---|---|
| `HLE_LOOP_TRIPS=1` | A translated loop whose trip count the program fixes (a counter that starts from a constant, steps by constants and leaves on a compare with a constant) runs every iteration, up to 65,536, instead of stopping at its stage's cap (pixel 128, vertex and mesh 256, compute 4,096). The cap is there for loops whose count comes from data the host may not have yet. The title's three programs that fill its environment-BRDF tables loop 256 and 512 times: at the cap of 128 every pixel was discarded, so the tables were never written. A census of the title's 26,503 programs found no other constant-trip loop past its cap. | Off. It changes the translation: the first start with it on translates the shaders again (minutes, once). Not run in game yet; what to look at is the reflections on cars, glass and wet roads. |
| `HLE_INLINE_F64=1` | A float inline constant (0.5, -0.5, 1.0, -1.0, 2.0, -2.0, 4.0, -4.0, 1/(2 pi)) in a 64-bit integer operand reads as the double it stands for, as the compiler's backend encodes it: in the 64-bit shifts, the addend of `v_mad_u64_u32`, the 64-bit compares and the 64-bit sources of the scalar operations. Off, the vector reader zero-extends the float's 32 bits and the scalar one puts their sign above them. The 64-bit float operations read the double either way. | Off. Not run in game. A census of the title's 26,503 shader containers (44.4 million instructions) found no such operand: its translations are the same either way, so this is a correctness fix for programs the title does not have. Part of the translation: the shader cache keys on it. |
| `HLE_SAMPLER_BIAS_CLAMP=1` | An immediate sampler's LOD bias is clamped into D3D12's static-sampler range, [-16, 15.99], when its pipeline's root signature is made. The console's field is a signed 6.8 fixed-point number, [-32, 31.996]; the host refuses a root signature with a bias outside its range and the pipeline is not made. The first 8 clamps, then every power of two, are logged. | Off. Not run in game. A census of the title's 145,993 sample sites with constant sampler words (6,105 programs) found the biases 0, -1.5 and -0.5 only, and the latest 29 run logs have no "root signature:" warning: a safety net for the title. |
| `HLE_WINDOW_POOL_MB=256` | The buffer of a window of title memory that goes is kept, by its kind (card memory the CPU maps, or the PC's memory) and size, and the next window of exactly that kind and size takes it, zeroed as a new one is, instead of making one: windows are let go and made again all the time, and each made its buffer anew (a driver allocation, made resident and waited for while the windows' table is held for writing; 130-160 buffers a second are made and freed while driving, all kinds together). Only a buffer nothing else holds; not windows with a card side of their own nor windows in place. At most that many MB kept (4096 at most); one no window took for 3 s goes. The PC's ones go, and none are kept, while the PC's memory is short (pressure, the memory shared with the card near its budget, an allocation refused); the card's ones go when no window could go to the card (past the 92 % windows stop at, kept ones counted free) or commit is critical. A line every 5 s, `window buffers (HLE_WINDOW_POOL_MB=...)`, says what was reused, made, kept and given back. Diagnostics builds: `HLE_AB=<s>,HLE_WINDOW_POOL_MB` (256 unless set). | Off (not set: nothing kept, as before). Not run in game yet. What to look at, driving: the line's reused against made, the card's use and the texture copies let go for room in `memory housekeeping` (kept card buffers count as the card's use: up to 256 MB more copies let go), long frames, page faults and kernel time a frame, free RAM. Ported from a community change (there: the PC's memory only, measured on another PC: window buffers made 1,645 -> 563 MiB a minute, stalls over 50 ms 4.3 -> 1.6 a minute, single sessions). |
| `HLE_PRESENT_PACE=1` | Even presents: the host's Present waits until 92 % of the recent mean time between presents has passed (a mean of the last ones, weight 0.1, intervals of 5-100 ms only), at most 15 ms, nothing while that mean is under 20 ms (videos, loading screens, menus, light frames at 60). The world's frames come in uneven pairs: in nine of our runs of 2026-12-01/02, 84-94 % of them alternate (31 then 45-65 ms), the mean change from one frame to the next 22-58 ms. The wait is on the thread that presents: our submit thread with `HLE_THIN=1` (every preset but `-Safe`). `HLE_AB=<s>,HLE_PRESENT_PACE` switches it inside one run (diagnostics builds). With it the frame-rate line says every 5 s how many presents were held and how long, and the mean change from one present interval to the next. | Off by default; never run in game here. Where it comes from a tester (RX 7900 XTX, Ryzen 9 5950X, with two other switches of the same change on): median frame 72.5 -> 73.7 ms, p95 89 -> 82 ms, worst 1 % low over 5 s 381 -> 253 ms: smoother, not faster. To measure: an in-run A/B driving and standing, the mean change from one interval to the next and frames over 50 ms against the frame median. |
| `HLE_NULL_COPIED=1` | The two plain null views (a 2D texture view and a raw buffer view, for slots whose view the host cannot make, slots made null again, raw twins cleared) are made once in a heap the card does not see and copied where one is wanted, not made in each slot. The frame-rate line counts null views made a frame (plain texture, plain buffer, of those the copied, others) with the switch off too. `HLE_AB=<s>,HLE_NULL_COPIED` switches it inside one run. | Off by default; never run in game here. Where it comes from: making them took 9.2 of the 20.9 ms a frame the heaps' records cost, the frame 0.8 ms shorter. Here the heaps' records found 8,300-10,300 slots a frame without a view (a run of 2026-11-27) and making what they mirrored took 10.4-13.2 ms a frame; the count says how many null views that is. A copy is the very descriptor a making gives (WARP test). To measure: the count first, then an in-run A/B of the heaps' records' making time. |

## Engine switches (the start window's Engine tab)

Each is passed by the window only away from the program's default. None of them was measured in
game on this tree yet: an A/B from the window, one run each way from the same save, is what tells.

| Setting | Default | What it does |
|---|---|---|
| `HLE_PIPELINE_WAIT_MS` | `500` | How long a frame may wait in all for pipelines still being made; past it, a draw whose pipeline is not made yet is left out of that frame (it shows a frame or more late). Less: fewer long frames where the title meets new pipelines, more things that show late. |
| `HLE_LIBRARY_DELTA` | on | The pipeline library earlier runs saved is kept as it is, and a run's new pipelines go to a second, small library beside it: a save no longer writes the whole library (up to 1,352 MB) again. `0`: one library, as before. |
| `HLE_SHADER_PACK` | on | The shaders' translations in one file a translation key, checked record by record, in place of a file each. `0`: a file a translation. |
| `HLE_ROOT_SHARE` | on | Pipelines with the same root signature share one, so the root arguments bound stay bound from one pipeline to the next. `0`: one for each pipeline. |
| `HLE_BC7_DICTIONARY` | on | BC7 dictionary entries of packed textures read whole. Read as before, every index of those entries landed one pixel early, and so did every block predicted from them (2,101,646 of the title's 2,866,176 BC7 blocks differed from the reference decoder). A picture fix, not a speed one. |
| `HLE_BCPACK_FAST_BC7=1` | off | BC7 blocks made from indices kept packed in 64-bit fields: the same bytes (checked over 4,096 varied records), on a CPU with BMI2; elsewhere the usual way runs. |
| `HLE_PARTLY_CLAMP=1` | off | A placed texture mapped only in part is shown from its first whole level instead of black, and whole again when all of it is there. Our runs have 4,114 to 4,546 uploads of textures not all mapped. Its slots are made again at each change: a CPU cost, off until an A/B. |
| `HLE_TEXTURE_MIP_DROP=<n>` | `0` | Host copies of placed textures of at least 1024 texels start n levels lower (at least two kept; `HLE_TEXTURE_MIP_MIN_SIZE` for the size): less card memory, blurrier. For 8-12 GB cards. |
| `HLE_F32_DENORM=ftz\|preserve` | not set | How translated shaders treat 32-bit denormal floats. Part of the translation key: changed, the shaders are translated again (minutes, once). |
| `HLE_HDR_CLAMP=1` | off | A pixel shader's float colour outputs held in [-65024, 65024] and NaN made 0, after the NaN guard that is always on: against white or black dots from values past a 16-bit float target. Part of the translation key. |
| `HLE_LDS_BOUNDS=1` | off | Shared-memory reads past what the shader's header declares read 0, writes there are skipped. Part of the translation key. |

Fixes always on (switch to go back where there is one): the texture layout's bank rotation; a
sampler's record met in a heap of views gets a null view instead of an invalid call (logged);
uploads made ahead of the lists only for staging buffers already filled (the others handed back and
made at draw time); and a partly mapped texture read as all zeros is read again instead of kept
(`HLE_ZERO_READ_AGAIN=0`: kept, as before). With ray tracing on, the structure builder's look for instances
in a list's upload memory stops at the end of that list's request instead of reading the other lists' uploads
side by side (`HLE_UPLOAD_SCAN_ONE=0`: as before; reported elsewhere at 34 -> 44 fps in a crowded place).

## The start window's Tuning tab

The tab lists the presets' switches above by what they do, each at the preset's value until set by
hand (its box shows that value: "the preset's: near"). One set by hand goes over the preset as
`play.ps1 -More` does, and More (the Engine tab) goes over both. On is `1`, off is `0`; the
numbers are passed as they are. For an assistant: when someone names a switch by its name on the
tab, this is the setting.

| On the page | Setting | Values offered |
|---|---|---|
| Skip reading back CPU-only buffers | `HLE_SKIP_WC_BACK` | on, off |
| Threads on two-CCD Ryzens | `HLE_CCD` | near, far ("all on the other CCD"), off |
| Constants read in place | `HLE_PORT_CONSTANTS` + `HLE_PORT_CBV` | on, off (changes the translations' key) |
| Heap records at submit time | `HLE_PORT_JOURNAL` | on, off |
| Heap pass shared and early | `HLE_HEAP_PASS_WIDE` + `HLE_HEAP_PASS_EARLY` | on, off |
| Shared lock of the guards | `HLE_PORT_GUARD` | on, off |
| Descriptor writes told | `HLE_PORT_DESCRIPTORS` | on, off |
| Buffers above 4 GiB in place | `HLE_PORT_BUFFERS` | on, off (off in every preset: copies kept old bytes) |
| Records compared in place | `HLE_SYNC_IN_PLACE` | on, off |
| Threads translating lists | `HLE_THIN_THREADS` | 2, 4, 6, 8, 12 |
| The game's idle threads | `HLE_TITLE_PRIORITIES` | below normal (`1`), as the game sets them (`0`) |
| Submissions joined into one | `HLE_JOIN_PARTS` | 1, 4, 8, 16, 32 |
| Card copies relayed back | `HLE_RELAY` | two stages (`2`), one stage (`1`), off (`0`) |
| Even frame pacing | `HLE_PRESENT_PACE` | off (the default), on |
| Page-mapping views on demand | `HLE_SOFT_VIEWS` | on (`copies`), checked (`verify`), off |
| Page pool in sections | `HLE_SECTION_MB` | 128, 256, 512, off |
| RAM locked for in-place memory | `HLE_INPLACE_MB` | 768, 1536, 3072, 4096 |
| Buffer copies in card memory | `HLE_CARD_BUFFERS_MB` | 512, 1024, 1536, 2048, 4096 |
| Windows in card memory (BAR) | `HLE_WINDOWS_BAR_MB` | off, 2048, 4096, 6144 |
| One pool of list preludes | `HLE_PRELUDE_POOL` | on, off |
| Keep list memory in use | `HLE_CHUNK_TRIM_IDLE` | on, off |
| Host lists only while recording | `HLE_LIST_LAZY` | on, off |
| Reuse window buffers | `HLE_WINDOW_POOL_MB` | off (the default), 256, 1024, 4096 |
| Idle textures checked | `HLE_TEXTURE_TURN` | every 8th, 16th, 32nd, 64th, 128th frame |
| While a new texture loads, show | `HLE_KEEP_SHOWN` | the old one of any kind (`2`), of the same kind (`1`), nothing (`0`) |
| Textures being paged shown later | `HLE_SHOW_AFTER` | on, off |
| Terrain mesh fix | `HLE_MESH_ONE_DIM` | on, off |
| Empty views copied, not made | `HLE_NULL_COPIED` | off (the default), on |

The page does not show the resource counter's switches; the Graphics page has them: `HLE_HUD`
(unset: as F3 last left it; `1` shown; `hidden`; `0` off), `HLE_HUD_CORNER`, `HLE_HUD_SIZE`,
`HLE_HUD_CARD=0` and `HLE_HUD_GRAPH=0` (README.md, "The resource counter").

## When something is wrong

| Symptom | Try |
|---|---|
| Anything | `-Safe`, then add back one thing at a time with `-More`. |
| DXGI device reset / device lost | `-More @{HLE_RELAY='0'}`. |
| The title ends at start-up after about 30 s | Keep `HLE_HOST_EARLY` on (default); let the driver's shader cache build once. |
| The title stops before its first frame at every start, and the log says `XMemVirtualAlloc refused` with `flags=0x7` and os error 8 ("not enough memory resources") | `-More @{HLE_LOW_HOLD='1'}`: 192 MB below 4 GiB is held from the start for the title's 32-bit memory and given back just before the title asks for it (address space only: no memory used). More RAM or a larger page file does not help: what is missing is room below 4 GiB, not memory. Checked on the PC the numbers here come from by filling the low 4 GiB on purpose: without it the title stopped before its first frame with that error, with it the title started and played. Off by default: never needed there otherwise (42 starts read), and in two pairs of runs with and without it frames were 3 and 12 ms slower with it on, inside the spread between runs, with no known cause (the hold lives only in the first seconds, before the first frame). |
| Card memory full (12 GB or less) | Use `-Tuned`, not `-RX7900XTX`; lower `HLE_CARD_BUFFERS_MB`. |
| The run ends with `0x8007000E` (`E_OUTOFMEMORY`: "no upload buffer", "no shared buffer", a host list that did not close) | The failure line says what ran out. Little left to commit: a larger page file ([requirements](requirements.md#page-file-32-gb-of-ram-or-less); `scripts\pagefile.ps1 -Set` sets it, asking first). The PC's memory shared with the card near its budget (Windows makes it half the RAM; a warning says so at 90 %): fewer windows in the PC's memory, so resizable BAR (Smart Access Memory) on; the layer then puts them on a 16 GB card itself when the PC has about 20 GB of RAM or less. Seen on one PC with 16 GB of RAM and a 16 GB card, before that rule existed; the rule itself is not measured. Not run in game: `HLE_SHARED_TIGHT_SETTLE=1` settles the card's work in the air while that memory is near its budget. |
| The interface too large, menus overlapping | An output below 3840x2160 (`HLE_OUTPUT`, the start window's Resolution): leave the title's own 3840x2160, scaled to the screen. |
| The picture stretched or with bars where it should not have them | `-More @{HLE_FIT_BARS='0'}`: stretched to the monitor, as before. |
| The PC pages (16 GB of RAM or less) | A page file of three times the RAM (`scripts\pagefile.ps1` says what there is); resizable BAR on; lower `HLE_INPLACE_MB`; keep `HLE_PRELUDE_POOL` on; nothing else running. 32 GB of RAM is what everything here is measured with. |
| Dark rooms, missing walls | `HLE_SKIP_WC_BACK=0`, `HLE_SOFT_VIEWS=off`, one at a time. |
| Long frames while driving | Expected: pipelines met for the first time (README, Known limits). `-Warm auto` (default) makes the ones earlier runs drew with before the next start, so a second drive through the same places has fewer. |
| Missing textures for minutes after an update | The shader cache key changed: `-Warm auto` translates everything before the start; check that `hle shaders` and the run's log print the same "shader cache key" line. |

## How to measure on your own PC

Use a diagnostics build (`cargo build --locked --profile diag -p hle --features diagnostics`)
and an in-run A/B: `-More @{HLE_AB='20,HLE_SKIP_WC_BACK'}` turns the named switch on and
off every 20 s while you stand still; `python -I diagnostics/logs/ab_core.py <log> <first phase>
<last phase>` gives the median of each side and each ON phase against its OFF neighbours (leave
out the phases before you stood still). Switches that can change while the title runs:
`HLE_CCD`, `HLE_CHUNK_TRIM_IDLE`, `HLE_JOIN_PARTS`, `HLE_PORT_DESCRIPTORS`, `HLE_PORT_GUARD`,
`HLE_SWEEP_CHUNKED`,
`HLE_HEAP_PASS_EARLY`, `HLE_HEAP_PASS_WIDE`,
`HLE_PORT_JOURNAL`, `HLE_PRELUDE_POOL`, `HLE_SKIP_WC_BACK`, `HLE_SYNC_IN_PLACE`,
`HLE_TEXTURE_TURN`, `HLE_UPLOAD_AHEAD` and a few more (`crates/hle-gpu/src/ab.rs` and its callers). Any other
setting: two runs each way, and treat differences under ~15 ms as noise.
