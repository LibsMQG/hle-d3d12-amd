# Changelog

What is new, in broad lines, newest first. The launcher's Updates shows the versions here that the copy it
updates has not got yet. Each version is a `## ` line (date and name) with `- ` lines under it.

## 2026-12-21 The graphics card's loss at the first world load: the reads that caused it

- Engine, every card: thirteen of the ray-traced lighting's programs asked for the object a ray hit before testing that it had hit one. D3D12 leaves the answer open then; AMD's driver reads it from the card's memory, and over a set of objects that is still empty, as at the first world load, that is a read at an address with nothing behind it, and the card is lost ("device removed"). It could happen at any first load and far more often with AMD's newest driver. The test now comes first. The picture is the same: what a miss gave was thrown away before too. Community work; the reads were counted in the programs AMD's driver makes, before and after (26 and none).
- Engine, every card: no set of ray tracing objects is ever empty: each one also holds an object of ours too small for any ray to hit, so a program that does not test is safe too. Lab, "Turn a fix off" (`HLE_RT_NEVER_EMPTY=0`).
- With `HLE_D3D12_DRED=1` the report of a lost card says what the card's state was, tells a fault in the first page from no fault, and names what the rays of the program it stopped in were traced over.
- The fix of 2026-12-20 for this (ray tracing buffers that start zeroed) stays, but was not the cause.
- The thirteen programs are compiled by the driver once more; no shader is translated again.

## 2026-12-21 The horizon no longer waves

- Engine, every card: the game's heat haze is left out. It bends the picture in the distance, as air over hot ground does, and far trees, houses and the whole horizon waved. It is the game's own effect, not a defect: the Lab has it back ("Turn a fix off", "Waving air in the distance", or `HLE_HEAT_HAZE=1`). Seen in play, drawn and left out in turns of five seconds; no measurable change in the frame rate.
- No shader is translated again.

## 2026-12-20 The graphics card's hang at the first world load, and two leftovers of the NVIDIA work out of AMD's way

- Engine, every card: the buffers the game's ray tracing makes without data now start zeroed. Before, after the shaders were made anew (emptied caches, or an update that translates them again), the card could hang at the first world load and Windows reset it ("device removed"). One full run with the caches emptied: no hang, on reload either. `HLE_RT_BUFFERS_ZERO=0` in More turns it off.
- Engine, AMD and Intel cards with the Lab's "City frame rate: large submissions sent in two groups" on: a large batch is now cut in two only while the card has nothing to do, or only the batch before it. Before, it was cut even with the card full, 3 to 4 times a frame, and each cut left the card idle for 0.1 to 0.2 ms. In one run: with the card at 95 % or more, 0.45 cuts a frame instead of 3 to 4.
- Engine, AMD and Intel cards: a check at every draw that only the NVIDIA shaders' constants need is no longer made.
- Launcher, Lab, "Try something new", all off: a faster hand-over between the game's worker threads (no defect in about 100 minutes of play, the gain not measured); the threads that prepare the card's commands at a level between, with a short boost when the frame waits for one; two measurement settings that change one of these in turns inside a run.
- For test runs only, off: `HLE_JOB_TIMES=1` times the game's job system into a file beside the logs (about one core while on).
- Code, nothing changes in play: the engine passes the strictest of its automatic checks again (131 old warnings, each fixed in a form that does the same or kept with its reason written beside it).
- No shader and no pipeline is made again.

## 2026-12-18 NVIDIA: shorter shaders (division, barriers, constants)

- Engine, NVIDIA cards only (no change at all on AMD and Intel cards: their shaders are the same, byte for byte, and are not translated again): three changes that make the game's shaders shorter on the graphics card, each with its switch in the launcher's Lab ("Turn a fix off").
- One division: the console's exact division, eight instructions, becomes the card's own division where the eight are proven to be just that (results can differ in the last digits, within what D3D allows).
- Group barriers flush the card's memory writes only where it can matter: not before the first write, nor after the last memory access.
- A shader's constants read at a computed place are read four at a time, as its other buffers already are.
- 1,209 of the game's 25,694 shaders change on NVIDIA; the validator passes the same ones as before. The first menu translates every shader again, once, on an NVIDIA card (about 10 minutes with 6 cores). Community work in part. Tried in the engine's tests, not played yet on an NVIDIA card.

## 2026-12-17 Frame generation on busy NVIDIA cards: the game's picture waits for the generated one

- Engine, NVIDIA cards only, with frame generation on: where the graphics card is busy all the time (an RTX 3060 at about 20 frames a second), the game's own picture was sent at half a step from the game's frame, before the generated picture was even made, and the card showed the two one right after the other: uneven steps, and the generated picture flashing in motion, with outlines around thin moving things such as hair. The frame pacer now waits for the generated picture up to its limit again and sends the game's own as late as it can go, as it did before the even steps. The even steps stay in the launcher's Lab ("Try something new").
- No shader and no pipeline is made again. Tried in the engine's tests, not played yet on an NVIDIA card.

## 2026-12-17 The loading bar: the world's materials counted too, the time left by kind

- Engine, the bar at the top: under the large programs a second slow group, in mint: the pipelines with a mesh stage, the world's materials (40,210 of the game's 99,222). With a new graphics driver they take as long as the large programs and come after them: 12.6 of a first start's 24 minutes, which the bar did not count as slow. Made of all, being made now, and a bar of their own.
- The time left is told from the work left in each kind of pipeline (large compute, other compute, mesh, vertex and pixel), at what each has cost in this start; for a kind none of which is made yet, at what it cost in a cold start of ours, scaled as this start compares. A cold start says about 24 minutes from its first seconds (it took 24), not hours and then seconds; a start that loads what it kept, seconds.
- The log says when a batch's mesh pipelines are made and, at the end, the workers' time by kind: where a first start's time goes can be read from any run.
- Tried in the engine's tests, not played yet. No shader and no pipeline is made again.

## 2026-12-17 The loading bar: pipelines or shaders, and the large programs

- Engine, the bar at the top while the game's graphics are prepared: its title says what is being done now: Translating shaders (our translator), Compiling pipelines (the graphics driver), Loading pipelines (those kept by an earlier start) or Rebuilding pipelines (in play). Another title shows once it has held for a second.
- The count is in numbers, made of all ("1,769 / 99,222"), with the pace a second and the time left; no percentage.
- Under the bar, in a colour of its own, the large programs: the game's compute programs of 24 KiB or more, 783 of its 2,682, which take nearly all of a first start's time (99 % of the driver's in our cold runs; with a new driver up to three minutes each). Their count, made of all, how many are being made now, and a bar of their own. While some are left the time left is told from their pace, not from that of the whole batch, which said hours for minutes.
- The log says once when a batch's large programs are made, and how long it took.
- Tried in the engine's tests, not played yet. No shader and no pipeline is made again.

## 2026-12-17 Launcher: presets for this PC, a Settings tab, the game's save slots

- Launcher, Home: four presets (best for this PC, performance, balanced, quality) worked out from the PC's parts (the card's family and ray tracing, the processor and its caches, the RAM, the screen, the disks), each setting with a lock. After a game of two minutes or more the launcher proposes what to change; one click applies it, Undo puts it back. A preset picked can be undone too.
- Launcher, Graphics: Display, Frame rate, Picture, Quality and Upscaling; Show advanced hides the advanced rows left at their default; the game's own picture settings moved here from the Lab; a row for one card maker shows only with that maker's card.
- Launcher, Settings, a new tab at the foot of the list: language (Same as Windows follows Windows), text size, the window's size and place, the backup before each start, Windows notifications, updates (or only on Check), logs to keep (asks first, with how many files go), folders, desktop and Start menu shortcuts, and uninstall (moved from Update).
- Launcher, Saves: the game's slots as its Load menu has them. Move to... moves a save to another slot, or swaps two. A save from this folder's history (its saves and its backups', by day) or from another folder loads into a slot. Every change backs up the whole folder first; Undo the last change puts it back. Nothing changes while the game is open. The other saves can be folded away.
- Launcher, System, Memory: a page file size of your own on a disk you pick, with a coloured scale under the slider (too small, thin, fine, more than needed) and the room on that disk; the disks are small pills, however many there are.
- Launcher: the Version tab is now Update; Home says this PC in one line; a game left open by an earlier window shows on Home; the missing engine is asked about, never built by itself; reduced motion is respected. The Lab's paired shadow masks switch shows for NVIDIA cards only.
- Engine: no change.

## 2026-12-17 NVIDIA: shadow masks without group barriers

- Engine, NVIDIA cards only: the sun, ray-traced and hair shadow mask programs now run each console wave in one wave of the card, with no group barrier between two waves (194 in the hair program before). They cost most with hair close to the camera. Lab, "Turn a fix off": HLE_PAIRED_MASKS=0. The first menu translates the shaders again, once.
- AMD and other cards: the same shaders, byte for byte, and no new translation. Not tried on an NVIDIA card by us.

## 2026-12-17 NVIDIA: shorter shaders, DLSS only on RTX cards

- Engine, NVIDIA cards only: a console multiply by a fixed number no longer tests the other number for zero first, as on AMD cards already; about 2 % fewer instructions over the game's shaders. Lab, "Turn a fix off": HLE_LEGACY_FOLD=0. The first menu translates the shaders again, once. Community work in part.
- Launcher: NVIDIA's DLSS is offered and used on RTX cards only (GTX and older start with AMD FSR as before); DLSS turned off with no AMD FSR files starts with no upscaler instead of DLSS; HLE_DLSS_PATH and HLE_UPSCALER in More are looked at; a DLSS folder on a drive that is not there no longer stops the launcher; Get NVIDIA's DLSS no longer removes the old files before the new ones are in place; no "DLSS not installed" with frame generation on.
- AMD and other cards: the same shaders, byte for byte, and no new translation. Not tried on an NVIDIA card by us.

## 2026-12-17 NVIDIA DLSS in one click, model K on RTX 20/30, the game's own driver shader cache

- Launcher, NVIDIA cards only: when NVIDIA's DLSS is not installed, Status says so and Get NVIDIA's DLSS gets NVIDIA's own `nvngx_dlss.dll` (310.9.16, about 56 MB) from NVIDIA's DLSS repository, checks its size, its SHA-256 and NVIDIA's signature, and keeps it with NVIDIA's license in `%LOCALAPPDATA%\hle\dlss`, across updates. With it in place DLSS does the upscaling in place of AMD FSR at the same size; Upscaling, NVIDIA DLSS, Off (AMD FSR) goes back. Nothing changes on other cards.
- Engine, NVIDIA RTX 20 and 30 cards: DLSS asks model K by default (lighter there than M, which needs FP8 tensor math those cards lack); the log says which model and why. Lab: "NVIDIA RTX 20/30: DLSS model K" asks M again (HLE_DLSS_PRESET=M). Community work.
- Launcher, NVIDIA cards only: Set it of the NVIDIA shader memory also gives the game its own driver shader cache (`%LOCALAPPDATA%\hle\nv-dxcache`, at most 16 GB), so other programs' shaders do not push the game's out. Windows asks for an administrator, as before; the first start after it compiles the shaders once again. HLE_NV_DXCACHE=0 in More leaves the shared one. Community work.
- Engine, NVIDIA cards only, four shader changes: objects that turned black or gray or flashed (HLE_USER_ZERO), sunlit ground given shadow in squares (HLE_ROUNDED_POINTS), two rules for programs written for 64 lanes (HLE_LANE_FIXES), and a shorter conversion to 16-bit numbers with the same result (HLE_F16_RNE). Each can be turned off in the Lab, "Turn a fix off". The first start after this update makes every shader again on NVIDIA cards, about ten minutes; on other cards none is made again. Community work.
- Engine, NVIDIA cards only: two more fixed samplers are known from the start, so fewer pipelines are made again at each start. Community work.
- Lab, "Try something new", off by default, every card: sharper textures with the upscaler (HLE_MIP_BIAS). Community work.
- A settings profile for mid-range NVIDIA cards, docs/profiles/nvidia-mid-range.ini, to import from F10: light ray-traced shadows, grass 0.5, distance 0.75, crowd and traffic 75 %; textures, lighting and water as they are.
- Not tried on an NVIDIA card by us: the engine's and the launcher's own tests, every shader of the game translated and checked, and a real download of DLSS.

## 2026-12-15 Smoother straight card writes, and a fix

- Engine, AMD cards with resizable BAR: a long straight write into the card's memory now holds at most 64 KiB at a time, so another thread that needs the same place waits microseconds, not for the whole write. In the city the waits fell from about 3,700 a frame to about 200, some 0.1 ms a frame in all.
- Engine, fix: a write that arrived in the very moment the card's memory became directly writable could go into the queue of copies and later put older bytes back over a newer write. It is now written straight in. This also concerns 2026.12.14.1551, where straight writes are on by default on AMD.
- Played on an RX 7900 XTX with no errors. Also in this version: the render phase order of 2026-12-15 (Lab, off by default).
- Community work in part. No shader and no pipeline is made again.

## 2026-12-15 Render phases in a better order (Lab)

- Launcher, Lab, "Try something new", off by default: the threads that record the frame take the longest ready render phases first; the lighting phase can run as up to four parts and phase 11 as two, on different threads (HLE_SUBRENDER_LPT, HLE_LIGHTING_SPLIT, HLE_P11_SPLIT, HLE_SUBRENDER_BOOST).
- Played on an RX 7900 XTX with nothing out of place; in the city the frame was 0 to 1.4 ms shorter at the same number of draws, within the usual difference between runs.
- Game build 1.0.2.1 only: every address is checked byte for byte first, and with another build nothing turns on. No shader and no pipeline is made again.
- Community work in part.

## 2026-12-14 Less work for the processor: the card's memory, echoes

- Engine, AMD cards with resizable BAR: what the processor prepares for the card at each frame is written straight into the card's memory, with no queue of copies. On an RX 7900 XTX preparing those copies took about 5 ms of the threads' time a frame, now under 1; how much of it reaches the frame rate is not proven. Other cards keep the copies.
- Engine: the long end of the echo of rooms, tunnels and streets is computed in larger pieces, less often, with the same sound: up to five times less work in our benchmark.
- Engine: who prepares the graphics card's commands, the engine's threads or the game's, is tried again less and less often once the same one keeps winning. The trial ran every minute, and half of its twelve seconds went the slower way: on a Ryzen 9 5900X in the city frames of 34 ms in place of 28.
- The first two were played for several drives on an RX 7900 XTX with nothing out of place. The launcher's Lab turns each off ("Turn a fix off").
- Launcher, Lab, "Try something new", off by default: **The game's code on larger memory pages** (played, its gain is not proven) and **Keep sounds that are played again and again** (the same sound to the last bit in our tests; not tried in game yet).
- No shader and no pipeline is made again.

## 2026-12-14 Ray tracing and streaming: less work for the processor in the city

- Engine: the game updates the ray tracing of every character and moving object at each frame, on one thread the rest of the frame waits for. That work is now shorter: an object's triangles are decoded once and kept, the game's descriptions are read without a call into Windows for each number, and the table of all objects is made again only where one changed. The picture is the same.
- Engine: while you move, the shapes that arrive are copied without a call into Windows, the memory of what you leave behind goes back to Windows on a thread of its own, and the memory textures are read into is not cleaned first.
- Engine: the game's thread that puts in place what arrives as you move, which the frame waits for, no longer stands in line behind the game's other threads.
- Engine: the threads that prepare the graphics card's commands, which the frame waits for, run at the level of the game's own working threads.
- Lab: "The game goes ahead of other programs" gives the game the processors first while you play. Off by default.
- The launcher's Lab can turn each one off ("Turn a fix off").
- Community work in part; what it gains in game is not measured by us yet. No shader and no pipeline is made again.

## 2026-12-14 Crowd and traffic

- New in the F10 menu and in the launcher (Graphics, Quality): **Crowd** and **Traffic**, from 0% to 100% of the game's own number. Fewer people and vehicles are less work for the processor, which is the limit in the city. At 100%, the default, nothing changes.
- They count at once in game, without a pause, for the people and vehicles that appear from then on. Game build 1.0.2.1 only.
- Community work in part; what they gain is not measured by us yet.

## 2026-12-13 Anti-Lag 2 that works, and a switch for the city frame rate

- Engine, AMD cards: Anti-Lag 2 now does its work. It was turned on in the driver, but the call that shortens the delay of the controls was never made. The launcher's Anti-Lag choice and the F10 menu turn it on and off as before.
- Launcher, Lab, "Try something new": the game's drawing threads go first, for the frame rate in the city. Off by default.
- Engine: the long hitches (about a second) when many textures arrive at once while you move through the city. Up to a dozen threads made the same memory in the same moment and threw most of it away; now one makes it, in smaller pieces and of a kind Windows hands out without a wait, and the next piece is made ahead. The launcher's Lab can turn it off.
- Engine: less repeated work for the processor and the card: copies planned in one pass, short memory reads copied quicker, buffers compared once per submission, shared ray-tracing memory listed once.
- Engine: when the graphics driver resets the card during a wait, the run ends with a message that says so, instead of a frozen picture and the game's own crash.
- Launcher, Lab, "Try something new": less work queued ahead of the graphics card, for games that freeze after a while because the card stops answering. Off by default; it can lower the frame rate.
- Launcher, Lab, "Try something new": large submissions sent to AMD and Intel cards in two groups, so the card starts sooner. Off by default, not measured on AMD yet.
- Community work in part. No shader and no pipeline is made again.

## 2026-12-13 Shaders that wait less on the memory, on NVIDIA cards

- Engine, NVIDIA cards only: most of a shader's numbers are read in one step instead of three (list, place, number). On other players' RTX 40 and 50 cards this took 0.7 to 1.7 ms off a frame.
- Engine, NVIDIA cards only: 16-bit numbers are read once instead of twice where once is enough, and some tests of a number take a few steps instead of twenty.
- NVIDIA cards only: the first menu after this update translates the shaders again, once.
- Nothing changes on AMD and Intel cards: their shaders are the same to the last byte, and the ones already made are kept.
- Community work in part; we have no NVIDIA card, so the gain is not measured by us yet. The launcher's Lab turns each off ("Turn a fix off").

## 2026-12-13 Updates with another copy's engine running

- Launcher: an update is no longer refused because an hle.exe of another folder runs. Only this copy's own one, which holds the files an update replaces, has to be closed first. Start still allows one game at a time.

## 2026-12-13 Lighter shaders on NVIDIA cards

- Engine, NVIDIA cards only: the game's geometry programs run in groups of 32 threads instead of 128, the size these cards are quickest at. The picture is the same.
- Engine, NVIDIA cards only: the translated shaders are shorter. 16-bit number conversions take half the steps, and packed numbers, minimum, maximum and clamp use the card's own operations.
- Engine, NVIDIA cards only: the ray-traced shadow and light passes tell the card that there are only triangles to test, and the shadow rays read the memory less often.
- NVIDIA cards only: the first menu after this update translates the shaders again, once.
- Nothing changes on AMD and Intel cards: their shaders are the same to the last byte, checked on all 25,694 of the game's, and the ones already made are kept. From now on a change for NVIDIA cards alone does not make the other cards translate again.
- Community work in part; we have no NVIDIA card, so the gain is not measured by us yet. The launcher's Lab turns each off ("Turn a fix off").

## 2026-12-13 The log pack and the switches in the report

- Launcher: the zip made by "Make the log pack" no longer looks empty in Windows Explorer. The files were in it, but their names began with `./`, which Explorer does not show.
- Launcher, "How the last game went" and the report beside the log: the switches a game ran with are listed again. "Switches on" said none at every start, and the Lab's engine tests were missing from "Lab settings changed". The page's own choices (frame rate, upscaler and so on) are not listed as switches.

## 2026-12-13 Frame generation on NVIDIA cards

- Engine, NVIDIA cards only: with frame generation on, the game's thread and frame generation's no longer call the graphics queue at the same time. On NVIDIA driver 621.47 other players had the game close there after 10 to 35 minutes. The present is asked not to wait meanwhile, so the game is not held up.
- Engine, NVIDIA cards only: with frame generation on and the graphics card a frame or more behind, the pictures keep even steps, so the game's own picture no longer lands in the same screen refresh as the next one.
- Engine, NVIDIA cards only: a large batch of the game's work goes to the card in two groups, so the card starts sooner where the processor is the slower part.
- To try, off by default: frame generation shows the game's picture from its own thread, and the game goes on to its next frame at once. A little more delay on the controls.
- Nothing changes on AMD and Intel cards. Community work; we have no NVIDIA card, so none of this is measured by us yet. The launcher's Lab turns each off ("Turn a fix off") or on ("Try something new": **NVIDIA: frame generation presents on its own thread**).

## 2026-12-13 Less in the game's way on NVIDIA cards

- Engine, NVIDIA cards only: after a start the graphics driver compiles the shaders again in the background for many minutes, and on a tester's PC with an RTX 3060 and 6 cores that took 4 of the 12 processor threads while the game ran. In play those compiles now keep to a few threads (2 of 12) and leave the others, and most of the processor's cache, to the game. While shaders are prepared at the menu they have every thread, as before.
- Engine, NVIDIA cards only: the counters of the ray-traced passes now lie in the graphics card's own memory, not in the PC's, where every count went over the bus and held the pass up. Community measurements give 1 to 4 ms less a frame on RTX cards, more at higher render resolutions. The picture stays the same and no shader or pipeline is rebuilt. Community work.
- Nothing changes on AMD and Intel cards: the engine looks at the card's maker and leaves them as they were. We have no NVIDIA card: neither change has been measured on one by us yet, testers' numbers are welcome.
- The launcher's Lab turns each off ("Turn a fix off": **NVIDIA: the driver's shader compiles kept aside** and **NVIDIA: ray-tracing counters in the card's memory**).

## 2026-12-12 The frame rate of the game itself

- Launcher, Home, "How the last game went": the average, the lowest 5 s, the line and the longest frame are now of the game itself. The loads, the title's menu, the pause menu, the world map and the moments a setting is changed in the F10 menu are left out, and so are the 5 s on each side of them, which hold part of them (the fade in, the load's last hitch). The line is one continuous line of the time in play. A note under it says how long was in play and how long was left out. The log still has everything.
- Before, those menus at 60 to 120 fps lifted the average: in one of our runs it said 70 fps for a game that ran at 33, and its longest frame (2.3 s) was a load's.
- Launcher: the error count of the report now finds every error line in the log (before, none with the engine's full-precision times), and logs written with console colours are read too.

## 2026-12-12 Fewer first-time stutters, better shadows, shader fixes

- Engine: the sun's cascaded shadow pass is rebuilt in a structured form (the old form is kept and the Lab can bring it back); shadows look better and it no longer runs out of compiler memory on some NVIDIA drivers.
- Engine, AMD: ray-traced skinning of people fixed (a test made again behind a join); root signatures put constants first, deny unused stages and mark read-only views as static, so the driver prepares less; pixel-shader loops kept as the console has them on RDNA 1 cards.
- Shader translator: about ten correctness fixes (wave-wide decisions, overflow flags, comparisons, 16-bit operands, ray extents, idle shared-memory reads and more).
- Mostly community work. Every new behaviour is on by default; the launcher's Lab turns each off ("Turn a fix off").
- **The first start after this update rebuilds the whole shader and pipeline cache once** (the root signatures and the translator changed): on our test PC the first menu took about 10 minutes. Later starts are as fast as before.

## 2026-12-12 Less contention between the game's threads

- Engine: seven processor fixes, on by default, that make the game's threads wait less for each other: a cache per thread for the sub-render lookups, the table fills of a list checked once at its close, the mip lock let go before reading upload memory, pending table work kept while entries are rebuilt, the change logs indexed instead of walked, the frame line's copy time counted in nanoseconds, and free card-memory pieces found by length. Mostly community work. No frame rate gain is claimed: in our test the frame rate was about the same, the threads' waits shorter.
- The launcher's Lab turns the switchable ones off ("Turn a fix off").

## 2026-12-11 Night balance (Lab test)

- Lab, "Try something new": **Night balance**, off by default. It lightens the darkest parts of the picture a little and softens very bright lights before the game's own tone curve, for nights that look too dark and lights that burn out signs. Off, the picture is exactly as before.

## 2026-12-11 Status on Home, every version, advice in the Lab

- Launcher, Home: a Status list with one row for each thing that can need you (the game, AMD's FSR files, the Agility SDK, the Visual C++ runtime, the page file, the shaders, updates, saves backup; NVIDIA's shader memory only on an NVIDIA card). Each row says its state in a word and has its action right there; the rows that are fine fold into one line, opened with Show.
- Launcher: the big Start button is now Play.
- Launcher: new colours, deep violet to warm yellow: a dark ground with a touch of violet, the warm light tones (coral, orange, yellow) for what is picked, the buttons that do something and Play, the hero from violet into coral and orange, soft gradients; headings a light peach; icons a little bolder.
- Launcher, Version: every version in a list, newest first: the ones an update brings, then the installed ones, yours marked. One opens at a time; the ten newest show, the others on a click.
- Launcher, Home: after an update, what is new in this version shows once, until the next game ends or Hide.
- Launcher, Lab: "What to set": what our tests say is worth setting on a high-end and on a low-end PC, with what each did and where it was tried. The launcher says which kind this PC is and marks the advised rows. Nothing changes by itself.

## 2026-12-11 Button icons on screen follow the device

- Game: with button icons on Automatic, the icons already on screen (hints, HUD, a menu left open) now change at once to those of the device used last: keyboard and mouse, a PlayStation pad or another pad. Before, an icon kept its look until its screen loaded again, so a pad turned on after the start left pad and keyboard icons mixed. Community work, with our device tracking.
- The launcher's Lab turns it off ("Turn a fix off").

## 2026-12-11 Less processor work while driving

- Engine: a buffer's copy on the graphics card is now cut from the big blocks of card memory the engine already holds, instead of a separate request to Windows each time: about 0.03 ms instead of about 1.4 ms, one to three times a frame while driving through the city. Community work. Turn it off in the launcher's Lab ("Turn a fix off").
- Engine, with the heap pass split among threads (Lab, "Try something new", still off by default): the threads now share the work in small lots and are kept ready between frames. In the dense city the heap pass went from about 10 ms to 7.5-8.5 ms (median). Both can be turned off in the Lab.
- Lab: a new test, the view cache for the heap pass (off by default).
- The median frame time is unchanged: the heap pass is no longer what holds the frame back.

## 2026-12-11 Streaming memory floor for small cards

- Engine: on graphics cards under 10 GB the automatic streaming budget (a third of the card's memory) is never under 2048 MB now, or three quarters of the card where that is less. On a 4 GB card the third was 1114 MB and the game stayed at its loading screen for good; the same PC loaded at 2048 MB. 6 GB cards get slightly more than before (2048 MB instead of about 1800); 8 GB cards and up are unchanged.
- Launcher: Advanced > System > Performance > **Streaming memory** picks the budget (Automatic, 2048, 2500, 3072 MB or the game's own, about 4000 MB). It wins over the F10 menu's value.
- A 4 GB card without ray tracing now loads, but it is not playable (2-3 fps): the card's memory overflows into the PC's RAM.

## 2026-12-10 Night, NVIDIA shader memory from the launcher
- Launcher, NVIDIA cards: Home shows the driver's shader memory for the game while it is the driver's own 512 MB,
  with one button that sets it (1024 MB up to 8 GB cards, 2048 MB above) after Windows' administrator question;
  System > This PC has the same row and can take it away. A start the driver stopped with the memory still small
  says so. Nothing changes on AMD and Intel cards. Not tested on an NVIDIA card yet.

## 2026-12-10 Night, less waiting on the processor
- Engine: less processor time per frame in busy places: the descriptor heap pass finds watched ranges through an
  index, skips the slots it makes itself, and its locks are spread over up
  to 16384 stripes; long change logs, small heap writes coalesced, thread-affine allocators, small lists released off
  the submit thread, mirrored copies in shared heaps, list translation that learns this PC's way. Community work.
- Engine: the title's fence wait is 25 ms (1 ms as before with HLE_FENCE_WAIT_MS=1); card copies are swept without
  locks when nothing changed; the heap pass claims its frame early.
- Lab, Try something new: the heap pass on 4 threads (off by default after one graphics card hang at a world load,
  cause not known).
- Each one can be turned off in the launcher's Lab. A CPU detail line in the log only with HLE_CPU_REPORT=1.

## 2026-12-10 Night, cards without ray tracing
- Launcher: on a graphics card with no DirectX ray tracing the game now starts with ray tracing off instead of
  stopping (System > Card without ray tracing); not tested on such cards yet.

## 2026-12-10 Evening, a clearer launcher
- Launcher: clearer labels and descriptions; default entries say their value; regrouped tabs; a new Home, Saves
  and Diagnostics; the game's own values shown in the lists (filled in after the first start).
- Launcher: Open log goes to the output, with warnings explained under it; no Undo button.
- Launcher, Cores: one short note under Fastest cores, recommended for X3D and similar processors.
- The game writes title-values-<console>.ini next to settings.ini the first time settings are applied, for the
  launcher to show the game's values.

## 2026-12-10 Afternoon, sky squares gone, geometry kept whole, ray tracing checks on
- On by default now, after the tests on the last version: old 8x8 squares in the sky and fog while the camera
  turns are gone (HLE_VIEW_SLACK); streamed geometry is kept whole in card memory on 14 GB+ cards
  (HLE_GEOMETRY_WHOLE); ray tracing structure checks (HLE_RT_UPDATE_CHECK). Each can be turned off with =0, and
  they have left the Lab.
- Lab, Engine tests: in three groups, "Try something new", "Turn a fix off", "Logs and crash report".

## 2026-12-10 Afternoon, ray tracing, sky and geometry tests, stability fixes
- Lab, Engine tests, all off: "Ray tracing structure checks" (HLE_RT_UPDATE_CHECK=1, for the halo around moving
  bodies), "Buffer views reach past their end" (HLE_VIEW_SLACK=1, for old squares in the sky and fog when the
  camera turns), "Streamed geometry whole in card memory" (HLE_GEOMETRY_WHOLE=1, for hitches while driving).
- Stability fixes in audio, storage reads, async work, the store module, mouse input and GPU resource handling
  (community work).

## 2026-12-10 Afternoon, the Lab says what was tried
- Launcher, Lab: "Tried here" notes under the settings tried on this build, what they changed and what not.
- Lab, Engine tests: corrected cost and result for the legacy-multiply test, the result for the sun shadow test,
  and a new test that keeps the breakable-glass prepass on AMD (HLE_AMD_GLASS_PREPASS=1, off).
- Lab: the compact F10 menu's rows are named as they appear in the game; clearer TAA text.

## 2026-12-10 Afternoon, first start after a pause, quick start with Frame times
- The first start after a long pause no longer closes before the menu while the graphics driver reads its
  shader cache (HLE_DEVICE_WATCHDOG_FEED=0 turns it off).
- With Frame times on, the second start again reuses the quick-start list of ready pipelines
  (HLE_WARM_PLAYER_KEEP=0 turns it off). Both switches are in the Lab.

## 2026-12-10 Afternoon, live numbers while the launcher counts the shader cache
- Launcher: while it counts the pipeline cache it shows live numbers (counted, per second, time, MB read)
  and, from the second count on, a bar with the time left against the last count.
- Launcher: the "longer than last time" note is gone.

## 2026-12-10 Late morning, shadow warning, the Lab follows F10, sun shadow test

- F10 and the launcher: "Ray-traced local shadows" warns that medium, high and ultra can draw blocky,
  stair-stepped shadow edges indoors; low is clean.
- Launcher: the Lab and Graphics tabs follow the F10 menu while the game runs.
- Lab, Engine tests: "Sun shadow replacement shader" (off), for sun shadow edges that look dotted and move.

## 2026-12-10 Morning, GPU write retries, disk space for the DirectStorage cache, safer saves

- A GPU write to the game's memory that could not be done is tried again instead of being taken as done
  (HLE_RELAY_TAKE_STORED=0 goes back to before).
- The DirectStorage cache of decoded data stops growing when less than 10 GiB would stay free on the disk
  (HLE_DSTORAGE_KEEP_FREE_GB=0 turns the check off).
- A save left cut short by a crash or a power loss no longer hides the last good save.
- F10: "Ray-traced local shadows" says it takes effect at the next start.
- The pipeline cache is written safely before it is renamed, and an empty entry is made again.
- Smaller fixes: an overflowing file read, silence instead of a lingering hiss after a bad value in the audio
  reverb, checks of executables, the end of movies, blocked network lookups, and more. HLE_FRAME_RATE=unlimited
  is accepted. Community work.

## 2026-12-10 Morning, engine tests in the Lab, launcher choices start each game

- Launcher: the Lab tab has an "Engine tests" group, the engine's test switches (HLE_...) to turn on and off
  there instead of typing them in Extra settings (Extra settings still win for the same name).
- Launcher: Sharpening, frame rate, frame generation, Anti-Lag 2, brightness, texture detail and the radar are
  passed at their default too, so each start begins from the launcher's choice (before, the F10 menu's saved
  value stood in, and Sharpening chosen off did not reach the game). A change in F10 lasts until the game closes.

## 2026-12-10 Morning, Warm start

- Launcher: Warm start (Game tab) reads the graphics driver's shader cache ahead while you are on Home, so the
  first start after a long pause waits less (Part by default; Cold turns it off, or HLE_DRIVER_CACHE_WARM=0). It
  only reads the files. With HLE_LOG_REPORTS=1, a log line says how long the graphics device took to create.

## 2026-12-10 Morning, Applying settings panel, F10 shows only the upscalers this run has

- When a setting changed in F10 makes the game reset its frame, an "Applying settings" panel shows over the
  still picture until it is done (HLE_REBUILD_BAR=0 turns it off).
- F10: DittoSR and DLSS (upscaler and frame generator) are not listed when this start does not find them; a
  saved choice of one goes back to the default, with a warning in the log.
- The pause text at a frame reset reads right in the 11 languages.

## 2026-12-10 Morning, descriptor reuse fix, pad cursor, disk space

- Retired staging descriptors are made null before they are used again (HLE_RETIRED_NULL=0 goes back to before).
- With a pad, the mouse cursor no longer shows over the map when the game's window gets the focus back.
- An unknown free disk space counts as 0 for the saves.
- A sharper interface under 4K (HLE_UI_ROOT=1), off by default.
- Community work.

## 2026-12-10 Night, more shader workers at the menu on AMD

- On AMD cards the shaders are prepared at the menu by as many workers as this PC takes (by processors and
  memory, at most 24, the most tested at once), not 8: a first start after a shader change waits less. In play
  it stays 8 (HLE_AMD_HOLD_WIDE=0 keeps 8 at the menu too).
- Launcher: "Max" preparation threads says when it goes past the 24 tested, and the log warns about it.

## 2026-12-10 Night, FSR version as a choice

- FSR 4 or FSR 3.1 can be chosen: "FSR version" on the launcher's Graphics tab and a row of the F10 menu
  (HLE_FSR_VERSION). Automatic stays the newest the card has, as before. The F10 menu's choice takes effect at
  the next start. On cards before RDNA 4, FSR 3.1 may show less blocky ghosting in motion.
- With HLE_LOG_PARTS=1, one log line at the start says which FSR version runs and why (off by default).

## 2026-12-10 Night, AMD's DLLs kept across updates

- Launcher: Get AMD's DLLs no longer downloads them again (about 83 MB) after every update. The ones already
  on this PC are checked against the bytes AMD published and AMD's signature and kept; the card says "Already on
  this PC" with a "Check them" button. They are got again only if one is not right.

## 2026-12-09 Night, fix for a GPU hang, F10 and audio fixes, faster shader translator

- A GPU hang (the driver resets) could come at a world load with the 21:00 version. The streamed textures' work,
  the likely cause, is back on the thread that sends frames, as before (HLE_STREAM_ASIDE=1 moves it to worker
  threads again, for tests). Ray tracing kept whole and the clouds' fix stay on.
- Launcher: updates are checked again when the game closes, and a dot on the Version tab's icon says when one
  is there.
- The newest versions' notes show again in the launcher's Updates.
- F10 setting errors fixed (HLE_STALE_TAKEN_SKIP=0 turns the fix off); audio clicks in the game's compressed
  sound fixed; a crash at start in 4K fixed; smaller fixes from community work.
- Shader translator about 7 % faster with the same output, and multiplications translated as the game's data
  needs (HLE_LEGACY_MUL=exact goes back to the earlier translation). The shader cache is rebuilt once: the first
  menu takes about 3 minutes longer.
- No new log on by default.

## 2026-12-09 Night, streaming aside, ray tracing kept whole

- Streamed textures' work (mip copies, the texture events' drain) is done on worker threads instead of the thread
  that sends frames (HLE_STREAM_ASIDE=0 keeps it there). Community work.
- Ray tracing: structures that take updates are kept whole, so an object that loses its ray-traced reflections
  or shadows gets them back at the next frame (HLE_RT_KEEP_WHOLE=0 turns it off). Community work.
- No new log on by default.

## 2026-12-09 Night, F10 shadows, clouds without squares

- Clouds and sky no longer show in squares: thick 3D textures are laid out as AMD's address library does,
  each depth slab with its whole mip chain (HLE_THICK3D_ADDRLIB=0 packs them as before).
- The compact F10 menu has a Shadows section: shadow quality, soft shadows, ray-traced directional and local
  shadows, screen-space shadows, alpha shadows and grass shadows, changed live.
- The program's caption and log name the release it is ("AMD build") instead of "dev".

## 2026-12-09 Night, in game: a bar while shaders rebuild, faster rebuilds

- Whenever the game stands still for 200 ms or more while pipelines are made, a "Rebuilding shaders" bar shows
  over the last picture (HLE_REBUILD_BAR=0 turns it off). The F10 menu says which settings bring that pause.
- While the game stands still for pipelines every worker makes them, as at the menu, and goes back as soon as
  a picture shows (HLE_STILL_WORKERS=0). The AMD FSR context is kept and handed back when the game asks for one
  alike (HLE_FSR_KEEP=0).
- Launcher, Graphics tab: temporal anti-aliasing, motion blur, the game's render scale and the sync interval,
  written in the same game settings as the F10 menu, so the last change counts, made in game or here.

## 2026-12-09 Night, launcher: PlayStation pads

- The launcher also reads DualShock 4, DualSense and DualSense Edge pads, over USB and Bluetooth, while its
  window is in front: the same moves as with the other pads.

## 2026-12-09 Night, launcher: drive it with a pad

- The launcher can be driven with a controller: d-pad or left stick move between what can be pressed, A presses,
  B goes back, LB and RB change tab, Start presses Start on Home, the right stick scrolls. The buttons' names
  show at the bottom while a pad is in use; a mouse or a key takes the pad's look away.

## 2026-12-09 Night, engine: light release log, steadier on driver and memory trouble

- The release log keeps errors, warnings, the fps line and the frame times. Periodic and diagnostic lines are
  off by default, each with its HLE_LOG_* switch; HLE_LOG_REPORTS=1 turns them all on.
- A pipeline creation that finds the device lost stops at once instead of retrying in a burst
  (HLE_PSO_LOST_STOP=0). After a video memory peak, heap creation comes back after 1 s instead of staying on
  the slower path until exit (HLE_HEAP_RETRY=0).

## 2026-12-09 Evening, in game: clean foliage edges, audio, pad pointer

- Foliage against the sky no longer shows thin stepped outlines (HLE_KILLS_GO_ON=0 brings the old form back).
  The shaders are translated anew once after this update, so the first start takes longer.
- Shader translator: simpler control flow, ray-query fixes, folded medians, about 1 % smaller shaders
  (HLE_FLOAT_BITCASTS=0), f16 interpolation fixed.
- Audio correctness fixes. With a pad, Windows' pointer hides and comes back with F10, the map, F6 and on
  returning to the window.
- Guards against rare crashes: phone photos, a DirectStorage store that cannot open, the on-screen keyboard
  dialog. The pad's haptics start gain is held to -24..+24 dB like the F10 row.

## 2026-12-09 Evening, launcher: start progress, short wait card

- Start shows how far the start is, and the shader wait card is short: "Compiling shaders   1%   1,425 /
  89,529   52/s   ~199 min", with the pipelines made per second.
- Match this screen takes Windows' main screen, in its real pixels.
- The program carries the release number as its version, and starts PowerShell without an execution policy
  switch on its command line.

## 2026-12-09 Evening, engine: lighter waits and passes, long-session watch

- The title's fence wait sleeps instead of spinning (HLE_FENCE_WAIT=0); the heap pass keeps its spans' snapshot
  between passes (HLE_HEAP_SPANS_CACHE=0); DirectStorage keeps its real-time queue class
  (HLE_DSTORAGE_REALTIME=0).
- Reports time each submission stage on the CPU (HLE_SUBMIT_STAGES=0), and a log line a minute watches long
  sessions for the slow fps drop (HLE_SESSION_WATCH=0).
- The warm pipeline manifest keeps its identity across diagnostic runs and notices a Windows update of the D3D12
  files.

## 2026-12-09 In game: compact F10, live button icons, native ultrawide

- F10 menu: compact, and it lists only the options that work on this engine. A launcher choice for an option the
  game takes while it runs (upscaler, frame generation, frame rate, sharpening, latency) is now the starting
  value: F10 can change it during play. HLE_ENV_LOCKS=1 keeps the old fixed values.
- Button icons follow what you used last: key caps for keyboard and mouse, the pad's own symbols for each pad
  (HLE_PROMPTS_LIVE=0 keeps them fixed). The overlay is drawn off the render thread and the pipeline wait shows
  plain words; HLE_UI=classic brings back the old overlay and menu.
- Native ultrawide: 3440x1440 (21:9) and 5120x1440 (32:9) in Output, where the screen is that large: more of the
  picture to the sides instead of black bars.
- Pads: a PlayStation pad keeps its slot, rumble and triggers when another pad is unplugged. HDR reads the
  display it is shown on, also when a CPU's built-in graphics is listed first.

## 2026-12-09 Launcher: game report, log pack, Lab

- Home shows a report of the last game: how it went, with the settings it used.
- Game > Testing > Make the log pack: the last game's log, frame times and report in one zip on the Desktop,
  cleaned of user, PC and folder names, for you to send by hand (the launcher sends nothing).
- New Driving page, and a Lab page with the game's settings whose effect is not measured yet.
- Saves: Restore last backup. More choices, the saves folder, Continue on Home, a backup before each start, the
  launcher in Italian, and its own icon. Release exes no longer carry the builder's folders.

## 2026-12-09 Engine: newer AMD base, steadier and lighter

- A newer AMD base with a scoped shader cache and one compile per pipeline; AMD correctness fixes (memory
  budget, tile mappings, buffer views, released slots, card waits).
- Less CPU work on the submitting thread and for draws; compute pipelines made largest first; two compiler
  workers in play; the F10 frame-rate cap takes effect at once.
- Ray-traced lighting clamps its indirect dispatches, against GPU hangs; pipelines recheck the memory guard
  when a guarded build finishes. The preload can size its threads to this PC's free memory at the menu.

## 2026-12-08 Install folder of your choice, and uninstall

- The setup asks where to install: Change folder… picks any folder you can write in (the copy goes into
  hle-d3d12-amd inside it); Usual folder goes back to %LOCALAPPDATA%\Programs\hle-d3d12-amd. A folder that needs
  administrator rights (Program Files) is refused with a line that says so.
- Uninstall: a copy installed by the setup is in Windows' installed apps (Settings, Apps, Installed apps), and
  Updates has Uninstall… too. It removes the copy's folder, its desktop shortcut and that entry; your saves,
  settings, caches and save backups (%LOCALAPPDATA%\hle) and the game stay. A source folder is never removed.

## 2026-12-08 Agility SDK once for every copy, page file by measured starts

- The Agility SDK is got once per PC: every copy (a new install, an update, another folder) that lacks it takes it
  by itself from the one kept in %LOCALAPPDATA%\hle\agility, checked again before it is copied.
- Page file: once a start has been measured on this PC, the measured need decides, no longer an estimate built on
  what the PC had open at that moment (it could ask far more than any start needed); the warning before a start
  shows only when the page file cannot reach that need.

## 2026-12-08 Saves page and a lighter setup

- New Saves page: your saves as the game lists them, each with its name, date and time and slot; the latest
  autosave and the latest save made by hand are marked. The launcher finds them by itself on any PC (the
  starts' own logs and a search of AppData\Local); if they are in another folder, one click plays with them or
  copies them over (what was there is backed up first). Back up now keeps a dated copy. Nothing deletes a save.
- The setup no longer runs a PowerShell script: download, SHA-256 check and install are done by the program
  itself, with a progress bar.
- The program's Properties (Details) show its name, version and source commit, and it runs without
  administrator rights.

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
