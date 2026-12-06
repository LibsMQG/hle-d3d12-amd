# Changelog

Frame rates are medians of the log's frame lines in the 3D scene, diagnostics
build, on the PC in the README. Commit hashes in the entries before 2026-12-02
are of the history before the repository was started again from one commit;
they are not in this one.

## The write watch asked less; buffers above 4 GiB in place off (2026-12-06)

Two changes to the write watch are on by the build's default now, each kept
after its own in-run A/B on the PC in the README (diagnostics build, phases of
20 s):

- `HLE_NOTES_MAX` (`0` turns it off): a copy's check that nothing is new leaves
  out the 4 MiB pieces of the write journal whose highest note the copy holds,
  instead of walking each note. The answers are the same; the tests compare both
  ways. Standing in the cell, 16 pairs: notes walked 106,666 -> 35,144 a frame,
  the submitting thread's refreshes -0.48 ms a frame (16 of 16), frames -0.50 ms
  median (15 of 16). Driving was not measured.
- `HLE_ASK_NARROW` (`0` turns it off): a submission's ranges are asked about
  together only across gaps of 1 MiB (`HLE_ASK_NARROW_KB`) instead of 8 MiB.
  Standing, 23 comparisons: MB asked -231 a frame (23 of 23), frames -0.15 ms
  median (15 of 23). Driving, 24 comparisons: MB asked -284 a frame (24 of 24),
  frames -1.82 ms median (-2.3 %, lower in 13 of 24).

`play.ps1 -Tuned` and `-RX7900XTX` no longer set `HLE_ASK_EARLY=2`. Standing, 20
pairs: frames 0.45 ms lower without it (-1.2 %, lower in 14 of 20, higher in 1),
and all threads waited 1.69 ms a frame less for the write watch's held ranges;
the submitting thread asked the write watch as long either way. Driving and
loading were not measured.

They no longer set `HLE_PORT_BUFFERS=1` either. The title shows some pages both
inside small buffers above 4 GiB and inside bigger buffers that get a copy: with
port 1 placing the small ones, the card wrote them in place and the bigger
copies kept old bytes (verifier drives on 2026-12-05: 143 misses with it, none
in about 800,000 comparisons without; no picture defect seen). The start
window's Tuning tab shows it off in every preset.

Each gain was measured alone, against the same build without it; they were not
measured together.

## The memory switches run in game (2026-12-06)

The five memory switches of 2026-12-05 have been run in game on this PC (diagnostics
build), and `docs/tuning.md` now says what each did. `HLE_VRAM_PRIORITY=1` asks and
no ask is refused; the two settles never acted, as nothing came near a budget. With
`HLE_INTENT_COUNT=1`, on eight drives, our CPU copies that read card-only memory
stayed 0, and the copies into card-only memory after it was brought up whole took
the very bytes already there (`HLE_CHANGED_BYTES=intent`, 392 MB in one drive). One
drive with `HLE_INTENT=1`: no missing or stale surfaces, but no gain that shows. It
skips 9 % of the refreshes of card-only memory, while about 9 of every 10 MB copied
up are memory the title never told of. All five stay off by default.

## Changed bytes: whether the intent not kept brought anything new (2026-12-06)

A third counting drive with the fix below (diagnostics build, about six
minutes in the 3D scene) had the first safety count as before, split by where
it fell: 78 % after a landing of what shaders wrote there, the rest the first
time in an allocation (the line on entering the 3D scene) or again. The log
names one host copy for each allocation it shows, and the count is of bytes
taken, not of bytes that differ: the copy may be taking again what it holds
already. After a landing it does, by the code (the landing writes the same
bytes into the copy); for the other two no line said. `HLE_CHANGED_BYTES`
(diagnostics build) now tells it: with `HLE_INTENT_COUNT=1` it also counts the
copies into synced card-only memory by the same places, asked before the
copies of an update on the range the count asks of after them, with the bytes
copied and the bytes that differ from what the copy held, and gives the first
32 that took bytes that differ (one in 1,024 after) a line of their own.
`HLE_CHANGED_BYTES=intent` looks at those copies only, so the run is about as
fast as without; `1` looks at every copy as before. The copies taken page by
page (`changes_only`) are looked at too now. Nothing changes with the switch
off, and nothing is built in without the diagnostics feature.

## The start window is a program: hle-launcher.exe (2026-12-06)

`launcher.cmd`, `start.cmd`, `scripts\setup.ps1` and the desktop shortcut now
open `hle-launcher.exe` (`apps/hle-launcher`): the start window's choices in a
page drawn by WebView2, built into the exe (no network, no browser menus or
keys in a release build), over `scripts\launcher.ps1`, which stays the engine.
The PowerShell window is gone: `launcher.ps1` with no switch opens the exe
(built first when it is not there yet: `cargo build --release -p
hle-launcher`), and `setup.ps1` builds it with `hle.exe`. All the PowerShell
window did is in it. Home: what is ready, what to look at first, this start's
main choices, the preload with Preload now and what is still missing of it,
the last start, and Start, which offers AMD's DLLs once when FSR is on and
none are found. Display, Graphics, Game and Loading hold the everyday choices;
Expert adds every setting and the Engine (with the caches and Empty the
caches), Tuning, Files (Browse and Auto for the paths, Get AMD's DLLs, All
settings, the desktop shortcut), Memory (the page file, measured in the
starts made from the window, and Set it) and Output (what the start prints,
as it prints it) tabs. While the title runs the window reads the PC's commit
once a second for the Memory tab, and nothing else. New `launcher.ps1`
switches for it: `-Memory`, `-MemoryRun`, `-Caches`, `-EmptyCaches`, `-Keep`,
and `-Plan` as JSON; `-Spec` writes the choices and their words as JSON
(`apps/hle-launcher/src/ui/spec.json`, which a test compares with it).
`hle-launcher.exe -Shot <png>` photographs the window off the screen and
writes what the page found out of place (text cut, parts outside it): the
check used here. Not yet run on another PC, at another scale than 100 % or on
Windows 10. The asset policy now takes `.html` (the page).

## Memory by intent: told after the write, at every view, and why (2026-12-05)

With the fix below, a second counting drive (diagnostics build, about five
minutes in the 3D scene) had the first safety count at 75-118 copies every
5 s instead of 430-570, and 2-3 MB instead of 9-15 MB; not 0. One line, on
entering the 3D scene, held some 130 MB in every run, before the fix and
after. Two more ways our own writes could leave memory synced, found in the
code: what shaders wrote, landed through the guards, told the registry before
the write, so a refresh in between could bring the allocation up whole and
then take our bytes for the title's; and bytes written at one address of
pages the title shows at others too let go only the first. Now the landing is
told again once it is in, and every write of ours (landings, copies at
submission, the runtime's streaming) also lets go the memory at the other
addresses. The line splits the first safety count by where it fell: after a
landing of what shaders wrote there (4 frames), on pages shown at other
addresses too, else the first time in its allocation or again, and says what
the telling after the write and the other addresses let go. The first 32
such copies of a run, and one in 1,024 after, get a line of their own: the
address, the bytes, the allocation, and how many frames ago it was made and
brought up. Nothing changes with both switches off.

## Memory by intent: the writes of ours it missed (2026-12-05)

The first run with `HLE_INTENT_COUNT=1` (diagnostics build, about ten
minutes of a drive) never had the first safety count at 0: some 450-570
copies every 5 s went into card-only memory brought up already. They went
with the textures copied back, nearly one for one: our own writes, not the
title's. Three writes of ours into title memory did not tell the registry,
so the memory stayed synced: a texture shaders wrote, copied back; what
shaders wrote, landed through the guards or beside them; and the runtime's
streaming (DirectStorage reads and pages a mapping call filled, through
`kernel_will_write`). Now each lets the memory there go. The first two do
not happen with `HLE_INTENT=1` in synced card-only memory, but they made the
count say the title broke its word. The streaming did matter: with
`HLE_INTENT=1`, bytes streamed into an allocation already brought up would
never have gone up to the card. The line says what streaming and the copies
back let go, and that the MB after refreshes and shader writes are those of
the ranges asked, not bytes moved. Nothing changes with both switches off.

## Memory by the title's intent, and three memory switches (2026-12-05)

None of this was run in game yet; all of it is off by default.

`HLE_INTENT_COUNT=1`: the title's allocator of resource memory and its
freeing are hooked, after their bytes are checked, and tell the layer how the
title declares the CPU uses each buffer and texture placed in its heaps 0
and 2 (the card only, the CPU writes, the CPU reads, both). A line every 5 s
counts what the layer does for each class, with two safety counts.
`HLE_INTENT=1` also leaves card-only memory on pages of its own to the card
once it was brought up whole: no refresh, no following of shader writes, no
copy back, for the whole run. A community project measured copies back
8.8 -> 0.5 ms a frame on its PC with that mode.

`HLE_VRAM_PRIORITY=1` asks Windows to keep the host's own render targets,
depth buffers, unordered-access textures and the ray-tracing memory by
address on the card first. `HLE_TARGETS_ROOM_SETTLE=1` gives back the room
kept for render targets once they stop growing (a floor of 768 MB while the
world is drawn, told by the draw rate). `HLE_SHARED_TIGHT_SETTLE=1` settles
the card's work in the air while the PC's memory shared with the card is
near its budget, for PCs of 16 GB of RAM or less. Ported from community
changes; docs/tuning.md says what to look at.

## A resource counter in game, a Tuning page (2026-12-05)

None of this was run in game yet.

A resource counter in a corner of the picture, in both builds: frames a
second, the frame time and the 1 % low, a graph of the last frames, the card
busy, its memory used of its budget, the processor (the whole PC and the
game's share), the RAM and the pipelines being made; with frame generation,
the frames shown and the game's own. F3 shows and hides it, and the next start
remembers it (shown the first time). `HLE_HUD=1|hidden|0`,
`HLE_HUD_CORNER`, `HLE_HUD_SIZE`, `HLE_HUD_CARD=0` (text with a thin rim, no
card) and `HLE_HUD_GRAPH=0`. Its numbers come from the program's own clocks
and Windows' counters, every half second; the picture is drawn on the CPU,
copied up only when it changed and blended over the frame in one draw. In
the diagnostics build F3 shows the numbers panel with it.

The start window has a seventh page, Tuning: the presets' measured switches
named by what they do ("Threads on two-CCD Ryzens", "Constants read in
place", "Page pool in sections"...), in three groups, each at the preset's
value until set by hand, its box showing that value. The setting's name and
what it measured are in its tooltip and in docs/tuning.md. The Graphics page
has the counter's choices.

With ray tracing on, the structure builder's look for instances in a list's
upload memory stops at the end of that list's request instead of reading the
other lists' uploads side by side (`HLE_UPLOAD_SCAN_ONE=0`: as before).

## Caches kept lighter, texture fixes, an Engine page (2026-12-05)

None of this was run in game yet; the switches that change the picture or
the timing are off until an A/B says what they are worth.

Pipelines and shaders. The library earlier runs saved is kept read only, and
the pipelines a run makes go to a second, small library beside it: a save no
longer writes the whole library (up to 1,352 MB) again for a handful of new
pipelines (`HLE_LIBRARY_DELTA=0`: one library). The shaders' translations go
to one file a translation key, each record checked (`HLE_SHADER_PACK=0`: a
file each). Pipelines with the same root signature share one, so the root
arguments bound stay bound (`HLE_ROOT_SHARE=0`: one each). All three on.

Packed textures. The BC7 dictionary's entries are read whole: read as before,
every index of entries 1-254 landed one pixel early, and so did every block
predicted from them (2,101,646 of the title's 2,866,176 BC7 blocks differed
from the reference decoder, none now; `HLE_BC7_DICTIONARY=0`: as before). The
lanes are decoded with AVX2 (2.5 to 3.8 times as fast on the title's
streams); `HLE_BCPACK_FAST_BC7=1` (off, needs BMI2) makes BC7 blocks from
indices kept packed, the same bytes.

Textures. Tile modes with bank rotation, the 64 KiB undefined layout of tiled
resources and three more of the console's formats are laid out as the
console does (always). A copy uploaded ahead of the lists is made only from a
staging buffer the read filled: one not filled, or whose copy failed, is
given back and made at draw time, where before it showed what the buffer held
(grey or broken blocks). A partly mapped texture read as all zeros is read
again rather than kept (`HLE_ZERO_READ_AGAIN=0`: kept). A sampler's record met
in a heap of views gets a null view instead of a call D3D12 does not allow
there (AMD's driver was seen to fault in the copy after it). Off:
`HLE_PARTLY_CLAMP=1` (a partly mapped texture shown from its first whole
level, not black) and `HLE_TEXTURE_MIP_DROP=1..3` (fewer levels, for cards
with 8-12 GB).

Translated shaders, off: `HLE_F32_DENORM=ftz|preserve`, `HLE_HDR_CLAMP=1`
(colour outputs held in the 16-bit float range), `HLE_LDS_BOUNDS=1` (shared
memory read and written only within what the shader declares). Each changes
the translations' key: the first start with it translates them again.

The start window has a sixth page, Engine, with all of these and the caches
(their sizes, and emptying what is made again by itself, after asking). It
finds AMD's FidelityFX DLLs beside this folder, in Downloads or on the
Desktop, and where there are none it offers to get them from AMD's own SDK
(v2.4.0), keeping them only if their sizes, SHA-256 and AMD's signature are
right; `play.ps1` uses that folder when no other is named.

## Black bars, a Memory page, a clearer preload (2026-12-03)

The picture keeps its 16:9 shape on a monitor of another shape (21:9, 16:10):
black bars at its sides in borderless fullscreen (a black window of ours under
the game's, which follows it; the taskbar is told the window is fullscreen),
and in a window the window takes the picture's shape. Before, the picture was
stretched to the monitor (`HLE_FIT_BARS=0`: as before). The program is
DPI-aware per monitor before the title makes its window (`HLE_DPI_AWARE=0`:
off). Alt+Enter between the two was tried in game; the bars themselves only
in tests, as the reference PC's screen is 16:9.

`HLE_OUTPUT` stays one of the title's own sizes, all 16:9. Another shape was
tried (3440x1440, the title's settings written as for the 16:9 sizes): the
title still presents a 16:9 picture (2560x1440) while its scene is made at
the size asked, and the scene comes out broken, only the menus and the
interface right. A native 21:9 picture needs the title's mode itself changed.
Below 3840x2160 the title lays its interface out too large (menus overlap,
seen at 2560x1440): the start window says so when such a size is picked, and
its own 3840x2160, scaled to the screen, keeps the interface right. A new
Memory page
estimates the page file this PC needs from its card's memory (the title
commits about 41-44 GB at its peak with a 24 GB card, measured, about 31-34
GB with a 16 GB card, estimated), corrects it with what each start made from
the window measured
(its peak commit and what was left, and from its output whether the title held
memory back or ran out), and sets it with `scripts\pagefile.ps1 -Set
-InitialMB -MaximumMB` after asking. The preload presets are named for what
they make: Played (was Base), Likely (was Near 5), Most likely (was Near 20)
and All, in place of Off: every pipeline the title has made, about 84,000,
nearest first, with no time limit (`-WarmNear 100000 -WarmMinutes 1440`); a
start stopped in the middle goes on at the next. Old choices are read as the
new names, Off as Played. Update preload is Preload now, and the texts say
what each step makes.

The release meter's dropped draws now say how many were stages of the
ray-tracing structure builder, not run while ray tracing is off, and the
pipeline creation methods the title falls back from are logged as
information, not as a warning.

## The smaller console model, picked at the start (2026-12-03)

`scripts\play.ps1 -Console series-x|series-s` starts the title as the full-size
console model (`series-x`, the default, as `hle run` has it: without `-Console`
the start is as before) or as the smaller one (`series-s`), a 1080p picture
from a 720p scene with that model's memory budgets (`hle run --console`). The
start window has it as the first choice of its Graphics page. The smaller model
needs AMD's DLLs, signed by AMD and outside the repository, as the title
upscales with FidelityFX there: `play.ps1` does not start it without them, nor
with `-Fsr native` or `HLE_OUTPUT` above 1920x1080 (a scene above 720p is past
the title's memory budgets there), and the window's Start waits for the same,
saying why. There `HLE_RENDER_SCALE` is left out, `HLE_CARD_ROOM_FOR_TARGETS_MB`
is 1536 unless set, and `-FrameGen` brings `-Fsr quality`. Measured standing,
the same build for both: not faster (38 ms a frame against 40) and less memory
(24,153 MB of private memory at the peak against 30,229). README.md, "The
console model", has the rest.

## A window to choose how the title starts (2026-12-02)

`launcher.cmd` (`scripts\launcher.ps1`) opens a dark window of four pages.
Play shows what is ready and how much is made ahead of the start, a preset with
what it makes and how long it takes: Base (the pipelines earlier runs drew and
the heavy ones known, at most 5 minutes a start: a few seconds, or 8-10
minutes once after a new driver; 2,870 pipelines in 459-567 s, measured),
Near 5 (`-WarmNear 5`, about 8,700 more, some 9 minutes once, estimated) and
Near 20 (`-WarmNear 20`, 13,646 pipelines in 822 s and a driver cache 1.2 GB
larger, measured), both experimental while whether the near pipelines make
the title make others again is measured, or Off (`-Warm off`). Update preload
makes only what of the preset is missing and stops without starting the title
(`-Warm only`). Its bars are shown live there: `hle shaders --progress` and `hle warm --progress` now tell
what they did as soon as it changes (at most ten lines a second) and every
half second when nothing does, and `play.ps1 -AheadState <file>` writes the
bars' state, with the phase, to a file for a window of one's own (with
`-NoAheadWindow`, only there). Start is on that page too. Graphics holds the
output size and render scale, FSR, its version and frame generation, ray
tracing, light frames, the window mode and the numbers panel. Paths holds your
copy, `hle.toml`, AMD's DLLs, the build and the preset, each found by itself
unless one is picked, its box showing what was found: the executable from
`game_dir`, the DLLs from `fidelityfx_dir` or a folder of them next to the
repository's, the build that is there, the preset as `scripts\setup.ps1`
picks it. Each path is checked: the executable is a 64-bit program, not the
translator, and the one the title's manifest beside it names
(`MicrosoftGame.config`), or, without a manifest, one whose imports are a
console title's (DLLs this PC has not, which the translator serves);
`hle.toml` has a `[paths]` table, an existing `game_dir` and no path inside
the repository; every DLL in AMD's folder is signed by AMD. What a check finds
shows in green, yellow or red, and a red one keeps Start from being pressed.
Every choice has a tooltip of what it does and what it measured. The window
saves them at every change in `%LOCALAPPDATA%\hle\launcher.ini` and shows them
again at the next opening, a picked path included (one left to itself is
found again), and shows the `scripts\play.ps1` line they make. It starts that
line with no console window: the Output page shows what it prints as it prints it, with Stop,
and with Log file on it is kept in `%LOCALAPPDATA%\hle\logs` too. It refuses a
second start while one runs, and locks the choices, which take effect at a
start, until it ends; the window then stays open. Nothing changes in how a start works: every
choice is a `play.ps1` switch, at its default unless picked.
`start.cmd` (`scripts\setup.ps1 -Play`) and the desktop shortcut it makes now
open this window, with a `-Preset` or `-Build` given to them, and the window
makes that shortcut too; none of them opens a console window for it
(`setup.ps1` hands over with exit code 10 and `start.cmd` then closes;
`launcher.cmd` shows its own for an instant). `-NoLauncher` starts the title
at once, as before.

## AMD FidelityFX upscaling and frame generation, off by default (2026-12-02)

With a folder of AMD's own FidelityFX DLLs for PC (`-FidelityFX`,
`fidelityfx_dir`; the README says where AMD publishes them; they are not in
this repository), the title's FidelityFX calls run on them on the host GPU
instead of the title's console build. `-Fsr native|quality|balanced|performance`
(`HLE_FSR`) makes the title use FidelityFX at that quality mode instead of its
own upscaler; `-FsrVersion` picks the upscaler version among those offered;
`-FrameGen` adds AMD frame generation (3.x) through its proxy swap chain, fed
by the title's upscalings. A DLL loads only from that folder and only with a
valid signature from AMD. `-Fsr` and `-FrameGen` take effect only while AMD's
DLLs serve: with no folder, an unsigned DLL or nothing offered for the card,
the title keeps its own upscaler and the log says why, in place of a picture
that may stay black (a black screen was reported with an earlier community
build's frame generation); an upscaling that fails on the host is an error in
the log. On an RX 7000 card AMD's DLL offered FSR 4.1.2, 3.1.6 and 2.3.4 and
picked 4.1.2 by default (a community report's log, an RX 7600). Nothing
changes without the switches. Measured in the title (standing, diagnostics
build): `-Fsr quality` with FSR 4.1.2 at about 48 ms a frame, as with the
title's own upscaler (the frame is the CPU's); `-Fsr performance -FrameGen`
with frame generation 3.1.6 on and off in turns in one run: the title's frames
the same (47-48 ms), about 40 frames shown a second against 20. The window's
caption and the panel show the frames shown, real and generated, while frames
are generated.

## The pipelines known to take long, made first (2026-12-02)

- A pipeline the title asks for that is not made yet holds each frame for up to half a second
  (`HLE_PIPELINE_WAIT_MS`, shared by the threads), its draws dropped, until it is made: one that
  takes 5 s to compile is about ten frames of half a second in a row. `hle warm --used` now
  makes, after those earlier runs drew with, the ones an earlier run or warm took 1 s or more to
  make (`slow-pipelines.txt` in the user's cache), also when no run drew with them, heaviest
  first; the pipelines drawn with come heaviest first too. Read offline from the lists of 14 of
  our caches: 1,307 pipelines took 1 s or more (5,193 s in all, 30 of them over 10 s, the longest
  about 30 s), 21 % of those the drives drew with; of those that took 1 s or more under an
  earlier translator, 86-93 % did again under the next; of the 54 a drive made in game that took
  1 s or more, 52 had taken that long in an earlier cache.
- `--minutes` (`play.ps1 -WarmMinutes`, 5 by default) now bounds the heavy ones and the near ones
  together, and is kept: a process starts no pipeline after it (a group of 40 already started
  went on 27-31 s past it before), so a start waits at most the pipelines being made then.
  `-WarmMinutes 0` makes neither, only the pipelines earlier runs drew with. Made without the
  title with 1 minute: 1,774 near ones in 61 s; the 48 of them that took 1 s or more, made again
  by one process, took at most 12 ms each but the first, which opens the device (the driver had
  kept them, also those of the processes stopped at the limit).

## The caches made ahead: their bars in a window that opens by itself (2026-12-02)

- When there is something to wait for before the start (work to do, or a driver reading its cache
  for seconds), `play.ps1` opens a window of its own with the bars (`scripts\ahead-window.ps1`) and
  closes it when the caches are done: the bars over `play.ps1`'s own text were not seen when that
  window was hidden or its output went to a log. Nothing to do opens nothing; `-NoAheadWindow`
  opens none. Tried without the title: the window opened with the first pipeline to make and
  closed with the last.

## The pipelines near those drawn with, made ahead on request (2026-12-02)

- `hle warm --used --near <places> [--minutes <m>]` then also makes the pipelines within that
  many places of one earlier runs drew with, in the order the title created them (it creates a
  family of pipelines together), nearest first, into the driver's cache only (a run makes them
  when a draw first asks, then in milliseconds), and starts none after `<m>` minutes: the next
  warm goes on from there. `play.ps1 -WarmNear <places> -WarmMinutes <m>` (0 and 5 by default)
  shows it as a third step. Read offline from the lists of two of our caches: within 20 places
  lay 91-92 % of the pipelines a later drive met for the first time (13,463 pipelines more than
  the 2,857 drawn with), within 5 places 67-69 % (7,410 more). Those a drive meets for the first
  time cost 3-16 s of waiting for pipelines in drives with caches that had driven before, and
  131 s (377 made, frames of up to 1 s) in a drive with a cache that had only stood in one spot.
  Off by default. In one drive since (diagnostics build): 93.6 % of its 373 new pipelines lay
  within 20 places, 8.8 s of waiting for pipelines; but the driver's cache had 295 of them from
  that earlier drive (same translator, same start), and of the other 78 the near ones had made
  65: the gain in game is not measured cleanly yet.
- What it costs, estimated: on a cold driver cache about 6 pipelines a second (4 processes), so
  20 places take about 40 minutes once per translator or driver, a warm one seconds; the driver's
  cache grows by about 0.2 MB a pipeline (about 3 GB for 20 places), and AMD's driver reads its
  whole cache from disk when a program first makes a device after the PC's file cache let it go
  (20.8 s with 2.8 GB in a run's log).
- A run's log tells pipelines the driver had from those it compiled: `made_ms=<under 20 ms>/
  <20-200 ms>/<longer>` in "host pipelines all made" and "host pipeline library saved" (from
  `hle warm`'s own times: a warm driver cache median 1.5 ms, p90 11.7 ms; a cold one median
  105 ms, p90 2.9 s).

## The caches made ahead: shown while they are made, and fewer files read (2026-12-02)

- `play.ps1` shows the caches it makes before the title starts as two bars over the window's
  text: the step (the shaders, then the pipelines earlier runs drew with), how many of how many,
  the time on it and about how long is left, and the graphics driver opening before them (AMD's
  reads its whole pipeline cache from disk first: 20.8 s in a run's log after the PC's file cache
  had let it go, 0.1-0.8 s otherwise). After a new translator or driver these steps took 209 s
  and 471 s in a run's log, and said nothing for a minute at a time. `hle shaders --progress` and
  `hle warm --progress` write the lines the bars are made from every half second; `play.ps1`
  keeps them out of what it prints, so a run's log has only a last line on how long the start
  waited for each step (`play.ps1: caches ahead in 84 s (shaders 72 s, pipelines 11 s)`).
- `play.ps1 -Warm only` makes them as `auto` does and stops there, without starting the title.
- `hle shaders` remembers, beside its stamp in the cache folder, which files of the title's
  folder held shader containers, and a pass after a new key reads only those while the folder is
  as it was (every file's path, length and time of writing); all of them otherwise. Here 4 of the
  folder's 94 readable files (0.5 of 41.3 GB) hold them: a pass with every translation in the
  cache took 72 s reading them all and 1 s reading the 4, with the same 25,782 shaders (and 203
  that do not translate). A pass that translates (a new key) keeps its translating time, about
  130 s here.

## The page file: said plainly, and set on request (2026-12-02)

- `scripts\pagefile.ps1` says what the page file of this PC is, what is asked
  (`docs/requirements.md`) and why, and changes nothing. A page file left to Windows reaches what
  is asked only by growing, from 90 % of the commit limit on and up to an eighth of its disk; the
  script tells that from one that cannot get there at all (a small disk, a fixed size too small,
  none).
- `scripts\pagefile.ps1 -Set` sets what is asked, on the disk with the page file and room, else the
  one with most room (a page file Windows was sizing on another drive stays sized by Windows):
  it asks first, then Windows asks for administrator rights (nothing can set a
  page file silently). The larger file is taken at once where Windows allows it, otherwise at the
  next restart, and the script compares the commit limit before and after to say which. Not tried
  on a PC yet: the judgement was checked on twelve made-up PCs and the question path on this one,
  where nothing was changed.
- `play.ps1` on a PC of 20 GB of RAM or less: yellow only when the page file cannot reach what is
  asked; one plain line when it can only by growing; nothing when it is as asked. Before, a page
  file left to Windows was always shown in yellow.

## PCs with 16 GB of RAM: windows on the card, out of memory said plainly (2026-12-01)

From a run on a PC with 16 GB of RAM and a 16 GB card, which ended in the world with
`0x8007000E` (and, in a second run, with the program's own watchdog while the PC paged).
None of this is measured: no PC here has so little RAM.

- On a PC whose memory shared with the card has a budget under 10 GiB (about 20 GB of RAM or
  less: Windows makes it half the RAM), the windows go to card memory the CPU maps by
  themselves, whatever the preset: `HLE_WINDOWS_BAR_MB` not set counts as `-Tuned`'s 6144 and
  `HLE_WINDOWS_BAR_PCT` as 28 there (`HLE_WINDOWS_BAR_MB=0` still keeps them in the PC's
  memory), and cards from a 12 GiB budget take them, not 17: a 16 GB card. There the layer
  holds 3.5-3.9 GB of that memory besides the windows kept in the PC's memory (measured on
  32 GB), so 4.4-4.9 GB of windows go past a budget of about 7.8 GB and memory for the card is
  refused. The texture copies the windows push out of the card are made again. A line at the
  start says so; a warning says why when they cannot go (no resizable BAR, a card under
  12 GiB, the setting at 0). On a card without resizable BAR the room rule no longer lets
  texture copies go for windows that cannot come (it did on any card under the old floor).
- A warning when the PC's memory shared with the card reaches 90 % of its budget, with what
  holds it; until it is under 85 % textures are taken at most 16 MiB a frame and no staging
  is added, as with little left to commit.
- A host list that does not close for want of memory says so, not "a command recorded into it
  was invalid"; every failure with `0x8007000E` adds both memories, the RAM free and what is
  left to commit.
- Two threads that fail at once no longer interleave their records in `crashes.log`.
- `play.ps1 -More` also takes a string, `-More "HLE_A=1;HLE_B=2"` (or the text of a hashtable),
  so it works from `powershell -File`.
- `play.ps1` on a PC of 20 GB of RAM or less says, before the start, that the windows go to the
  card by themselves (resizable BAR needed), and warns when the page file is not three times
  the RAM, with the size to set; it changes nothing. `setup.ps1` asks for that size there.
- `docs/requirements.md`: a 48 GB page file with 16 GB of RAM, and the shared-memory limit.

## Beaches drawn, textures kept while their slot changes, room below 4 GiB (2026-12-01)

- `HLE_MESH_ONE_DIM=1`, on in every preset (off in the layer itself): an indirect mesh
  record whose second or third count is zero runs as `(x, 1, 1)`, as a console mesh dispatch
  does. Those records ran no group at all, which left beaches and terrain shaded black in
  stripes. Measured on foot on a beach, one run each way: drawn right with it, 0 records
  refused a frame, no errors. Not tried driving.
- `HLE_KEEP_SHOWN=2` in `-Tuned` and `-RX7900XTX` (`-Safe` keeps `1`): a slot given another
  texture keeps showing its old one of the same dimension, of any kind, until the new one is
  uploaded. With `1`, grey or missing textures could show while driving. One blind pair of
  drives: with `2` none were seen; frame times not compared.
- `HLE_LOW_HOLD=1`, off by default: 192 MiB of address space below 4 GiB held from the start
  and given back just before the program's 185 MB 32-bit request, for PCs where that request
  is refused with os error 8 and the program stops before its first frame. With that space
  filled on purpose here it made the difference between stopping and playing; on this PC it
  is not needed.

## The project's own names (2026-12-01)

The binary is `hle.exe`, the settings begin with `HLE_`, the config file is
`hle.toml` and the default folder for caches and saves is `%LOCALAPPDATA%\hle`.
Setups of earlier releases keep working without a change: settings that begin
with `VICTORY_` are read as `HLE_` ones (when the new one is not set), the old
config file is read when `hle.toml` is missing (`scripts\setup.ps1` renames
it), and the old folder under `%LOCALAPPDATA%` is used while the new one does
not exist, so caches and saves stay where they are. A change of the shader
cache key comes with it: the first start translates the shaders again
(`play.ps1` does it before the start, a few minutes once). The window's caption
begins with `hle-d3d12`. Of what the title is given only two names change, both
made up by this layer: the graphics adapter's description and the file name of
its prepared image (made again once in the cache). The values it reads about
the console, its device id and the pad's id stay as they were.

## Windows in card memory only on cards of 20 GB and more (2026-11-30)

The windows in card memory (`HLE_WINDOWS_BAR_MB`, on in `-Tuned`) now need a
card budget of at least 17 GiB, not 10 GiB. With `HLE_WINDOWS_BAR_PCT=28` a
12-16 GB card would have put 3-4 GB of windows in its memory beside the ~11 GB
the title holds there, and the room rule would have let the texture copies the
title draws with go to make room, to be made again. A 20 GB card (a budget of
about 18,800 MiB, at the 92 % the 24 GB card here gets) and a 24 GB one keep
them on the card; a 16 GB card (about 15,000 MiB) or smaller keeps them in the
PC's memory, as before they came to the card. Nothing changes on the reference
PC. Not measured on a 20 GB card.

## The pass over the heap's buffer views shortened and begun ahead, in `-Tuned` (2026-11-30)

`play.ps1 -Tuned` and `-RX7900XTX` set `HLE_HEAP_PASS_WIDE=1` and
`HLE_HEAP_PASS_EARLY=1` (off by themselves, docs/tuning.md; off with `-Safe`). Once a
frame a pass brings every buffer view of the heap that shaders pick by a computed index
up to date. It took some 25 ms, mostly one thread's, and the list that first needed it
waited for it at its close: 14 of the 19 times the submitting thread stood for more than
4 ms in timelines of a standing scene it went on as the pass ended, while the card ran out
of work. Now the threads that look at the slots also note what they show and take the
copies' references (`WIDE`), and at the end of the title's present the next frame's pass
is begun ahead (`EARLY`): the list's own pass looks at the slots written since, and again at
those that showed a view but no copy yet. Measured in two in-run A/B runs on the reference
PC. Standing with eight list translators (9 pairs of 15 s phases): frames 44.65 -> 43.2 ms
(-1.3 ms median of the pairs, lower in 8 of 9), p90 -0.75 ms, frame to frame 5.6 ms less
uneven (9 of 9), the list's close 9.6 -> 1.0 ms waited for, no picture defect. Driving (9 pairs of
30 s phases): the pass a list waits for 33.4 -> 15.5 ms and its close's wait 8.9 -> 2.5 ms
(9 of 9), frames -0.6 ms: not resolved in the drive's noise, no picture defect. What it finds
is the same (tests: in pieces against in one go on 200 random cases, spans on several
threads against one). A/B-able while the title runs (`HLE_AB`); diagnostics:
`ab_trio.py`. A release build of this tree at the standing test spot: 37.2 ms (26.9 fps), p90
38.7 ms, over 184 s (run-logs/standing/2026-11-30T2037Z-bench-release.txt); with the pass off,
the same executable and evening, 39.0 ms (25.6 fps), p90 40.6
(run-logs/standing/2026-11-30T2055Z-bench-release-pass-off.txt). One run a side. Before them:
41.1 ms on 2026-11-28 and 43.1 ms on 2026-11-29.

## The sweep's look over the textures a chunk at a time, off by default (2026-11-30)

`HLE_SWEEP_CHUNKED=1` (off; `42a334be`) makes the once-a-second sweep read a
lock-free mirror of "this texture has a host copy", hold a reference of its own to the
candidates it finds, let the table's lock go before taking their locks, and, under the
room rule with the card not yet tight, walk 16,384 textures a look and let at most
128 MB go a look. Measured in two in-run A/B runs on the reference PC: the look itself
19.6-35.0 ms without it against 2.1-9.9 ms with it (4 looks against 18, no overlap),
the same bytes let go, the card no higher, no error. The frames do not move, and the
reason is in the numbers: the whole sweep is 0.07 ms a frame of a submitting thread
that works 40 ms, and where the room rule runs at all the scene itself makes 12-29
frames over the median +20 ms every 5 s. So it stays off, kept for the pathological
case (after a long stand still thousands of copies pass the 600 s mark at once: one
look of 46.5 ms without it against 3.6 ms with it). Diagnostics: `HLE_SIZING`
counts the looks and their time, `diagnostics/logs/ab_texsweep.py` reads an A/B run.

## Idle list scratch chunks freed, not all of them, in `-Tuned` (2026-11-29)

`play.ps1 -Tuned` and `-RX7900XTX` set `HLE_CHUNK_TRIM_IDLE=1` (off by itself,
docs/tuning.md). With the PC's memory pressured (on for most of a run on a 32 GB PC)
the once-a-second sweep let go of every spare list scratch chunk, 16-33 ms of the
submitting thread with nothing in the air, and the lists made the same chunks again
within the second; now it lets go only of those no list took since the sweep before.
In-run A/B on the reference PC (standing, 10 pairs of 20 s phases): the sweep
0.43 -> 0.10 ms a frame and its longest call 19-28 -> 5-12 ms, chunks made 2.26 ->
0.05 a frame, the submitting thread -0.26 ms, the recording threads -2.9 ms, frames
-0.35 ms on average (lower in 8 of 10 pairs), p90 -0.73 ms, free RAM the same.

New diagnostics (counting only, off): `HLE_SIZING=1` (diagnostics builds) counts,
beside what the host does, the bytes the front refreshes and the submission's
write-watch asking would cover with sparse ranges instead of one span per copy (95-100 %
of the span at the standing spot and driving: no room there), the sweep's time by part, the
spare send memory, `GlobalMemoryStatusEx` calls and the physical page numbers given out;
`=light` leaves out the costly range counts. Readers: `diagnostics/logs/sizing.py` and,
for a one-switch A/B, `ab_sizing.py`.

## Less of the PC's RAM held in `-Tuned` (2026-11-28)

`play.ps1 -Tuned` and `-RX7900XTX` set `HLE_WINDOWS_BAR_PCT=28`,
`HLE_LIST_LAZY=1`, `HLE_POOL_DISCARD_FRESH=1`, `HLE_SHRINK_KEPT=1` and
`HLE_POOL_DISCARD_BELOW_MB=0` (each off by itself, docs/tuning.md). Release
drives on the reference PC from the same start: nothing keeps growing (the
process's private bytes rise only while the card fills, as the driver mirrors the
card in commit, and stop at the room rule's line); in the first minutes driving
free RAM 1.1-2.7 -> 2.6-3.9 GB and the process's working set 15.2-16.2 -> 13.3-15.5
GB. Frames were not compared: the second drive went through far heavier streets.
`HLE_VRAM_LINE_PCT` (the room rule's line, 88 as before) is new and off.

## Windows in card memory in `-Tuned`; placed views' shapes no longer grow (2026-11-28)

`play.ps1 -Tuned` and `-RX7900XTX` set `HLE_WINDOWS_BAR_MB=6144`: the
windows (1 MiB copies of title memory the card reads, 4-6 GB of the PC's
memory pinned while driving) go to card memory the CPU maps (resizable
BAR), up to 20 % of the card's budget and none under a budget of 10 GiB;
the room rule lets the longest idle texture copies go to make room for
them (1.4-2 % of those are made again). Drives on the reference PC: the
PC's memory pinned for the card 7.7-10.2 -> 4.0-5.3 GB; at the world's load
free RAM 0.9-2.0 -> 5.2 GB and the process in memory 16.7 -> 13.6 GB; frames
within the drives' noise; no picture defect. Memory, not speed.

The shapes of placed views, which grew for the run (1.9 million after eight
minutes of driving, 550 MB of our heap, never let go), grow far less: the
words the title leaves from its stack (the holes of a resource's description
and of a view's) are left out of them, and views of whole placed buffers
are named whole in their records by a model and their length. A drive made
about 8,000 shapes by the end of the load where it had made 113,000.
`HLE_PLACED_FILLER=1` keeps the words as before.

## Soft-view textures hashed on a longer turn in `-Tuned` (2026-11-28)

`play.ps1 -Tuned` and `-RX7900XTX` set `HLE_TEXTURE_TURN=32`: a guarded
texture all of whose memory lies in the views kept in our books
(`HLE_SOFT_VIEWS`), which the guard saw unwritten and whose hash never
found a change behind the guard, is hashed every 32nd frame instead of every
8th; hot textures and videos written through another view keep the short
turn. In-run A/B on the reference PC with port 7 (standing, 11 pairs of
20 s phases, a counter of changed bytes on both sides): textures hashed 17.3
-> 5.5 MB a frame, the submitting thread's texture time -0.9 ms and its work
-1.4 ms a frame, frames -1.1 % median of the pairs (8 of 11 lower), -1.5 % at
equal draws, p90 61.0 -> 58.3 ms; no change the guard did not see and no
picture defect, a loading screen included. Driving not measured.

## Renderer port 7 on in `-Tuned` (2026-11-27)

`play.ps1 -Tuned` and `-RX7900XTX` turn on renderer port 7
(`HLE_PORT_JOURNAL=1`): a round of the heaps' records is asked for when
the title submits, so it runs while the submission waits in the line, and the
journal's notes are kept in parts with locks of their own. Standing in the
cell the submitting thread sets the frame: it works about 50 ms of a 53 ms
frame and waits for memory values the card writes the rest, so what is taken
off its work comes off the frame. In-run A/B on the reference PC with eight
list translators (standing, 10 pairs of 20 s phases): its wait for the
heaps' records 6.6 -> 2.4 ms a frame, its work 41.4 -> 38.4 ms, frames 49.1 ->
46.1 ms median (-6.2 %; ON below its OFF neighbours in 8 of 9 pairs, one
even), p90 55.3 -> 53.5 ms; the long frames of the 35/65 ms turns 64.5 ->
59.9 ms; no picture defect. The same A/B with four translators was neutral:
the submitting thread then stood at lists still being translated. One drive
with the same in-run A/B (standing, then on foot and in the car): no error and
no new picture defect; over the run the wait for the heaps' records 5.9 -> 3.0
ms a frame and the submitting thread's work 65.9 -> 62.3 ms; the driving
phases' frames within the drive's noise (ON against its OFF neighbours: median
+1.2 %, mean -0.8 % over 7 phases of 4,000 to 11,600 draws).

## Caches made ahead by `play.ps1 -Warm` (2026-11-27)

Before each start `play.ps1` runs `hle shaders --if-new <the title's
folder>` and `hle warm --used` with the run's own settings (`-Warm auto`,
the default; `always`, `off`). A translation is served only under the key it
was made with, and that key holds the translator's settings (port 5 among
them): `hle shaders` started by hand without `-Tuned`'s settings fills the
cache under another key, and the run then translates everything again. Both now
print the key ("shader cache key ...": the host's wave width, view-heap null
slot, raw view twins, RDNA bits and port 5), the run's log too, and `--if-new`
reads nothing when the last complete pass had the same key. `hle warm`
starts at most four processes unless asked (sixteen left 1,912 of 2,432
pipelines without a host pipeline on a cold driver cache, four made all), no
longer writes down as made a pipeline left without one, and makes those once
more with one process alone at the end.

## Eight list translators on 24 threads (2026-11-27)

`play.ps1 -RX7900XTX`, and `-Tuned` on 24 logical processors and more, start
eight threads that translate list calls (`HLE_THIN_THREADS=8`) in place of
four. In-run A/B on the reference PC (Ryzen 9 5900X, `HLE_CCD=near`, so the
translators sit on the core complex without the title's threads), standing,
standing, two runs of 20 s phases: frames -0.8% and -3.4% (median against the
neighbours), p90 -7% and -9%. With four, the submitting thread stood 24-26 ms a
frame at lists not translated yet, and a list waited 26 ms on average after
the title closed it; with eight, 11 ms and 7 ms. The translators' work grows by
a third (more threads share the same structures). One list is still translated
by one thread at a time: the longest (some 1,900 calls) takes about 30 ms.

## `play.ps1 -Tuned` (2026-11-27)

The measured settings are started with `-Tuned`, in place of `-RX7900XT`: most
of them are about the 16-thread CPU and 32 GB of RAM, not the card. The old
name still works (an alias of the same switch). Each start now prints one line
with the preset and every setting it sets, so a log shows what a run had;
`-List` prints that line and stops. `-Safe -Tuned` keeps one part per joined
submission (`HLE_JOIN_PARTS`), as `-Safe` alone does. `-Tuned` without
`-Safe` sets the same 41 settings as before.

