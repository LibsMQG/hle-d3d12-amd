# hle-d3d12-amd launcher: presets, switches and settings by libs.
# Starts the title with the settings this project is run with (README.md, "How to run it").
#   scripts\play.ps1 -Exe <path of your own copy's executable>
# -Safe         without the newer, faster ways (the first thing to try when something is wrong)
# -RayTracing   the title's own ray-traced indirect light: lit interiors, about a third slower
# -Build        target\diag (the default, the build all measurements are of) or target\release
# -Tuned        also the settings measured best, sized to this PC: our helper threads by its
#               logical processors, memory kept in place by its RAM, the card buffers by its
#               VRAM (the build's own scaling). The one to start from on any PC.
# -RX7900XTX    -Tuned with the exact values measured on the reference PC (RX 7900 XTX 24 GB,
#               Ryzen 9 5900X, 32 GB of RAM; README.md), whatever this PC is; -RX7900XT is
#               the same switch under its old name
# -Threads      with -Tuned: size our threads as for this many logical processors (default: this PC's)
# -RamGB        with -Tuned: size memory kept in place as for this much RAM (default: this PC's)
# -SkipMovies   skips the opening movies (off by default): once (logos and intros), all (looping
#               menu backgrounds too, which then stay dark); HLE_SKIP_BINK
# -Windowed     starts in a window, not borderless fullscreen (the default; Alt+Enter or F11 switch it
#               at any time); HLE_FULLSCREEN=0. Setting HLE_FULLSCREEN=0 in the PC's own
#               environment before running this does the same.
# -Fps          frames a second for light frames, those of at most 500 draws (videos, loading
#               screens, the pause menu, the map), in place of the title's 30: 60 by default
#               (not with -Safe), 0 for no limit, off for the title's 30. The world stays at
#               the title's 30; HLE_FPS
# -Warm         the caches made ahead before the title starts, with this line's settings:
#               auto (the default) translates every shader of the title's folder only when
#               the shader cache key changed (a new translator, other settings, another
#               card; a few minutes), then makes the host pipelines earlier runs drew with
#               that the driver's cache does not have yet (`hle warm --used`), then those
#               an earlier run or warm took 1 s or more to make, heaviest first, also when
#               no run drew with them (in game each costs as many seconds of frames of
#               half a second; their weight comes back with a new translator); always
#               translates again whatever the key; off starts the title at once; only
#               makes them as auto does and stops there (to have them ready before a
#               start). Bars show each step: how many of how many, the time, and about
#               how long is left, over this window's text and, when there is something to
#               wait for, in a window that opens by itself and closes when they are done
#               (-NoAheadWindow: not that one)
# -WarmNear     with -Warm auto or only: then also the pipelines within this many places of
#               one earlier runs drew with, in the order the title created them (it creates
#               a family of pipelines together), nearest first, into the driver's cache
#               only (`hle warm --near`): those a first drive through a place meets. 0 (the
#               default) makes none; 20 held 91-92 % of a drive's new ones in two lists
#               read offline, for about 13,500 pipelines more: on a cold driver cache about
#               40 minutes (estimated), once per translator or driver. 100000 (more than the
#               title ever made) makes every pipeline in the book, the nearest first (the start
#               window's All, with -WarmMinutes 1440)
# -WarmMinutes  at most this many minutes at a start on the heavy ones and those of
#               -WarmNear (5 by default); the next start goes on from there. 0: none of
#               them, only the pipelines earlier runs drew with
# -AheadState   the bars' state also written to this file, as their window reads it, with the
#               programs' phase, for a window of one's own (scripts\launcher.ps1); left there
#               at the end, done. With -NoAheadWindow only there. Without it nothing changes
# -Fsr          the title upscales with AMD FidelityFX instead of its own upscaler: native
#               (renders at the output size), quality (2/3, as its own), balanced (1/1.7) or
#               performance (1/2); HLE_FSR. Off by default. Needs AMD's DLLs for PC
#               (README.md, "AMD FidelityFX": -FidelityFX or fidelityfx_dir in hle.toml);
#               without them serving, the title keeps its own upscaler (the log says why).
# -FsrVersion   with AMD's DLLs: the upscaler version to use among those they offer for the
#               card, say 3.1 or 4.1 (default: theirs); HLE_FIDELITYFX_UPSCALER
# -FrameGen     with -Fsr and AMD's DLLs: AMD frame generation (3.x) between the title's
#               frames; more frames shown, not more of the title's, and a frame more of
#               latency; HLE_FIDELITYFX_FRAMEGEN
# -FidelityFX   the folder with AMD's FidelityFX DLLs for PC (HLE_FIDELITYFX_DIR; or
#               fidelityfx_dir in hle.toml)
# -Console      the console model the title starts as: series-x, the full-size one (the default),
#               or series-s, the smaller one (a 1080p picture from a 720p scene and smaller memory
#               budgets; README.md, "The console model"). The smaller one needs AMD's DLLs
#               (-FidelityFX): the title upscales with FidelityFX there, and without them its own
#               console build of it runs, which drew a black world on other PCs. There -Fsr native
#               and HLE_OUTPUT above 1920x1080 are
#               refused (a scene above 720p is past the title's memory budgets: it stops),
#               HLE_RENDER_SCALE is left out (it scales the title's own upscaler, not used there),
#               -FrameGen brings -Fsr quality (the scale the title has there anyway), and the card
#               keeps 1536 MB for render targets in place of 3072 (HLE_CARD_ROOM_FOR_TARGETS_MB)
# -List         only print the settings this line would start with, and stop
# -More         other settings: -More @{HLE_PANEL='1'}; from `powershell -File`, where a hashtable
#               cannot be written, a string does the same: -More "HLE_PANEL=1;HLE_INPLACE_MB=768"
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
param(
    [Parameter(Mandatory)][string]$Exe,
    [switch]$Safe,
    [switch]$RayTracing,
    [switch]$Tuned,
    [Alias('RX7900XT')][switch]$RX7900XTX,
    [ValidateRange(1, 256)][int]$Threads = 0,
    [ValidateRange(1, 1024)][int]$RamGB = 0,
    [switch]$List,
    [switch]$Windowed,
    [ValidateSet('once', 'all')][string]$SkipMovies = '',
    [ValidateSet('diag', 'release')][string]$Build = 'diag',
    [ValidatePattern('^(\d{1,4}|off)$')][string]$Fps = '60',
    [ValidateSet('auto', 'always', 'off', 'only')][string]$Warm = 'auto',
    [ValidateRange(0, 1000000)][int]$WarmNear = 0,
    [ValidateRange(0, 1440)][int]$WarmMinutes = 5,
    [switch]$NoAheadWindow,
    [string]$AheadState = '',
    [ValidateSet('native', 'quality', 'balanced', 'performance')][string]$Fsr = '',
    [string]$FsrVersion = '',
    [switch]$FrameGen,
    [string]$FidelityFX = '',
    [object]$More = @{},
    [ValidateSet('series-x', 'series-s')][string]$Console = 'series-x'
)
# -More as a string ("K=V;K=V", or the text of a hashtable, @{K='V'; K='V'}): `powershell -File`
# hands every argument over as text.
if ($More -is [string]) {
    $text = $More.Trim(); $More = @{}
    if ($text.StartsWith('@{') -and $text.EndsWith('}')) { $text = $text.Substring(2, $text.Length - 3) }
    foreach ($pair in ($text -split ';' | Where-Object { $_.Trim() })) {
        $k, $v = $pair -split '=', 2
        if ($null -eq $v -or -not $k.Trim()) {
            Write-Host "play.ps1: -More takes settings as K=V;K=V, not '$pair'"; return
        }
        $More[$k.Trim()] = $v.Trim().Trim("'", '"')
    }
} elseif ($More -isnot [hashtable]) {
    Write-Host "play.ps1: -More takes @{K='V'} or ""K=V;K=V"", not a $($More.GetType().Name)"; return
}
# fidelityfx_dir in the config file the start reads (HLE_CONFIG, else hle.toml, or the old
# victory.toml), '' if none: AMD's DLLs for PC, as the start finds them after -FidelityFX and
# HLE_FIDELITYFX_DIR.
function Get-ConfigFidelityFX {
    $root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
    $config = $(if ($env:HLE_CONFIG) { $env:HLE_CONFIG } elseif (Test-Path (Join-Path $root 'hle.toml')) { 'hle.toml' } else { 'victory.toml' })
    if (-not [IO.Path]::IsPathRooted($config)) { $config = Join-Path $root $config }
    $entry = $(if (Test-Path -LiteralPath $config) { Select-String -LiteralPath $config -Pattern '^\s*fidelityfx_dir\s*=\s*(["''])(?<dir>.*?)\1' | Select-Object -First 1 })
    if (-not $entry) { return '' }
    $dir = $entry.Matches[0].Groups['dir'].Value
    if ($entry.Matches[0].Groups[1].Value -eq '"') { $dir = $dir -replace '\\\\', '\' }
    $dir
}
# Settings of earlier releases (VICTORY_<name>, before 2026-12-02) are carried over as
# HLE_<name> when that is not set, then dropped from this window.
Get-ChildItem Env:VICTORY_* | ForEach-Object {
    $new = 'HLE_' + $_.Name.Substring(8)
    if (-not (Test-Path "Env:$new")) { Set-Item "Env:$new" ($_.Value -replace 'VICTORY_', 'HLE_') }
    Remove-Item "Env:$($_.Name)"
}
# HLE_CARD_AWAKE (the card's clocks kept up between submissions, host/awake.rs) is
# left off: it keeps the card busy all the time (100 % in Task Manager, about 100 W
# more). -More @{HLE_CARD_AWAKE='1'} turns it on.
$settings = @{
    HLE_TEXTURE_NO_WAIT = '1'; HLE_RELAY = '2'; HLE_WIDE_BACK = '1'; HLE_CARD_REHASH_RUNS = '1'
    HLE_JOIN_COPIES = '1'; HLE_INDIRECT_WINDOW = '1'; HLE_RELAY_COPY = '1'; HLE_CARD_STEPS = '2'
    HLE_INDIRECT_BATCH = '2'; HLE_MAP_THREADS = '1'; HLE_TITLE_PRIORITIES = '0'
    HLE_MESH_ONE_DIM = '1'
    HLE_SHOW_AFTER = '1'; HLE_AMBIENT = '0.8'; HLE_D3D12_DRED = 'light'; HLE_SKIP_PIPELINES = 'none'
}
if ($Safe) {
    $settings.HLE_UNDER_WIDE = '0'; $settings.HLE_LAND_ECHO = '0'
} else {
    $settings.HLE_THIN = '1'; $settings.HLE_JOIN_PARTS = '8'; $settings.HLE_UPLOAD_AHEAD = '1'
    # A slot given another texture keeps showing its old one of the same dimension, any
    # kind, until the new one is uploaded (1, the build's default: the same kind only).
    $settings.HLE_KEEP_SHOWN = '2'
}
if ($RayTracing) { $settings.HLE_BVH_BUILDER = '1' }
$settings.HLE_FULLSCREEN = $(if ($Windowed -or $env:HLE_FULLSCREEN -eq '0') { '0' } else { '1' })
if ($SkipMovies) { $settings.HLE_SKIP_BINK = $(if ($SkipMovies -eq 'all') { 'all' } else { '1' }) }
# Light frames at up to 60 a second (the title's own limiter let through for them, its
# simulation's shortest step following): -Safe and -Fps off leave the title's 30.
if ($Fps -ne 'off' -and -not ($Safe -and -not $PSBoundParameters.ContainsKey('Fps'))) { $settings.HLE_FPS = $Fps }
# The console model (-Console).
$consoleModel = $Console
$smaller = $consoleModel -eq 'series-s'
# There the title upscales with FidelityFX anyway, at 2/3 (the quality mode), and frame generation
# goes with -Fsr only: -FrameGen brings -Fsr quality.
if ($smaller -and $FrameGen -and -not $Fsr) {
    $Fsr = 'quality'
    Write-Host 'play.ps1: -FrameGen on the smaller console model: with -Fsr quality, the scale the title has there anyway'
}
# AMD FidelityFX (off by default; README.md, "AMD FidelityFX").
if ($Fsr) { $settings.HLE_FSR = $Fsr }
if ($FsrVersion) { $settings.HLE_FIDELITYFX_UPSCALER = $FsrVersion }
if ($FrameGen -and -not $Fsr) { Write-Host 'play.ps1: -FrameGen needs -Fsr (the title''s upscalings feed it): left off' }
elseif ($FrameGen) { $settings.HLE_FIDELITYFX_FRAMEGEN = '1' }
if ($FidelityFX) { $settings.HLE_FIDELITYFX_DIR = (Resolve-Path $FidelityFX).Path }
# Upscaling with FidelityFX, or the smaller console model, with no folder named anywhere: the one the
# start window gets AMD's DLLs into (%LOCALAPPDATA%\hle\fidelityfx, scripts\launcher.ps1), when
# they are there (the start checks them as any other).
elseif (($Fsr -or $smaller) -and -not $env:HLE_FIDELITYFX_DIR -and -not (Get-ConfigFidelityFX)) {
    $got = Join-Path $env:LOCALAPPDATA 'hle\fidelityfx'
    if (Test-Path -LiteralPath (Join-Path $got 'amd_fidelityfx_upscaler_dx12.dll') -PathType Leaf) {
        $settings.HLE_FIDELITYFX_DIR = $got
        Write-Host "play.ps1: AMD's DLLs from $got (no other folder named)"
    }
}
if ($RX7900XTX) { $Tuned = $true }
$machine = ''
if ($Tuned) {
    # Less committed memory in windows of title memory (about 5 GB less); smaller texture
    # steps at scene cuts; windows in private memory used in place; pipelines written down
    # for "hle warm".
    $settings.HLE_ROOT_WINDOW_MB = '12'; $settings.HLE_WINDOW_KB = '1024'
    $settings.HLE_TEXTURE_STAGE_MS = '80'
    $settings.HLE_INPLACE = '1'
    $settings.HLE_PIPELINE_BOOK = '1'
    # Measured for 20 fps on the 7800X3D (CHANGELOG.md): the heaps' records
    # every 1 ms, longer joined submissions, and the title's idle threads at
    # below normal (16 threads are not enough for them to wait their turn).
    # (The write watch asked early, HLE_ASK_EARLY=2, is no longer here: in an
    # in-run A/B in the cell, 2026-12-04, frames were 0.45 ms lower without it.)
    $settings.HLE_HEAP_SYNC_EARLY = '1'
    # (-Safe keeps one part per joined submission: it is the line to start from when something is wrong.)
    if (-not $Safe) { $settings.HLE_JOIN_PARTS = '16' }; $settings.HLE_JOIN_LISTS = '96'
    $settings.HLE_TITLE_PRIORITIES = '1'
    # Our threads that translate list calls, compare title bytes and land
    # copies, sized to the processor so that the title's own threads are not
    # starved. 8/3/3 from 24 logical processors: in-run A/B on a Ryzen 9 5900X
    # with HLE_CCD=near (the translators on the core complex without the
    # title), standing, two runs: eight translators against four, frames
    # -0.8% and -3.4% (median against the neighbours), p90 -7% and -9%, the
    # submitting thread's wait for lists still being translated 24-26 -> 11 ms
    # a frame; the translators' work grows by a third (one list is translated
    # by one thread, and the longest still takes ~30 ms). 4/3/3 from 16 (8 and
    # 6 were too many there: the title's own threads ran short, free roam 6-13
    # ms less preparing a frame, CHANGELOG.md). Fewer logical processors get
    # fewer of ours: 3/2/2 from 12, 2/1/1 from 8, 1/1/1 under 8 (scaled by the
    # same rule, not measured).
    if ($RX7900XTX) {
        $thin, $under, $land = 8, 3, 3
    } else {
        $n = $(if ($Threads) { $Threads } else { [Environment]::ProcessorCount })
        $thin, $under, $land = $(if ($n -ge 24) { 8, 3, 3 } elseif ($n -ge 16) { 4, 3, 3 } elseif ($n -ge 12) { 3, 2, 2 } elseif ($n -ge 8) { 2, 1, 1 } else { 1, 1, 1 })
        $machine += "$n threads"
    }
    $settings.HLE_THIN_THREADS = "$thin"; $settings.HLE_UNDER_THREADS = "$under"
    $settings.HLE_LAND_THREADS = "$land"
    # Memory kept in place (HLE_INPLACE_MB: opening locks the pages into the
    # PC's memory): 3072 MB measured with 32 GB of RAM; 1536 with 16-31 GB, 768
    # under 16 (not measured).
    if ($RX7900XTX) {
        $settings.HLE_INPLACE_MB = '3072'
    } else {
        $gb = $(if ($RamGB) { $RamGB } else { [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB) })
        $settings.HLE_INPLACE_MB = $(if ($gb -ge 32) { '3072' } elseif ($gb -ge 16) { '1536' } else { '768' })
        $machine += ", $gb GB RAM"
    }
    # Copies of title buffers in the card's memory (shader-write compares on the
    # card): the reference PC's 24 GB card takes buffers of 1 MiB and more, up to
    # 1536 MB. Elsewhere the build sizes them by the card's VRAM budget itself
    # (16 MiB / 512 MB up to a 12 GiB budget, 4 MiB / 2048 MB under 20 GiB, so
    # 16 and 20 GB cards, then 1 MiB / a quarter of the budget up to 8192 MB:
    # about 5,900 MB on a 24 GB card; shadow.rs card_limits): forcing 1536 MB on a 12 GB
    # card can fill its memory.
    if ($RX7900XTX) {
        $settings.HLE_CARD_BUFFERS_MIN_MB = '1'; $settings.HLE_CARD_BUFFERS_MB = '1536'
    } else {
        $machine += ', card buffers by VRAM'
    }
    # Pool pages given back when free RAM is low, the
    # title's fills not waiting behind flights, and only the changed levels of
    # a texture sent again (free roam: walking's slowest tenth 7.7 -> 14.1 fps).
    $settings.HLE_POOL_DISCARD = '1'; $settings.HLE_FILL_TITLE = '1'
    $settings.HLE_PARTIAL_DELTA = '1'
    # Renderer ports 1 and 5: the title's 32-bit graphics heap (its 174 MB
    # ring of constants) read and written by the card where the title has it,
    # and constant buffers read in place as raw bytes. The submitting thread
    # worked 60-63 ms a frame against 76-78 (standing, two runs). Port 5
    # changes the translation: the first run after it starts from a cold
    # shader cache (`hle shaders`, then `hle warm --used --jobs 4`).
    $settings.HLE_PORT_CONSTANTS = '1'; $settings.HLE_PORT_CBV = '1'
    # Port 1 for title buffers above 4 GiB (HLE_PORT_BUFFERS) stays off: the
    # title shows the same pages inside bigger buffers that get a copy, and the
    # card's writes into the placed ones leave those copies with old bytes (a
    # verifier drive, 2026-12-05: 143 misses with it, 0 without). Placing only
    # the buffers no bigger one shows kept it correct but placed about 1 % of
    # their bytes (docs/tuning.md).
    # Renderer port 2: the title's six descriptor record stores tell which slots
    # of its view heap they wrote, in place of asking the write watch for the
    # whole heap every round (a fallback looks at 16 of its written pages a frame).
    # In-run A/B (standing, 15 phases of 20 s): the heaps' records 27.9 ->
    # 19.3 ms a frame, the submitting thread worked 55.2 -> 50.9 ms, frames 1.5%
    # less (ON below its OFF neighbours in 6 of 7). Of the records the fallback
    # finds untold, 98% name the view they named before; about 6 a frame are new
    # views, which no write of the CPU to the heap's addresses makes (a writer
    # trace caught only the six stores). No picture defect standing or walking.
    $settings.HLE_PORT_DESCRIPTORS = '1'
    # The views of the title's batch page-mapping copies (its GPU view of the streaming pool,
    # which its CPU does not touch) kept in our books and mapped only when touched, in place of
    # a map and an unmap call a page under the address-space lock. Two drives from the same save
    # (one exe, off and on): remapping 316 -> 118 ms a second (median), frames p90 177 -> 141 ms
    # and p99 457 -> 271 ms, time in frames of 250 ms or more 13.3 -> 5.4%, the median the same,
    # with more draws and less free RAM in the second; about 2,100 calls a second spared, three
    # views made real in the whole drive; no picture defect from it.
    $settings.HLE_SOFT_VIEWS = 'copies'
    # The title's 6.1 GB page pool made of 256 MB sections instead of one: Windows keeps a
    # section's views in one list under one lock, and every map and unmap of a view of that
    # section waits while the list is walked. Five drives on this preset from the same save and
    # route (diagnostics build): without it the title's remapping calls turned 5-15 times slower
    # near the city in all three (up to 914 us a call, one call of the title's held up to 3.2 s,
    # texture uploads down to a fifth) and cars whose textures had not come went missing; with it,
    # in two, no slow period (at most 99 us a call) and no car missing. Frames in the scene the same
    # (74.0 ms without, 71 and 74 with; p90 94 against 87 and 87), the kernel's time per ms of
    # frame the same (1.93 without, 2.07 and 1.81 with).
    $settings.HLE_SECTION_MB = '256'
    # A guarded texture wholly in those views, which the guard saw unwritten and the hash
    # never found changed behind it, is hashed every 32nd frame instead of every 8th (hot
    # textures and videos keep the short turn). In-run A/B on this preset with port 7 (test spot,
    # standing, 11 pairs of 20 s phases, a counter of changed bytes on both sides): textures
    # hashed 17.3 -> 5.5 MB a frame, the submitting thread's texture time -0.9 ms and its
    # work -1.4 ms a frame, frames -1.1 % median of the pairs (8 of 11 lower), -1.5 % at
    # equal draws, p90 61.0 -> 58.3 ms; no change the guard did not see and no picture defect,
    # a loading screen included. Driving not measured.
    $settings.HLE_TEXTURE_TURN = '32'
    # Host memory: preludes come from one pool shared by all lists, handed back
    # when their submission's fence is passed, in place of one command allocator
    # (about 1.5 MB, never given back) for each list. Standing, two pairs
    # of runs: own preludes 1050 -> 0 (the pool made 74 and handed them out
    # 356251 times), write-combined memory 13.93 -> 12.43 GB with the same
    # textures alive (the other pair held 1 GB more textures and showed no
    # total drop). In-run A/B (15 phases of 20 s): +1.6% frame time, within
    # the 2% kept.
    # HLE_LIST_POOL_IDLE_S stays 0 (idle host lists kept): at 10 s most of
    # the lists it let go were made again on the title's threads within minutes
    # (194 let go, 169 made again; 313 and 259 in the other pair), for about 25
    # fewer lists alive.
    $settings.HLE_PRELUDE_POOL = '1'
    # Host memory: the windows (1 MiB copies of title memory the card reads,
    # 4-6 GB of the PC's memory pinned while driving) go to card memory the
    # CPU maps (resizable BAR), up to 20 % of the card's budget and none under
    # a budget of 17 GiB (cards of 16 GB and less keep them in the PC's memory:
    # the title holds about 11 GB of the card), but from 12 GiB on a PC of about
    # 20 GB of RAM or less (its memory shared with the card under a 10 GiB
    # budget, which windows in the PC's memory would fill; not measured); they make room by letting the
    # longest idle texture copies go (1.4-2 % of those made again). Drives on this preset: the PC's
    # memory pinned for the card 7.7-10.2 -> 4.0-5.3 GB; at the world's load
    # free RAM 0.9-2.0 -> 5.2 GB and the game in memory 16.7 -> 13.6 GB; an
    # in-run A/B moved 1.7 GB of windows to the card in a 90 s phase and back;
    # frames within the drives' noise; no picture defect. Off by itself on a
    # card without BAR. Memory, not speed.
    $settings.HLE_WINDOWS_BAR_MB = '6144'
    # The PC's RAM the game holds, cut where it was ours and idle (release drives on
    # this PC, the same start, the first minutes driving: free RAM 1.1-2.7 -> 2.6-3.9
    # GB, the game's working set 15.2-16.2 -> 13.3-15.5 GB; nothing kept growing in
    # either: what grows while driving is the card's commit mirror, and it stops
    # at the room rule's line). All windows on the card (28 % of the budget, up to
    # HLE_WINDOWS_BAR_MB); lists of ours hold a host list only while they record
    # (about 400 fewer host lists, 1-2 MB of the driver's memory each, and less
    # work on the line's thread); pool pages refilled after their unmapping are no
    # longer reset; capacity only a burst needed given back; the pool discard from
    # the load on. Frames: not compared (the second drive went through far heavier
    # streets). Off by themselves: HLE_POOL_DISCARD_SOFT (its reads of reset
    # pages counter rose at once) and HLE_SEND_BAR (cost the line's thread before).
    $settings.HLE_WINDOWS_BAR_PCT = '28'; $settings.HLE_LIST_LAZY = '1'
    $settings.HLE_POOL_DISCARD_FRESH = '1'; $settings.HLE_SHRINK_KEPT = '1'
    $settings.HLE_POOL_DISCARD_BELOW_MB = '0'
    # The heaps' descriptor records read where they are and compared with AVX2
    # as read, in place of a copy of each changed page first. In-run A/B (19
    # pairs of 20 s phases: standing, videos, moving, standing in the 3D scene): reading and comparing 4.6 -> 3.3 ms a frame,
    # lower in every pair; the submitting thread's wait for the pass 3.0 ->
    # 2.3 ms; frame times within the phases' noise; no picture defect.
    $settings.HLE_SYNC_IN_PLACE = '1'
    # With the PC's memory pressured (on for most of a run on a 32 GB PC: below 3 GB
    # free), the once-a-second sweep lets go only of the list scratch chunks no list
    # took since the sweep before, not of all of them: those were made again within
    # the second. In-run A/B (standing, 10 pairs of 20 s phases): the sweep
    # 0.43 -> 0.10 ms a frame and its longest call 19-28 -> 5-12 ms, chunks made
    # 2.26 -> 0.05 a frame, the submitting thread -0.26 ms, the recording threads
    # -2.9 ms, frames -0.35 ms on average (lower in 8 of 10 pairs), p90 -0.73 ms;
    # free RAM the same (1 MB more kept).
    $settings.HLE_CHUNK_TRIM_IDLE = '1'
    # Renderer port #6: the guards' lock shared, each block changed under its
    # own claim, so the title's write faults and the refreshes' looks at view
    # memory no longer queue behind one another (with it, the submission's
    # look at what copies nothing is planned beside the submitting thread).
    # In-run A/B on this preset (standing, 15 phases of 20 s): all
    # threads' waits for the guards' lock 26.4 -> 4.0 ms a frame, finding
    # what view memory was written 16.3 -> 8.4 ms, protection changes 4.0 ->
    # 5.0 ms, frames 2.6% less (median against the OFF neighbours; ON below
    # them in 6 of 7). Measured before ports 1, 2 and 5 were on it was worse
    # (protection changes 7 -> 16 ms).
    $settings.HLE_PORT_GUARD = '1'
    # Renderer port #7: a round of the heaps' records is asked for when the
    # title submits, so it runs while the submission waits in the line, and
    # the journal's notes are kept in parts with locks of their own. In-run
    # A/B on this preset with eight list translators (standing, 10
    # pairs of 20 s phases): the submitting thread's wait for the heaps'
    # records 6.6 -> 2.4 ms a frame, its work 41.4 -> 38.4 ms, frames 49.1 ->
    # 46.1 ms median (-6.2 %; ON below its OFF neighbours in 8 of 9 pairs,
    # one even), p90 55.3 -> 53.5 ms; no picture defect. With four
    # translators it was neutral: the submitting thread then stood at lists
    # still being translated, not at the records. One drive with the same
    # A/B: the wait 5.9 -> 3.0 ms, frames within the drive's noise, no error.
    $settings.HLE_PORT_JOURNAL = '1'
    # The once-a-frame pass over the heap's buffer views: the slots' ranges noted and the
    # copies' references taken by the threads that look at them (not one after it), what
    # nobody waits for done after the list was told, and most of the next frame's pass
    # begun when the title's present ends, the list's own pass looking at the slots
    # written since. The list that first needs the pass waits for it at its close, and the
    # submitting thread for that list, while the card runs out of work. In-run A/B on this
    # preset with eight list translators (standing, 9 pairs of 15 s phases, the pass about
    # 25 ms): frames 44.65 -> 43.2 ms (-1.3 ms median of the pairs, lower in 8 of 9), frame
    # to frame -5.6 ms of unevenness (9 of 9), the close's wait 9.6 -> 1.0 ms, the submitting
    # thread and the translators the same, p90 -0.75 ms; no picture defect. Driving, 9 pairs
    # of 30 s phases: the pass 33.4 -> 15.5 ms and the close's wait 8.9 -> 2.5 ms, 9 of 9;
    # frames -0.6 ms, unresolved (the same noise as the drive's), no picture defect.
    # (-Safe: off, as the pass begun ahead changes when views are looked at.)
    if (-not $Safe) { $settings.HLE_HEAP_PASS_WIDE = '1'; $settings.HLE_HEAP_PASS_EARLY = '1' }
    # What shaders write to write-combined title memory (the title's CPU writes
    # it and does not read it back), in buffers of 1 MiB and more, is not
    # fetched back from the card. In-run A/B (standing, 7 pairs of 20 s
    # phases): median frame 69.2 -> 51.9 ms, -17.0 ms, lower in every pair
    # (the heap's pass -6.9 ms, compares -1.25); moving, lower in the 2 pairs
    # with alike draws. A 5-minute walk and drive with it on throughout: no
    # picture defect, memory as in other drives. (Measured on main 44718da0,
    # before ports 6 and SOFT_VIEWS were on in this preset.)
    $settings.HLE_SKIP_WC_BACK = '1'
    # On a processor with two or more last-level caches of one size (a Ryzen
    # with two core complexes), our own threads are placed by core complex:
    # near keeps the submitting thread and its helpers beside the
    # title's threads, on the cache with processor 0 where the title pins
    # them, and sends only the list translators to the other complex; far
    # sends all of ours there. In-run A/B on a Ryzen 9 5900X, median against
    # the OFF neighbours: far against none (standing, 18 pairs of 20 s
    # phases, main 1c479b29): frames -3.3%, p90 -5.0%, lower in 17 of 18.
    # Near against far (main daef5bd3, this preset): standing at the test spot, 12
    # pairs: -1.5%, p90 -6.6%, lower in 10 of 12; driving, 5 pairs: -14.8%,
    # p90 -13.7%, lower in 4 of 5 (the title's waits at presents -35%, list
    # translation -12%; the submitting thread works 11-18% more beside the
    # title). Nothing changes on one complex, X3D or two kinds of cores.
    $settings.HLE_CCD = 'near'
}
foreach ($k in $More.Keys) { $settings[($k -replace '^VICTORY_', 'HLE_')] = ([string]$More[$k] -replace 'VICTORY_', 'HLE_') }
# The smaller console model's limits, with -More's settings in: what cannot run there stops the
# start, saying why; what does nothing there is left out.
if ($smaller) {
    $repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
    # AMD's DLLs for PC, found as the start finds them: -FidelityFX, HLE_FIDELITYFX_DIR, then
    # fidelityfx_dir in the config file (HLE_CONFIG, else hle.toml, or the old victory.toml); their
    # upscaler signed by AMD, in a folder outside any repository (hle-core's policy).
    $ffx = $settings.HLE_FIDELITYFX_DIR
    if (-not $ffx) { $ffx = $env:HLE_FIDELITYFX_DIR }
    if (-not $ffx) { $ffx = Get-ConfigFidelityFX }
    $missing = ''
    if (-not $ffx) {
        $missing = 'no folder is named (-FidelityFX, HLE_FIDELITYFX_DIR or fidelityfx_dir in hle.toml)'
    } else {
        if (-not [IO.Path]::IsPathRooted($ffx)) { $ffx = Join-Path $repo $ffx }
        $dll = Join-Path $ffx 'amd_fidelityfx_upscaler_dx12.dll'
        if (-not (Test-Path -LiteralPath $dll -PathType Leaf)) {
            $missing = "no amd_fidelityfx_upscaler_dx12.dll in $ffx"
        } else {
            $inside = ''
            for ($at = (Resolve-Path -LiteralPath $ffx).Path; $at; $at = Split-Path $at -Parent) {
                if (Test-Path -LiteralPath (Join-Path $at '.hle-root') -PathType Leaf) { $inside = $at; break }
            }
            $sign = Get-AuthenticodeSignature -LiteralPath $dll
            if ($inside) { $missing = "$ffx is inside the repository $inside, where the start does not use it" }
            elseif ($sign.Status -ne 'Valid' -or $sign.SignerCertificate.Subject -notlike '*Advanced Micro Devices*') { $missing = "$dll does not carry AMD's signature (Windows says $($sign.Status) of it)" }
        }
    }
    if ($missing) {
        Write-Host "play.ps1: the smaller console model needs AMD's FidelityFX DLLs for PC (README.md, ""AMD FidelityFX""): $missing. The title upscales with FidelityFX there, and without them its own console build of it runs, which drew a black world on other PCs. Not started."
        return
    }
    if ($settings.HLE_FSR -eq 'native') {
        Write-Host 'play.ps1: -Fsr native on the smaller console model: its scene would be 1080p, past the 720p the title''s memory budgets there are made for (it stops); quality, balanced or performance. Not started.'
        return
    }
    if ($settings.HLE_OUTPUT -match '^\s*(\d+)\s*[xX]\s*(\d+)\s*$' -and ([int]$Matches[1] -gt 1920 -or [int]$Matches[2] -gt 1080)) {
        Write-Host "play.ps1: HLE_OUTPUT=$($settings.HLE_OUTPUT) on the smaller console model: above 1920x1080 its scene passes the 720p the title's memory budgets there are made for (it stops). Not started."
        return
    }
    if ($settings.ContainsKey('HLE_RENDER_SCALE')) {
        Write-Host 'play.ps1: HLE_RENDER_SCALE does nothing on the smaller console model (it scales the title''s own upscaler; FidelityFX upscales there): left out'
        $settings.Remove('HLE_RENDER_SCALE')
    }
    # Its render targets are smaller (a 720p scene, a 1080p picture): half the room the card keeps
    # for them (3072 MB otherwise), as two other projects' settings for it have.
    if (-not $settings.ContainsKey('HLE_CARD_ROOM_FOR_TARGETS_MB')) { $settings.HLE_CARD_ROOM_FOR_TARGETS_MB = '1536' }
}

# What this start runs with, one line, so a log or a terminal shows which preset it was.
$names = @(); if ($RX7900XTX) { $names += 'RX7900XTX' } elseif ($Tuned) { $names += "Tuned for $machine" }; if ($Safe) { $names += 'Safe' }; if ($RayTracing) { $names += 'RayTracing' }
if ($Fsr) { $names += "FSR $Fsr" }; if ($FrameGen) { $names += 'FrameGen' }
if ($names.Count -eq 0) { $names = @('base') }
if ($PSBoundParameters.ContainsKey('Console')) { $names += "console $consoleModel" }
$line = ($settings.Keys | Sort-Object | ForEach-Object { "$($_ -replace '^HLE_', '')=$($settings[$_])" }) -join ' '
Write-Host "play.ps1 [$($names -join ' + ')] $Build, $($settings.Count) settings: $line"
# A PC of 20 GB of RAM or less (docs/requirements.md): the layer puts the windows in the card's
# memory by itself there, whatever the preset (resizable BAR needed; the log says whether it
# could), and the run commits far more than the RAM, so the page file has to be three times
# the RAM. Said here, before the start; nothing is changed (scripts\pagefile.ps1: in yellow
# only when the page file cannot get there; a plain line when it gets there only by growing).
$ramGB = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)
if ($ramGB -le 20) {
    Write-Host "play.ps1: $ramGB GB of RAM: the windows go to the card's memory by themselves (Smart Access Memory, resizable BAR, must be on); close other programs while it runs"
    & (Join-Path $PSScriptRoot 'pagefile.ps1') -Brief
}
if ($List) { return }

$hle = Join-Path $PSScriptRoot "..\target\$Build\hle.exe"
if (-not (Test-Path $hle)) { Write-Host "No $hle. Build it first (README.md)."; return }
if (-not (Test-Path $Exe)) { Write-Host "No $Exe."; return }
# (Other settings left over in this window go; where your files are stays.)
$paths = 'HLE_CONFIG', 'HLE_GAME_DIR', 'HLE_CACHE_DIR', 'HLE_DATA_DIR', 'HLE_FIDELITYFX_DIR'
Get-ChildItem Env:HLE_* | Where-Object { $_.Name -notin $paths } | ForEach-Object { Remove-Item "Env:$($_.Name)" }
foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }
$Exe = (Resolve-Path $Exe).Path
# The caches made ahead tell what they have done as it changes, at most ten times a second and at
# least every half second (`--progress`): shown here as
# two bars over the window's text (the step; how many of how many, the time on it and about how
# long is left), not printed, so that a run's log keeps their own lines and the summary below.
# After a new translator or driver they take minutes (a run's log: shaders 209 s and pipelines
# 471 s on a cold driver cache), and before they said nothing for minutes at a time.
function Format-Span([TimeSpan]$Span) {
    if ($Span.TotalHours -ge 1) { '{0}:{1:mm\:ss}' -f [int][math]::Floor($Span.TotalHours), $Span } else { '{0:m\:ss}' -f $Span }
}
$ahead = @{ Clock = [Diagnostics.Stopwatch]::new(); Phase = ''; Since = 0L; LimitAt = -1.0; HeavyAt = -1.0; NearAt = -1.0
    Window = $null; State = $(if ($AheadState) { $AheadState } else { Join-Path ([IO.Path]::GetTempPath()) "hle-ahead-$PID.json" }) }
function Show-Ahead([int]$Step, [int]$Steps, [string]$What) {
    process {
        $line = "$_"
        if ($line -notmatch '^progress step=\S+ phase=(\S+) done=(\d+) total=(\d+) note=(\S+) ms=(\d+)$') { return $line }
        $phase = $Matches[1]; $done = [long]$Matches[2]; $total = [long]$Matches[3]; $note = $Matches[4]; $ms = [long]$Matches[5]
        if ($phase -ne $ahead.Phase) { $ahead.Phase = $phase; $ahead.Since = $ms }
        # The heavy ones and those near the ones drawn with (-WarmNear) come in the same command, the
        # near ones as a step of their own; both within one -WarmMinutes.
        $limit = -1
        if ($phase -eq 'heavy' -or $phase -eq 'near') {
            $limit = $WarmMinutes * 60
            if ($ahead.LimitAt -lt 0) { $ahead.LimitAt = $ahead.Clock.Elapsed.TotalSeconds }
        }
        if ($phase -eq 'heavy') {
            $What = 'Slow pipelines known, the slowest first'
            if ($ahead.HeavyAt -lt 0) { $ahead.HeavyAt = $ahead.Clock.Elapsed.TotalSeconds }
        }
        if ($phase -eq 'near') {
            $Step = 3; $What = $(if ($WarmNear -ge 100000) { 'Every other pipeline the title made, likeliest first' } else { 'Likely next pipelines, the likeliest first' })
            if ($ahead.NearAt -lt 0) { $ahead.NearAt = $ahead.Clock.Elapsed.TotalSeconds }
        }
        $doing = switch ($phase) {
            'driver' { 'the graphics driver opens (it reads its own pipeline cache first)' }
            'cached' { 'already made for this translator and card' }
            'none' { 'nothing written down yet' }
            'translating' { 'translated' }
            'again' { 'made again, one process at a time' }
            'start' { 'starting' }
            default { 'made' }
        }
        $bar = @{ Id = 2; ParentId = 1; Activity = $What; CurrentOperation = "$(Format-Span ([TimeSpan]::FromMilliseconds($ms))) on this step" }
        if ($total -gt 0) {
            $bar.PercentComplete = [math]::Min(100, [int](100 * $done / $total))
            $bar.Status = '{0:N0} of {1:N0} {2}' -f $done, $total, $doing
            $spent = ($ms - $ahead.Since) / 1000
            if ($done -gt 0 -and $spent -ge 3) { $bar.SecondsRemaining = [int](($total - $done) * $spent / $done) }
            if ($limit -ge 0) {
                # Stopped at the limit; the next start goes on from there.
                $within = $limit - ($ahead.Clock.Elapsed.TotalSeconds - $ahead.LimitAt)
                $bar.SecondsRemaining = [int][math]::Max(0, [math]::Min($(if ($bar.ContainsKey('SecondsRemaining')) { $bar.SecondsRemaining } else { $limit }), $within))
                $bar.CurrentOperation += $(if ($WarmMinutes -ge 1440) { '; no time limit: stopped, the next start goes on' } else { "; at most $WarmMinutes min at a start, the next one goes on" })
            }
        } elseif ($done -gt 0) {
            $bar.Status = '{0:N0} {1}' -f $done, $doing
        } else {
            $bar.Status = $doing
        }
        if ($note -ne '-') { $bar.Status += ' (' + ($note -replace '[=_]', ' ') + ')' }
        $overall = 'step {0} of {1}: {2}; {3} in all' -f $Step, $Steps, $What, (Format-Span $ahead.Clock.Elapsed)
        Write-Progress -Id 1 -Activity 'Caches made ahead of the start' -Status $overall
        Write-Progress @bar
        # A window of its own as soon as there is something to wait for (work to do, or a driver
        # that reads its cache for seconds), so that the bars are seen even when this one is
        # hidden or its output goes to a log; it closes when the caches are done (-NoAheadWindow:
        # none). Nothing to do opens nothing.
        if (-not $NoAheadWindow -and -not $ahead.Window -and (($total -gt 0) -or $phase -eq 'translating' -or ($phase -eq 'driver' -and $ms -ge 3000))) {
            try {
                $ahead.Window = Start-Process powershell -PassThru -ErrorAction Stop -ArgumentList @(
                    '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$(Join-Path $PSScriptRoot 'ahead-window.ps1')`"",
                    '-State', "`"$($ahead.State)`"", '-Parent', $PID)
            } catch { $ahead.Window = $true }
        }
        # (And in -AheadState's file, for a window of one's own, with the phase as the programs name it.)
        if ($ahead.Window -or $AheadState) {
            $state = @{ Overall = $overall; What = $What; Status = $bar.Status; Operation = $bar.CurrentOperation
                Percent = $(if ($bar.ContainsKey('PercentComplete')) { $bar.PercentComplete } else { -1 })
                Left = $(if ($bar.ContainsKey('SecondsRemaining')) { $bar.SecondsRemaining } else { -1 }); Done = $false
                Phase = $phase }
            Send-Ahead $state
        }
    }
}
# The bars' state for the window above, written whole (a new file renamed over the old one).
function Send-Ahead($State) {
    try {
        [IO.File]::WriteAllText("$($ahead.State).new", ($State | ConvertTo-Json -Compress))
        Move-Item -LiteralPath "$($ahead.State).new" -Destination $ahead.State -Force -ErrorAction Stop
    } catch { }
}
Push-Location (Join-Path $PSScriptRoot '..')   # hle.toml is looked for here
try {
    # The caches made ahead, with the same settings as the run (a translation is
    # served only under the key it was made with): shaders when the key changed,
    # then the pipelines earlier runs drew with that the driver does not have yet.
    if ($Warm -ne 'off') {
        $folder = Split-Path $Exe -Parent
        Write-Host "play.ps1: caches ahead (-Warm $Warm; -Warm off skips this)"
        $ahead.Clock.Restart()
        $steps = $(if ($WarmNear -gt 0) { 3 } else { 2 })
        $shaders = @('shaders', '--progress') + @(if ($Warm -ne 'always') { '--if-new' }) + @($folder)
        & $hle @shaders | Show-Ahead 1 $steps "Translating the title's shaders for this PC"
        $took = $ahead.Clock.Elapsed.TotalSeconds
        $pipelines = @('warm', '--used', '--progress', '--minutes', "$WarmMinutes") + $(if ($WarmNear -gt 0) { @('--near', "$WarmNear") } else { @() })
        & $hle @pipelines | Show-Ahead 2 $steps 'Pipelines your runs met before'
        Write-Progress -Id 2 -ParentId 1 -Activity 'Pipelines your runs met before' -Completed
        Write-Progress -Id 1 -Activity 'Caches made ahead of the start' -Completed
        if ($ahead.Window -or $AheadState) {
            # The window closes itself on this; -AheadState's file is left done for its reader.
            Send-Ahead @{ Done = $true }
            if ($ahead.Window -is [Diagnostics.Process]) { $null = $ahead.Window.WaitForExit(3000) }
            if (-not $AheadState) { Remove-Item -LiteralPath $ahead.State -ErrorAction SilentlyContinue }
        }
        # In the run's log too: how long the start waited for them.
        $all = $ahead.Clock.Elapsed.TotalSeconds
        $parts = @()
        if ($ahead.HeavyAt -ge 0) { $parts += 'heavy ones {0:0} s' -f ($(if ($ahead.NearAt -ge 0) { $ahead.NearAt } else { $all }) - $ahead.HeavyAt) }
        if ($ahead.NearAt -ge 0) { $parts += 'near ones {0:0} s' -f ($all - $ahead.NearAt) }
        $of = $(if ($parts) { ', of them ' + ($parts -join ', ') } else { '' })
        Write-Output ('play.ps1: caches ahead in {0:0} s (shaders {1:0} s, pipelines {2:0} s{3})' -f $all, $took, ($all - $took), $of)
        if ($Warm -eq 'only') { Write-Host 'play.ps1: -Warm only: the title is not started'; return }
    }
    & $hle run $Exe --console $consoleModel --execute
} finally { Pop-Location }
