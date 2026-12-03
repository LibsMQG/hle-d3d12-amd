# hle-d3d12-amd start window: how the title starts, on four pages, kept for the next time, and
# the start itself.
#   launcher.cmd             in the repository folder: double-click for the window
#   scripts\launcher.ps1     the same, from a PowerShell window
#   -Run                     starts the title with the kept choices, in this window (the window's
#                            Start runs this hidden, with -Log, and shows its output itself)
#   -Run -WarmOnly           only makes the caches ahead with them (the window's Update preload)
#   -PrintArgs               prints the scripts\play.ps1 line the kept choices make, and stops
#   -ListSettings            prints every setting play.ps1 would start with (play.ps1 -List)
#   -Smoke                   builds the window without showing it, and stops (a check)
#   -Settings <file>         the choices in that file, not %LOCALAPPDATA%\hle\launcher.ini
#   -State <file>            with -Run: the bars' state for the window (play.ps1 -AheadState, and
#                            -NoAheadWindow: the window shows them itself)
#   -Preset, -Build          start with these in place of the kept ones (scripts\setup.ps1 hands
#                            over the ones it was given), kept from then on
#   -Log <file>              with -Run: the start's output in that file (the window's Output page
#                            shows it as it is written; the window starts it with no console)
#   -Plan -Log <file>        what is missing of the caches made ahead, counted and not made
#                            (play.ps1 -WarmPlan, when this play.ps1 has it), written to that file
# Pages: Play (what is ready, the shaders and pipelines made ahead by a preset with their bars live,
# Start), Graphics (the console model and the picture, AMD FidelityFX, ray tracing), Paths (your
# copy, hle.toml, AMD's DLLs, the build and the preset, each found by itself unless one is picked,
# and each checked to be what it should: the title's executable, a valid hle.toml, AMD's DLLs
# signed by AMD) and Output (what the start prints, as it prints it; it opens no console window).
# Every choice is a switch of scripts\play.ps1 (docs/tuning.md says what each one measured): the
# window only keeps them and starts play.ps1 with them. They take effect at the start, as each
# changes how the title starts, but for the window mode (Alt+Enter or F11 in game) and the numbers
# panel (F3). Nothing is downloaded.
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
param(
    [string]$Settings = '',
    [switch]$Run,
    [switch]$WarmOnly,
    [switch]$Pause,
    [switch]$PrintArgs,
    [switch]$ListSettings,
    [switch]$Smoke,
    [string]$State = '',
    [string]$Preset = '',
    [string]$Build = '',
    [string]$Log = '',
    [switch]$Plan
)
$ErrorActionPreference = 'Stop'
# Numbers and times in English, whatever the PC's language.
$en = [Globalization.CultureInfo]::InvariantCulture
$self = $PSCommandPath
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$play = Join-Path $PSScriptRoot 'play.ps1'
$kept = Join-Path $env:LOCALAPPDATA 'hle'
if (-not $Settings) { $Settings = Join-Path $kept 'launcher.ini' }
$logs = Join-Path $kept 'logs'
$pcInfo = $null
$ffxFound = $null

# The choices: the value kept in the file, then what the window shows. The first one is the default.
$options = [ordered]@{
    Build       = @(@('auto', 'found by itself'), @('diag', 'diag (the measurement build)'), @('release', 'release'))
    Preset      = @(@('auto', 'found by itself'), @('RX7900XTX', 'RX7900XTX (the measured values)'),
        @('Tuned', 'Tuned (sized to this PC)'), @('Safe', 'Safe (without the newer ways)'), @('base', 'none (the base line)'))
    Console     = @(@('series-x', 'full-size (series-x)'), @('series-s', 'smaller (series-s)'))
    Output      = @(@('title', "the title's own (3840x2160)"), @('screen', "the screen's size"), @('2560x1440', '2560x1440'),
        @('1920x1080', '1920x1080'), @('1664x936', '1664x936'), @('1280x720', '1280x720'))
    RenderScale = @(@('title', "the title's own (2/3)"), @('1.0', '1.0'), @('0.85', '0.85'), @('0.75', '0.75'),
        @('0.6', '0.6'), @('0.5', '0.5'))
    Window      = @(@('pc', "this PC's setting"), @('borderless', 'borderless fullscreen'), @('window', 'a window'))
    Fps         = @(@('preset', "60 (the preset's; 30 with Safe)"), @('60', '60'), @('off', "30 (the title's)"), @('0', 'no limit'))
    Panel       = @(@('off', 'off'), @('on', 'on'))
    Fsr         = @(@('off', "off (the title's own upscaler)"), @('native', 'FSR native (the output size)'),
        @('quality', 'FSR quality (2/3)'), @('balanced', 'FSR balanced (1/1.7)'), @('performance', 'FSR performance (1/2)'))
    FsrVersion  = @(@('dll', "the DLLs' pick (their newest)"), @('4.1', '4.1'), @('3.1', '3.1'))
    FrameGen    = @(@('off', 'off'), @('on', 'on'))
    RayTracing  = @(@('off', 'off'), @('on', 'on'))
    Translate   = @(@('changed', 'when their key changed'), @('always', 'at every start'))
    SkipMovies  = @(@('off', 'play them'), @('once', 'skip the opening ones'), @('all', 'skip all (menus stay dark)'))
    PcControls  = @(@('off', 'off (the keyboard as a pad)'), @('on', 'on'))
    LogFile     = @(@('on', 'on'), @('off', 'off'))
}
# What is made ahead of a start: shaders when their key changed, the pipelines earlier runs drew
# with, and then as much more as the preset says (the levels of scripts\play.ps1 -WarmPreset:
# -WarmNear and -WarmMinutes; times of the reference PC, on a cache of 4,544 pipelines drawn
# with). The first one is the default. The near ones are experimental: in one drive the title made
# again some 50 heavy compute pipelines the warm had made, and whether the near ones are why is
# being measured. For all of them, after a restart of the PC the driver reads its whole cache
# again before the title, about 14 ms a MB.
$warmPresets = [ordered]@{
    base   = @{ Name = 'Base'; Minutes = 5; Near = 0; Time = 'seconds; 8-10 min after a new driver'; Mark = 'recommended'
        Text = 'The pipelines already drawn and the heavy ones known, at most 5 min a start.'
        Help = 'The pipelines earlier runs drew with that the driver does not have, then those known to take long, at most 5 minutes a start (-WarmNear 0 -WarmMinutes 5). A few seconds a start; 8-10 minutes once after a new driver, AMD Software or translator (measured: 459-567 s for 2,870 pipelines, 4 processes).'
    }
    near5  = @{ Name = 'Near 5'; Minutes = 15; Near = 5; Time = '~9 min once (estimated)'; Mark = 'experimental'
        Text = 'Also about 8,700 near ones (5 places), at most 15 min a start.'
        Help = 'Experimental. Also the pipelines within 5 places of one earlier runs drew with, in the order the title made them (-WarmNear 5 -WarmMinutes 15): about 8,700 more, some 9 minutes once and about 0.75 GB more of driver cache (estimated); the next start goes on where one stopped. Whether the near ones make the title make others again is being measured.'
    }
    near20 = @{ Name = 'Near 20'; Minutes = 30; Near = 20; Time = '~14 min once, +1.2 GB'; Mark = 'experimental'
        Text = 'Also about 14,400 near ones (20 places), at most 30 min a start.'
        Help = 'Experimental. Also the pipelines within 20 places (-WarmNear 20 -WarmMinutes 30): measured, 13,646 pipelines in 822 s and a driver cache 1.2 GB larger; once per translator or driver. A larger cache costs at a cold start: after a restart the driver reads it all, about 14 ms a MB. Whether the near ones make the title make others again is being measured.'
    }
    off    = @{ Name = 'Off'; Minutes = 0; Near = 0; Time = 'starts at once'; Mark = 'for tests'
        Text = 'Nothing made ahead: new pipelines stutter in game (up to 0.5 s a frame).'
        Help = 'Nothing made ahead (-Warm off): the title starts at once and makes every pipeline it meets in game, frames of up to half a second for a slow one. For tests.'
    }
}
# The presets' earlier names, read as the ones they became.
$renamedPresets = @{ around = 'near5'; complete = 'near20'; none = 'off' }
# Kept as text: a path, or nothing for the one found by itself.
$texts = @('Exe', 'Config', 'FidelityFX', 'More')
# What each choice does, as its tooltip. Numbers are of the reference PC (docs/tuning.md).
$help = @{
    Exe         = "Your own copy's executable. Found by itself: the biggest one in game_dir of hle.toml (or HLE_GAME_DIR), as scripts\setup.ps1 offers it."
    Config      = 'The settings file the program reads (hle.toml: where your copy, the caches and the saves are). Found by itself: HLE_CONFIG, else hle.toml in the repository folder; none, the program uses %LOCALAPPDATA%\hle.'
    FidelityFX  = "The folder with AMD's FidelityFX DLLs for PC, for FSR and frame generation (README.md, AMD FidelityFX). Found by itself: HLE_FIDELITYFX_DIR, fidelityfx_dir in hle.toml, or a folder of them next to the repository folder or in %LOCALAPPDATA%\hle\fidelityfx. The program loads them only signed by AMD."
    Build       = 'diag: target\diag\hle.exe, the build every number in the README is of. release: target\release\hle.exe. Found by itself: diag if it is built, else release. Either is built first (start.cmd once, or README.md, How to run it).'
    Preset      = 'The measured switches (docs/tuning.md). RX7900XTX: the exact values of the reference PC (RX 7900 XTX 24 GB, a 12-core Ryzen, 32 GB). Tuned: the same switches sized to this PC (not tested as such). Safe: without the newer, faster ways, the first thing to try when something is wrong. Found by itself: RX7900XTX on a PC like the reference one, else Tuned, as scripts\setup.ps1 picks it.'
    Console     = "The console model the title starts as (play.ps1 -Console; README.md, The console model). Full-size: the default, the one every number here was measured with. Smaller: a 1080p picture from a 720p scene, with that model's memory budgets. It needs AMD's DLLs (Paths), signed by AMD and outside the repository, as the title upscales with FidelityFX there; Start waits for them, for an upscaling other than FSR native and for a resolution of at most 1920x1080 (the screen's size is at most that there). The render scale does nothing there; frame generation brings FSR quality. Measured standing, the same build for both: not faster (38 ms a frame against 40: the CPU's submitting thread is the limit) and less memory (24,153 MB private at the peak against 30,229; 11,222 MB of the card against 14,105); a first short drive already took 32,404 MB. With frame generation on it, subtitles were seen broken."
    Output      = "The size the title renders and lays out its picture for (HLE_OUTPUT), in place of its own 3840x2160; the window stretches it to the screen. The screen's size: the largest of the title's sizes that fits this screen. At the start: the title makes its back buffers at that size. Not measured on this tree."
    RenderScale = "The title's own upscaler's render scale (HLE_RENDER_SCALE), in place of its 2/3; tried at 1.0 only. With FSR the title does not use it. Not measured."
    Window      = 'Borderless fullscreen or a window. This PC''s setting: as play.ps1 reads it from the environment (borderless unless HLE_FULLSCREEN is 0); the other two hold over it. Alt+Enter or F11 switch it in game at any time.'
    Fps         = "Frames a second for light frames, those of videos, loading screens, the pause menu and the map, in place of the title's 30 (HLE_FPS); the world stays at the title's 30. Measured: loading 30 -> 59, pause 51-60, map 30 -> 42-50."
    Panel       = "The run's numbers on the picture (HLE_PANEL); F3 shows and hides it in game. In the diag build only."
    Fsr         = "AMD FidelityFX upscaling in place of the title's own (HLE_FSR): native renders at the output size, quality at 2/3, balanced at 1/1.7, performance at 1/2. Needs AMD's DLLs (Paths): without them the title keeps its own upscaler and the log says why. The title picks its upscaler as it starts. Measured in the title (diagnostics build, standing): quality with FSR 4.1.2, 2560x1440 to 3840x2160, about 48 ms a frame and 21 frames a second, as with the title's own upscaler at that size (the frame is the CPU's); sharp, no trails."
    FsrVersion  = "The upscaler among those AMD's DLLs offer for the card (HLE_FIDELITYFX_UPSCALER). Their own pick is their newest: on an RX 7000 card 4.1.2, measured here at about 48 ms a frame as the title's own upscaler (the frame is the CPU's). Other reports find 4.1.2 slower than 3.1 on these cards; 3.1 against it was not measured here."
    FrameGen    = "AMD frame generation (3.x) between the title's frames (HLE_FIDELITYFX_FRAMEGEN): more frames shown, not more of the title's, and a frame more of latency. Needs FSR. AMD asks for about 60 frames a second of the title's own; below that, moving things smear. Never together with AFMF in AMD Software. Measured in the title (FSR performance, frame generation 3.1.6, on and off in turns in one run): about 40 frames shown a second against 20, the title's own frames the same (47-48 ms). The window's caption then shows the frames shown, real and generated."
    RayTracing  = "The title's own ray-traced indirect light (HLE_BVH_BUILDER): lit interiors, about a third slower (some 40 ms more of the card a frame in an interior, measured on an older line; not on this one). Off, an estimate of the indirect light stands in (HLE_AMBIENT)."
    Translate   = "The title's shaders are translated again when their cache key changed (a new translator, other settings, another card: a few minutes, a run's log 209 s), or at every start (-Warm always)."
    SkipMovies  = 'Skips the opening movies (-SkipMovies): the logos and intros, or also the looping menu backgrounds, which then stay dark.'
    PcControls  = 'Full mouse and keyboard play (HLE_PC_CONTROLS; README.md, PC controls, lists the keys). Off, the keyboard drives a stand-in pad.'
    LogFile     = "The start's output kept in $logs too, a file a start."
    More        = 'Any other setting, NAME=value;NAME=value (play.ps1 -More), over the ones the pages make.'
}

# What this PC is, asked once: the cards, the processor, the RAM, the screen's size and the preset
# scripts\setup.ps1 would pick.
function Get-PcInfo {
    if ($script:pcInfo) { return $script:pcInfo }
    $info = @{ Cards = @(); Cpu = ''; Threads = [Environment]::ProcessorCount; RamGB = 0; Screen = ''; Preset = 'Tuned' }
    try {
        $video = @(Get-CimInstance Win32_VideoController -ErrorAction Stop)
        $info.Cards = @($video | ForEach-Object { $_.Name } | Where-Object { $_ })
        $shown = @($video | Where-Object { $_.CurrentHorizontalResolution -gt 0 })
        if ($shown.Count) { $info.Screen = '{0}x{1}' -f $shown[0].CurrentHorizontalResolution, $shown[0].CurrentVerticalResolution }
        $info.Cpu = ((Get-CimInstance Win32_Processor -ErrorAction Stop | Select-Object -First 1).Name -replace '\s+', ' ').Trim()
        $info.RamGB = [int][math]::Round((Get-CimInstance Win32_ComputerSystem -ErrorAction Stop).TotalPhysicalMemory / 1GB)
    } catch { }
    if (@($info.Cards | Where-Object { $_ -match 'RX 7900 XTX' }).Count -and $info.RamGB -ge 32 -and $info.Threads -ge 24) { $info.Preset = 'RX7900XTX' }
    $script:pcInfo = $info
    $info
}

# The largest of the title's sizes that fits this screen.
function Get-ScreenMode {
    if ((Get-PcInfo).Screen -notmatch '^(\d+)x(\d+)$') { return 'title' }
    $w = [int]$Matches[1]
    $h = [int]$Matches[2]
    foreach ($m in '3840x2160', '2560x1440', '1920x1080', '1664x936', '1280x720') {
        $size = $m -split 'x'
        if ([int]$size[0] -le $w -and [int]$size[1] -le $h) { return $m }
    }
    '1280x720'
}

# hle.toml as the program would read it: the one picked, HLE_CONFIG, or this folder's ('' if none).
function Get-ConfigPath($S) {
    foreach ($p in @($S.Config, $env:HLE_CONFIG, (Join-Path $repo 'hle.toml'))) {
        if ($p -and (Test-Path -LiteralPath $p -PathType Leaf)) { return $p }
    }
    ''
}

function Get-ConfigValue([string]$Path, [string]$Key) {
    if (-not $Path) { return '' }
    $m = [regex]::Match([IO.File]::ReadAllText($Path), "(?m)^\s*$Key\s*=\s*(?:'([^']*)'|`"((?:[^`"\\]|\\.)*)`")")
    if (-not $m.Success) { return '' }
    if ($m.Groups[1].Success) { $m.Groups[1].Value } else { $m.Groups[2].Value -replace '\\(.)', '$1' }
}

# Your copy's executable: the one picked, or the biggest in the game folder (a title's own
# executable is far larger than the tools beside it). @{ Path; From }.
function Resolve-Exe($S) {
    if ($S.Exe) { return @{ Path = $S.Exe; From = 'picked' } }
    $dir = $env:HLE_GAME_DIR
    $from = 'HLE_GAME_DIR'
    if (-not $dir) { $dir = Get-ConfigValue (Get-ConfigPath $S) 'game_dir'; $from = 'game_dir of hle.toml' }
    if (-not $dir -or -not (Test-Path -LiteralPath $dir -PathType Container)) { return @{ Path = ''; From = '' } }
    $found = @(Get-ChildItem -LiteralPath $dir -Filter *.exe -File -ErrorAction SilentlyContinue | Sort-Object Length -Descending)
    if ($found.Count) { @{ Path = $found[0].FullName; From = $from } } else { @{ Path = ''; From = '' } }
}

# AMD's DLLs: the folder picked, or where the program finds them itself (HLE_FIDELITYFX_DIR,
# fidelityfx_dir in hle.toml), or a folder of them next to this repository's folder or in
# %LOCALAPPDATA%\hle\fidelityfx (looked for once). @{ Path; From }.
function Find-FidelityFX($S) {
    if ($S.FidelityFX) { return @{ Path = $S.FidelityFX; From = 'picked' } }
    if ($env:HLE_FIDELITYFX_DIR) { return @{ Path = $env:HLE_FIDELITYFX_DIR; From = 'HLE_FIDELITYFX_DIR' } }
    $dir = Get-ConfigValue (Get-ConfigPath $S) 'fidelityfx_dir'
    if ($dir) { return @{ Path = $dir; From = 'hle.toml' } }
    if ($null -eq $script:ffxFound) {
        $script:ffxFound = ''
        $places = @(Join-Path $kept 'fidelityfx') + @(Get-ChildItem -LiteralPath (Split-Path $repo -Parent) -Directory -ErrorAction SilentlyContinue |
                Sort-Object Name -Descending | ForEach-Object { $_.FullName })
        foreach ($p in $places) {
            if (Test-Path -LiteralPath (Join-Path $p 'amd_fidelityfx_upscaler_dx12.dll')) { $script:ffxFound = $p; break }
        }
    }
    if ($script:ffxFound) { @{ Path = $script:ffxFound; From = 'found next to the repository' } } else { @{ Path = ''; From = '' } }
}

function Resolve-Build($S) {
    if ($S.Build -ne 'auto') { return $S.Build }
    if (-not (Test-Path (Join-Path $repo 'target\diag\hle.exe')) -and (Test-Path (Join-Path $repo 'target\release\hle.exe'))) { 'release' } else { 'diag' }
}

function Resolve-Preset($S) {
    if ($S.Preset -ne 'auto') { return $S.Preset }
    (Get-PcInfo).Preset
}

function Get-Default {
    $s = [ordered]@{}
    foreach ($k in $options.Keys) { $s[$k] = $options[$k][0][0] }
    $s.WarmPreset = @($warmPresets.Keys)[0]
    foreach ($k in $texts) { $s[$k] = '' }
    $s
}

# The kept choices over the defaults; a value the window does not offer is left at its default.
function Read-Choices([string]$Path) {
    $s = Get-Default
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $s }
    foreach ($line in [IO.File]::ReadAllLines($Path)) {
        if ($line -notmatch '^\s*([A-Za-z]+)\s*=(.*)$') { continue }
        $k = $Matches[1]
        $v = $Matches[2].Trim()
        if (-not $s.Contains($k)) { continue }
        if ($options.Contains($k) -and @($options[$k] | ForEach-Object { $_[0] }) -notcontains $v) { continue }
        if ($k -eq 'WarmPreset' -and $renamedPresets.ContainsKey($v)) { $v = $renamedPresets[$v] }
        if ($k -eq 'WarmPreset' -and -not $warmPresets.Contains($v)) { continue }
        $s[$k] = $v
    }
    $s
}

# Written whole (a new file renamed over the old one).
function Save-Choices($S, [string]$Path) {
    $dir = Split-Path $Path -Parent
    if ($dir) { New-Item -ItemType Directory -Force $dir | Out-Null }
    $lines = @("# The start window's choices (scripts\launcher.ps1), one NAME=value a line; an empty path is found by itself.")
    foreach ($k in $S.Keys) { $lines += "$k=$($S[$k] -replace '[\r\n]', ' ')" }
    [IO.File]::WriteAllText("$Path.new", ($lines -join "`r`n") + "`r`n", (New-Object Text.UTF8Encoding $false))
    Move-Item -LiteralPath "$Path.new" -Destination $Path -Force
}

# The switches of scripts\play.ps1 for these choices, with what is found by itself filled in;
# -CachesOnly: -Warm only.
function Get-PlayArgs($S, [bool]$CachesOnly) {
    $exe = (Resolve-Exe $S).Path
    $a = [ordered]@{ Exe = $(if ($exe) { $exe } else { '(none)' }); Build = (Resolve-Build $S) }
    switch (Resolve-Preset $S) {
        'RX7900XTX' { $a.RX7900XTX = $true }
        'Tuned' { $a.Tuned = $true }
        'Safe' { $a.Safe = $true }
    }
    # The full-size console model is play.ps1's own: only the smaller one is named.
    $smaller = $S.Console -eq 'series-s'
    if ($smaller) { $a.Console = 'series-s' }
    if ($S.RayTracing -eq 'on') { $a.RayTracing = $true }
    if ($S.Window -eq 'window') { $a.Windowed = $true }
    if ($S.Fps -ne 'preset') { $a.Fps = $S.Fps }
    if ($S.SkipMovies -ne 'off') { $a.SkipMovies = $S.SkipMovies }
    if ($S.Fsr -ne 'off') {
        $a.Fsr = $S.Fsr
        if ($S.FsrVersion -ne 'dll') { $a.FsrVersion = $S.FsrVersion }
    }
    # Frame generation and AMD's DLLs with FSR; on the smaller console model with FSR off too: the
    # title upscales with FidelityFX there, and play.ps1 brings FSR quality with frame generation.
    if ($S.Fsr -ne 'off' -or $smaller) {
        if ($S.FrameGen -eq 'on') { $a.FrameGen = $true }
        # The program reads HLE_FIDELITYFX_DIR and hle.toml itself; a folder picked or found here is named.
        $ffx = Find-FidelityFX $S
        if ($ffx.From -eq 'picked' -or $ffx.From -like 'found*') { $a.FidelityFX = $ffx.Path }
    }
    # The preset's caches made ahead (None, and only the caches asked for: Base's).
    $warm = $warmPresets[$S.WarmPreset]
    if ($CachesOnly -and $S.WarmPreset -eq 'off') { $warm = $warmPresets['base'] }
    $a.Warm = $(if ($CachesOnly) { 'only' } elseif ($S.WarmPreset -eq 'off') { 'off' } elseif ($S.Translate -eq 'always') { 'always' } else { 'auto' })
    if ($a.Warm -ne 'off') {
        $a.WarmMinutes = [int]$warm.Minutes
        if ($warm.Near -gt 0) { $a.WarmNear = [int]$warm.Near }
    }
    $more = @{}
    $output = $(if ($S.Output -eq 'screen') { Get-ScreenMode } else { $S.Output })
    # The smaller console model's own picture is 1920x1080; above it, its scene passes the 720p its
    # memory budgets are made for, and play.ps1 does not start it. The screen's size is at most
    # 1920x1080 there.
    if ($smaller -and $S.Output -eq 'screen' -and @('3840x2160', '2560x1440') -contains $output) { $output = '1920x1080' }
    if ($output -ne 'title' -and $output -ne '3840x2160') { $more.HLE_OUTPUT = $output }
    if ($S.RenderScale -ne 'title') { $more.HLE_RENDER_SCALE = $S.RenderScale }
    if ($S.PcControls -eq 'on') { $more.HLE_PC_CONTROLS = '1' }
    if ($S.Panel -eq 'on') { $more.HLE_PANEL = '1' }
    foreach ($pair in ($S.More -split ';' | Where-Object { $_.Trim() })) {
        $k, $v = $pair -split '=', 2
        if ($null -ne $v -and $k.Trim()) { $more[$k.Trim()] = $v.Trim().Trim("'", '"') }
    }
    if ($more.Count) { $a.More = $more }
    $a
}

function Format-PlayArgs($A) {
    $parts = foreach ($k in $A.Keys) {
        $v = $A[$k]
        if ($v -is [bool]) { "-$k" }
        elseif ($v -is [hashtable]) { "-More `"$(@($v.Keys | Sort-Object | ForEach-Object { "$_=$($v[$_])" }) -join ';')`"" }
        elseif ("$v" -match '[\s;]') { "-$k `"$v`"" }
        else { "-$k $v" }
    }
    'scripts\play.ps1 ' + ($parts -join ' ')
}

# ---------------------------------------------------------------------------
# What is picked or found, checked to be what it should: @{ Level = 'ok' | 'warn' | 'bad'; Text }.
# 'bad' keeps the start from being made.
function New-Check([string]$Level, [string]$Text) { @{ Level = $Level; Text = $Text } }

# Whether $Path lies in the folder $Root.
function Test-Inside([string]$Path, [string]$Root) {
    try {
        $p = [IO.Path]::GetFullPath($Path).TrimEnd('\') + '\'
        $r = [IO.Path]::GetFullPath($Root).TrimEnd('\') + '\'
        $p.StartsWith($r, [StringComparison]::OrdinalIgnoreCase)
    } catch { $false }
}

# A PE image's machine and the DLLs it imports, from its headers and import table only (not the
# whole file); $null if it is not a PE image.
function Read-PeImports([string]$Path) {
    $fs = $null
    try {
        $fs = [IO.File]::OpenRead($Path)
        $r = New-Object IO.BinaryReader($fs)
        if ($r.ReadUInt16() -ne 0x5A4D) { return $null }
        $null = $fs.Seek(0x3C, 'Begin')
        $pe = $r.ReadInt32()
        $null = $fs.Seek($pe, 'Begin')
        if ($r.ReadUInt32() -ne 0x4550) { return $null }
        $machine = $r.ReadUInt16()
        $count = $r.ReadUInt16()
        $null = $fs.Seek($pe + 20, 'Begin')
        $optional = $r.ReadUInt16()
        $null = $fs.Seek($pe + 24, 'Begin')
        $magic = $r.ReadUInt16()
        # The import table's entry among the data directories (PE32+ or PE32).
        $null = $fs.Seek($pe + 24 + $(if ($magic -eq 0x20b) { 112 } else { 96 }) + 8, 'Begin')
        $imports = $r.ReadUInt32()
        $sections = @()
        $null = $fs.Seek($pe + 24 + $optional, 'Begin')
        for ($i = 0; $i -lt $count; $i++) {
            $null = $r.ReadBytes(8)
            $size = $r.ReadUInt32(); $va = $r.ReadUInt32(); $rawSize = $r.ReadUInt32(); $raw = $r.ReadUInt32()
            $null = $r.ReadBytes(16)
            $sections += , @($va, [math]::Max($size, $rawSize), $raw)
        }
        $toFile = { param($rva) foreach ($x in $sections) { if ($rva -ge $x[0] -and $rva -lt $x[0] + $x[1]) { return $rva - $x[0] + $x[2] } }; -1 }
        $dlls = @()
        $at = & $toFile $imports
        if ($imports -and $at -ge 0) {
            # One 20-byte descriptor a DLL, its name's address at +12; a zero one ends them.
            for ($n = 0; $n -lt 4096; $n++) {
                $null = $fs.Seek($at + 20 * $n + 12, 'Begin')
                $name = $r.ReadUInt32()
                if (-not $name) { break }
                $o = & $toFile $name
                if ($o -lt 0) { break }
                $null = $fs.Seek($o, 'Begin')
                $bytes = New-Object Collections.Generic.List[byte]
                while ($bytes.Count -lt 260) { $b = $r.ReadByte(); if ($b -eq 0) { break }; $bytes.Add($b) }
                $dlls += [Text.Encoding]::ASCII.GetString($bytes.ToArray())
            }
        }
        @{ Machine = $machine; Dlls = $dlls }
    } catch { $null } finally { if ($fs) { $fs.Dispose() } }
}

# The imports this PC has not: neither in System32, nor an API set, nor beside the executable. A
# console title imports such DLLs (its platform's own, which the translator serves); a PC program
# does not.
function Get-ForeignImports([string]$Path, [string[]]$Dlls) {
    $system = [Environment]::SystemDirectory
    $beside = Split-Path $Path -Parent
    @($Dlls | Where-Object {
            $_ -notmatch '^(api|ext)-ms-' -and -not (Test-Path -LiteralPath (Join-Path $system $_)) -and
            -not (Test-Path -LiteralPath (Join-Path $beside $_))
        } | Sort-Object -Unique)
}

# Your copy's executable: a 64-bit x86 program, not the translator; the one the title's manifest
# beside it names, when there is one (MicrosoftGame.config); without one, a program whose imports
# are a console title's, the biggest beside it.
function Test-TitleExe([string]$Path, [string]$GameDir) {
    if (-not $Path) { return New-Check 'bad' "Not found: pick your own copy's executable (Paths)." }
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return New-Check 'bad' "No file $Path." }
    if ((Split-Path $Path -Leaf) -ieq 'hle.exe') { return New-Check 'bad' 'That is the translator itself: pick your own copy of the title.' }
    $pe = Read-PeImports $Path
    if (-not $pe) { return New-Check 'bad' 'Not a Windows program (no PE image).' }
    if ($pe.Machine -ne 0x8664) { return New-Check 'bad' 'Not a 64-bit x86 program: not the title.' }
    $dir = Split-Path $Path -Parent
    $name = Split-Path $Path -Leaf
    $manifest = Join-Path $dir 'MicrosoftGame.config'
    $named = @()
    if (Test-Path -LiteralPath $manifest -PathType Leaf) {
        $named = @([regex]::Matches([IO.File]::ReadAllText($manifest), '<Executable\b[^>]*?\bName="([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
    }
    if ($named.Count) {
        if ($named -notcontains $name) { return New-Check 'bad' "The title's manifest beside it names $($named -join ', '): pick that one." }
        $text = "The title's executable, as its manifest names it"
    } else {
        $foreign = @(Get-ForeignImports $Path $pe.Dlls)
        if (-not $foreign.Count) { return New-Check 'warn' "No manifest beside it, and none of its $($pe.Dlls.Count) imports is a console title's: is it the title?" }
        $text = "No manifest beside it; its imports are a console title's ($($foreign.Count) DLLs this PC has not, such as $(($foreign | Select-Object -First 2) -join ', '))"
        $length = (Get-Item -LiteralPath $Path).Length
        $bigger = @(Get-ChildItem -LiteralPath $dir -Filter *.exe -File -ErrorAction SilentlyContinue | Where-Object { $_.Length -gt $length })
        if ($bigger.Count) { return New-Check 'warn' "$text; but $($bigger[0].Name) beside it is bigger, and the title's is the biggest as a rule." }
    }
    if ($GameDir -and -not (Test-Inside $Path $GameDir)) { return New-Check 'warn' "$text; but it is not in game_dir of hle.toml ($GameDir)." }
    New-Check 'ok' "$text."
}

# hle.toml: a [paths] table with an existing game_dir, and no path inside the repository (the
# program refuses those).
function Test-Config([string]$Path) {
    if (-not $Path) { return New-Check 'warn' 'None: the program keeps its caches and saves in %LOCALAPPDATA%\hle; your copy is then to be picked.' }
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return New-Check 'bad' "No file $Path." }
    if ([IO.File]::ReadAllText($Path) -notmatch '(?m)^\s*\[paths\]\s*$') { return New-Check 'bad' 'No [paths] table in it: not an hle.toml (hle.example.toml shows one).' }
    $game = Get-ConfigValue $Path 'game_dir'
    if (-not $game) { return New-Check 'bad' 'No game_dir in it (the folder of your own copy).' }
    if (-not (Test-Path -LiteralPath $game -PathType Container)) { return New-Check 'bad' "Its game_dir $game does not exist." }
    foreach ($k in 'game_dir', 'cache_dir', 'data_dir', 'fidelityfx_dir') {
        $v = Get-ConfigValue $Path $k
        if ($v -and (Test-Inside $v $repo)) { return New-Check 'bad' "Its $k is inside the repository: the program refuses that." }
    }
    $set = @('cache_dir', 'data_dir' | Where-Object { Get-ConfigValue $Path $_ })
    New-Check 'ok' "Valid: game_dir $game$(if ($set.Count -lt 2) { '; caches or saves in %LOCALAPPDATA%\hle' })."
}

# AMD's DLLs: the upscaler's there, and every DLL in the folder signed by AMD (the program refuses
# the folder otherwise); the signatures looked at once a folder and its files' times.
$signatures = @{}
function Test-FidelityFX([string]$Path) {
    if (-not $Path) { return New-Check 'warn' 'Not found: only FSR and frame generation need them (README.md, AMD FidelityFX).' }
    if (-not (Test-Path -LiteralPath $Path -PathType Container)) { return New-Check 'bad' "No folder $Path." }
    if (-not (Test-Path -LiteralPath (Join-Path $Path 'amd_fidelityfx_upscaler_dx12.dll'))) { return New-Check 'bad' "No amd_fidelityfx_upscaler_dx12.dll in it: not AMD's FidelityFX DLLs for PC." }
    $dlls = @(Get-ChildItem -LiteralPath $Path -Filter *.dll -File -ErrorAction SilentlyContinue)
    $key = $Path + '|' + (($dlls | ForEach-Object { "$($_.Name):$($_.LastWriteTimeUtc.Ticks)" }) -join ',')
    if (-not $script:signatures.ContainsKey($key)) {
        $script:signatures[$key] = @($dlls | Where-Object {
                $sig = Get-AuthenticodeSignature -LiteralPath $_.FullName
                $sig.Status -ne 'Valid' -or -not $sig.SignerCertificate -or $sig.SignerCertificate.Subject -notmatch 'Advanced Micro Devices'
            } | ForEach-Object { $_.Name })
    }
    $unsigned = @($script:signatures[$key])
    if ($unsigned.Count) { return New-Check 'bad' "Not signed by AMD: $($unsigned -join ', '); the program refuses the folder." }
    $generation = Test-Path -LiteralPath (Join-Path $Path 'amd_fidelityfx_framegeneration_dx12.dll')
    New-Check $(if ($generation) { 'ok' } else { 'warn' }) "$($dlls.Count) DLLs, all signed by AMD$(if (-not $generation) { '; no frame generation one among them' })."
}

# What keeps the smaller console model from starting, as scripts\play.ps1 checks it: $null, or
# @{ Wait = what Start waits for; Hint = the same, short }. AMD's DLLs, signed by AMD and in a
# folder outside any copy of the repository (the title upscales with FidelityFX there); no FSR
# native and no output above 1920x1080 (its scene would pass the 720p its memory budgets are made
# for). Nothing on the full-size model.
function Get-SmallerStop($S) {
    if ($S.Console -ne 'series-s') { return $null }
    $ffx = (Find-FidelityFX $S).Path
    if (-not $ffx) {
        return @{ Hint = "Start waits for AMD's DLLs (Paths)."; Wait = "AMD's DLLs, which the smaller console model needs (Paths)" }
    }
    $check = Test-FidelityFX $ffx
    if ($check.Level -eq 'bad') {
        return @{ Hint = "AMD's DLLs refused: see Paths."; Wait = "AMD's DLLs, which the smaller console model needs ($($check.Text))" }
    }
    for ($at = [IO.Path]::GetFullPath($ffx); $at; $at = Split-Path $at -Parent) {
        if (Test-Path -LiteralPath (Join-Path $at '.hle-root') -PathType Leaf) {
            return @{ Hint = "AMD's DLLs inside the repository."; Wait = "AMD's DLLs outside the repository ($ffx is in $at; the program refuses that)" }
        }
    }
    $more = (Get-PlayArgs $S $false).More
    if ($S.Fsr -eq 'native' -or ($more -and $more.HLE_FSR -eq 'native')) {
        return @{ Hint = 'Start waits: not with FSR native.'
            Wait = "an upscaling other than FSR native, which would make the smaller console model's scene 1080p, past its memory budgets"
        }
    }
    $size = $(if ($more) { $more.HLE_OUTPUT })
    if ($size -match '^\s*(\d+)\s*[xX]\s*(\d+)\s*$' -and ([int]$Matches[1] -gt 1920 -or [int]$Matches[2] -gt 1080)) {
        return @{ Hint = 'Start waits: at most 1920x1080.'
            Wait = "a resolution of at most 1920x1080 (not $size): above it the smaller console model's scene passes 720p, past its memory budgets"
        }
    }
    $null
}

# What would keep a choice from doing what it says, said before the start.
function Get-Warnings($S) {
    $w = @()
    $config = Get-ConfigPath $S
    $exe = Test-TitleExe (Resolve-Exe $S).Path (Get-ConfigValue $config 'game_dir')
    if ($exe.Level -ne 'ok') { $w += "Your copy: $($exe.Text)" }
    $settings = Test-Config $(if ($S.Config) { $S.Config } else { $config })
    if ($settings.Level -eq 'bad') { $w += "Settings file: $($settings.Text)" }
    $build = Resolve-Build $S
    if (-not (Test-Path (Join-Path $repo "target\$build\hle.exe"))) { $w += "No target\$build\hle.exe yet: build it first (start.cmd once, or README.md)." }
    $smaller = $S.Console -eq 'series-s'
    $stop = Get-SmallerStop $S
    if ($stop) { $w += "Smaller console model: Start waits for $($stop.Wait)." }
    if ($S.Fsr -ne 'off' -or $smaller) {
        $ffxPath = (Find-FidelityFX $S).Path
        $ffx = Test-FidelityFX $ffxPath
        # On the smaller model a folder missing or refused is what Start waits for, said above.
        if ($ffx.Level -ne 'ok' -and -not ($smaller -and ($ffx.Level -eq 'bad' -or -not $ffxPath))) { $w += "AMD's DLLs: $($ffx.Text)" }
    }
    if ($smaller -and $S.RenderScale -ne 'title') { $w += 'Render scale: it does nothing on the smaller console model, and play.ps1 leaves it out.' }
    if ($S.FrameGen -eq 'on') {
        if ($S.Fsr -eq 'off' -and -not $smaller) { $w += 'Frame generation needs FSR: without it, it stays off.' }
        else { $w += 'Frame generation: never together with AFMF in AMD Software.' }
        if ($smaller -and $S.Fsr -eq 'off') { $w += 'Frame generation on the smaller console model brings FSR quality, the scale the title has there anyway.' }
        if ($smaller) { $w += 'Frame generation on the smaller console model: subtitles were seen broken in one run.' }
    }
    if ($S.RayTracing -eq 'on') { $w += 'Ray tracing: about a third slower.' }
    if ($warmPresets[$S.WarmPreset].Mark -eq 'experimental') { $w += "$($warmPresets[$S.WarmPreset].Name) is experimental: the near pipelines are being measured." }
    if ($S.Panel -eq 'on' -and $build -ne 'diag') { $w += 'The numbers panel is in the diag build only.' }
    $w
}

# The start itself, in this window: play.ps1 with the choices, its output here and, with
# "Log file" on, in a file too. The exit code: 0, or 1 if nothing was started.
function Invoke-Start($S, [bool]$CachesOnly) {
    $a = Get-PlayArgs $S $CachesOnly
    if ($State) { $a.AheadState = $State; $a.NoAheadWindow = $true }
    $line = Format-PlayArgs $a
    try { $Host.UI.RawUI.WindowTitle = $(if ($CachesOnly) { 'hle-d3d12-amd: shaders and pipelines made ahead' } else { 'hle-d3d12-amd' }) } catch { }
    # The output file first (-Log: the one the window shows; else, with "Log file" on, one in
    # the logs folder), so that what keeps a start from being made is in it too.
    $writer = $null
    $file = $(if ($Log) { $Log } elseif ($S.LogFile -eq 'on') {
            Join-Path $logs ('run-{0}{1}.log' -f (Get-Date -Format 'yyyyMMdd-HHmmss'), $(if ($CachesOnly) { '-caches' } else { '' }))
        } else { '' })
    if ($file) {
        New-Item -ItemType Directory -Force (Split-Path $file -Parent) | Out-Null
        $writer = New-Object IO.StreamWriter($file, $false, (New-Object Text.UTF8Encoding $false))
        $writer.AutoFlush = $true
    }
    $say = {
        param([string]$Text, [string]$Color = 'Gray')
        Write-Host $Text -ForegroundColor $Color
        if ($writer) { $writer.WriteLine($Text) }
    }
    & $say $line
    foreach ($w in @(Get-Warnings $S)) { & $say "  $w" 'Yellow' }
    $refused = ''
    if (Get-Process -Name hle -ErrorAction SilentlyContinue) { $refused = 'hle.exe is running already: one start at a time. Nothing started.' }
    $check = Test-TitleExe $a.Exe (Get-ConfigValue (Get-ConfigPath $S) 'game_dir')
    if (-not $refused -and $check.Level -eq 'bad') { $refused = "Your copy: $($check.Text) Nothing started." }
    if ($refused) {
        & $say $refused 'Red'
        if ($writer) { $writer.Close() }
        return 1
    }
    if ($file -and -not $Log) { & $say "The output is kept in $file too." }
    if ($S.Config) { $env:HLE_CONFIG = $S.Config }
    # Borderless or a window, when chosen, holds over HLE_FULLSCREEN in this PC's environment, for
    # this start only; this PC's setting leaves it to play.ps1.
    if ($S.Window -ne 'pc') { $env:HLE_FULLSCREEN = $(if ($S.Window -eq 'window') { '0' } else { '1' }) }
    $began = Get-Date
    $ErrorActionPreference = 'Continue'
    try {
        & $play @a *>&1 | ForEach-Object {
            $text = "$_"
            if ($writer) { $writer.WriteLine($text) }
            $text
        } | Out-Host
    } finally {
        $code = $(if ($null -ne $LASTEXITCODE) { ", the last program's exit code $LASTEXITCODE" } else { '' })
        & $say ''
        & $say ('Ended after {0:hh\:mm\:ss}{1}.' -f ((Get-Date) - $began), $code)
        if ($file -and -not $Log) { Write-Host "Its output: $file" }
        if ($writer) { $writer.Close() }
    }
    0
}

$s = Read-Choices $Settings
# What scripts\setup.ps1 was given wins over what was kept (and is kept from then on).
if ($Preset -and @($options.Preset | ForEach-Object { $_[0] }) -contains $Preset) { $s.Preset = $Preset }
if ($Build -and @($options.Build | ForEach-Object { $_[0] }) -contains $Build) { $s.Build = $Build }
if ($PrintArgs) {
    Format-PlayArgs (Get-PlayArgs $s $WarmOnly.IsPresent)
    exit 0
}
if ($ListSettings) {
    $a = Get-PlayArgs $s $false
    $a.List = $true
    & $play @a *>&1 | ForEach-Object { "$_" }
    exit 0
}
if ($Plan) {
    # The count of what is missing (play.ps1 -WarmPlan): nothing is made, the title does not start.
    $a = Get-PlayArgs $s $false
    $a.WarmPlan = $true
    $a.NoAheadWindow = $true
    $lines = @(& $play @a *>&1 | ForEach-Object { "$_" })
    if ($Log) { [IO.File]::WriteAllLines($Log, [string[]]$lines, (New-Object Text.UTF8Encoding $false)) } else { $lines }
    exit 0
}
if ($Run) {
    $code = @(Invoke-Start $s $WarmOnly.IsPresent)[-1]
    if ($Pause) { $null = Read-Host 'Press Enter to close this window' }
    exit $code
}

# What play.ps1 -WarmPlan says is missing, from its one line: 'play.ps1 ahead plan: off', or
# 'play.ps1 ahead plan: shaders=ready|todo drawn=L/T heavy=L/T near=L/T lost=yes|no estimate_s=N'
# (L missing of T). $null if the line is not there. Ready: nothing at all is missing.
function ConvertFrom-Plan([string[]]$Lines) {
    $line = @($Lines | Where-Object { $_ -match '^play\.ps1 ahead plan: ' } | Select-Object -Last 1)
    if (-not $line.Count) { return $null }
    $rest = ($line[0] -replace '^play\.ps1 ahead plan: ', '').Trim()
    if ($rest -eq 'off') { return @{ Off = $true; Ready = $false } }
    $p = @{ Off = $false; Shaders = ''; Lost = $false; Estimate = -1; Parts = [ordered]@{} }
    foreach ($pair in ($rest -split '\s+')) {
        $k, $v = $pair -split '=', 2
        if ($k -eq 'shaders') { $p.Shaders = $v }
        elseif ($k -eq 'lost') { $p.Lost = $v -eq 'yes' }
        elseif ($k -eq 'estimate_s' -and $v -match '^\d+$') { $p.Estimate = [int]$v }
        elseif ($v -match '^(\d+)/(\d+)$') { $p.Parts[$k] = @([int]$Matches[1], [int]$Matches[2]) }
    }
    $missing = @($p.Parts.Keys | Where-Object { $p.Parts[$_][0] -gt 0 })
    $p.Ready = $p.Shaders -eq 'ready' -and -not $p.Lost -and -not $missing.Count
    $p
}

# What the window says of a plan: a short line, a longer one, the colour.
function Format-Plan($P) {
    if ($null -eq $P) { return @{ Short = ''; Long = ''; Level = '' } }
    if ($P.Off) { return @{ Short = 'Off: nothing made ahead.'; Long = 'The preset is Off: nothing is made ahead of the start.'; Level = 'warn' } }
    $all = @($P.Parts.Keys | ForEach-Object { [string]::Format($en, '{0} {1:N0}/{2:N0}', $_, $P.Parts[$_][0], $P.Parts[$_][1]) }) -join ', '
    if ($P.Ready) { return @{ Short = 'All ready: nothing missing.'; Long = "All ready, nothing is missing: shaders ready; missing of all, $all."; Level = 'ok' } }
    $what = @($P.Parts.Keys | Where-Object { $P.Parts[$_][0] -gt 0 } | ForEach-Object { [string]::Format($en, '{0:N0} {1}', $P.Parts[$_][0], $_) })
    if ($P.Shaders -ne 'ready') { $what = @('shaders') + $what }
    $time = $(if ($P.Estimate -ge 0) { "about $(Format-Seconds $P.Estimate)" } else { 'time not known' })
    $lost = $(if ($P.Lost) { " The driver's cache was emptied: what it lost is made again." } else { '' })
    @{ Short = "Missing $($what -join ', '); $time."; Long = "Missing: $($what -join ', ') ($time, estimated).$lost Update preload makes only those. Missing of all: $all."; Level = 'warn' }
}

# ---------------------------------------------------------------------------
# The window: dark, four pages chosen by the tabs at its top.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$c = @{
    Back = [Drawing.Color]::FromArgb(24, 25, 29); Card = [Drawing.Color]::FromArgb(34, 36, 42); Input = [Drawing.Color]::FromArgb(46, 48, 56)
    Line = [Drawing.Color]::FromArgb(64, 67, 78); Text = [Drawing.Color]::FromArgb(232, 233, 237); Muted = [Drawing.Color]::FromArgb(150, 154, 166)
    Accent = [Drawing.Color]::FromArgb(99, 102, 241); AccentHover = [Drawing.Color]::FromArgb(124, 127, 250); Pick = [Drawing.Color]::FromArgb(66, 68, 140)
    Good = [Drawing.Color]::FromArgb(110, 205, 140); Warn = [Drawing.Color]::FromArgb(242, 184, 75); Bad = [Drawing.Color]::FromArgb(240, 110, 110)
    Dim = [Drawing.Color]::FromArgb(98, 101, 112)
}
$fonts = @{
    Body = [Drawing.Font]::new('Segoe UI', 9); Small = [Drawing.Font]::new('Segoe UI', 8.25); Head = [Drawing.Font]::new('Segoe UI Semibold', 10.5)
    Title = [Drawing.Font]::new('Segoe UI Semibold', 15); Tab = [Drawing.Font]::new('Segoe UI Semibold', 10); Mono = [Drawing.Font]::new('Consolas', 8.5)
    Start = [Drawing.Font]::new('Segoe UI Semibold', 13)
}
$boxes = @{}
$hints = @{}
$facts = @{}
$warmTiles = [ordered]@{}
$pages = @()
$tabs = @()
$page = 0
$ready = $false
$started = $null
$startedAt = $null
$endedAt = $null
$exitCode = $null
# The bars of the run under way (Update-Progress).
$bar = @{}
# Its output as the Output page shows it (Update-Output): the file, how far it was read.
$out = @{}
# The paths found by itself as last shown, and whether a box is being filled with one.
$autoValues = @{}
$filling = $false
# Whether a path box holds one the user picked or typed (kept as it is), or the one found by itself.
$picked = @{}
# While a start of this window runs, what applies only at a start is locked (Set-Locked): the
# boxes, the arrows over them, Browse and Auto, the presets of what is made ahead.
$locked = $false
$arrows = @{}
$fixedFields = @{}
$pathButtons = New-Object Collections.ArrayList
# The choices the title takes while it runs, left open then: none yet (window and panel change in
# game by their keys, Alt+Enter or F11 and F3).
$liveKeys = @()
# Why Start cannot be pressed now ('' if it can).
$blocked = ''
# The count of what is missing (Start-Plan): its process and file; whether this play.ps1 has it.
$planState = @{}
$planSupported = [IO.File]::ReadAllText($play) -match '\[switch\]\$WarmPlan'
$shown = $false
# The phases the programs tell (apps\hle: the callers of progress.rs); another is shown by its name.
$knownPhases = @('start', 'driver', 'cached', 'none', 'translating', 'used', 'all', 'again', 'heavy', 'near')

$form = New-Object Windows.Forms.Form -Property @{
    Text = 'hle-d3d12-amd'; StartPosition = 'CenterScreen'; FormBorderStyle = 'FixedSingle'; MaximizeBox = $false
    ClientSize = [Drawing.Size]::new(900, 650); BackColor = $c.Back; ForeColor = $c.Text; Font = $fonts.Body
}
# A dark title bar where Windows offers one (10 from 2004, 11), and what shows the window when it was started hidden.
try {
    Add-Type -Namespace HleStart -Name Win -MemberDefinition ('[System.Runtime.InteropServices.DllImport("dwmapi.dll")] public static extern int DwmSetWindowAttribute(System.IntPtr hwnd, int attribute, ref int value, int size);' +
        '[System.Runtime.InteropServices.DllImport("uxtheme.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)] public static extern int SetWindowTheme(System.IntPtr hwnd, string app, string idList);' +
        '[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr hwnd, int show);' +
        '[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr hwnd);' +
        '[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsIconic(System.IntPtr hwnd);')
    $form.Add_HandleCreated({ $on = 1; [void][HleStart.Win]::DwmSetWindowAttribute($this.Handle, 20, [ref]$on, 4) })
} catch { }

# Tooltips in the same colours, wrapped at 420 pixels.
$tips = New-Object Windows.Forms.ToolTip -Property @{ OwnerDraw = $true; AutoPopDelay = 30000; InitialDelay = 400; ReshowDelay = 100 }
$tips.Add_Popup({
        $size = [Windows.Forms.TextRenderer]::MeasureText($tips.GetToolTip($_.AssociatedControl), $fonts.Body, [Drawing.Size]::new(420, 0), [Windows.Forms.TextFormatFlags]'WordBreak')
        $_.ToolTipSize = [Drawing.Size]::new($size.Width + 16, $size.Height + 12)
    })
$tips.Add_Draw({
        $_.Graphics.Clear($c.Input)
        $pen = New-Object Drawing.Pen($c.Line)
        $_.Graphics.DrawRectangle($pen, 0, 0, $_.Bounds.Width - 1, $_.Bounds.Height - 1)
        $pen.Dispose()
        $area = [Drawing.Rectangle]::new(8, 6, $_.Bounds.Width - 16, $_.Bounds.Height - 12)
        [Windows.Forms.TextRenderer]::DrawText($_.Graphics, $_.ToolTipText, $fonts.Body, $area, $c.Text, [Windows.Forms.TextFormatFlags]'WordBreak')
    })

# The boxes draw themselves dark; a choice that does nothing as things stand (its Tag says when)
# is drawn dim.
$drawItem = {
    $e = $_
    if ($e.Index -lt 0) { return }
    $edit = ($e.State -band [Windows.Forms.DrawItemState]::ComboBoxEdit) -ne 0
    $picked = ($e.State -band [Windows.Forms.DrawItemState]::Selected) -ne 0
    $off = ($e.State -band [Windows.Forms.DrawItemState]::Disabled) -ne 0
    $brush = New-Object Drawing.SolidBrush($(if ($off) { $c.Card } elseif ($picked -and -not $edit) { $c.Pick } else { $c.Input }))
    $e.Graphics.FillRectangle($brush, $e.Bounds)
    $brush.Dispose()
    $idle = $this.Tag -is [scriptblock] -and [bool](& $this.Tag)
    $area = [Drawing.Rectangle]::new($e.Bounds.X + 6, $e.Bounds.Y, $e.Bounds.Width - 8, $e.Bounds.Height)
    [Windows.Forms.TextRenderer]::DrawText($e.Graphics, [string]$this.Items[$e.Index], $this.Font, $area,
        $(if ($idle -or $off) { $c.Muted } else { $c.Text }), [Windows.Forms.TextFormatFlags]'VerticalCenter, Left, EndEllipsis')
}

function New-Label($Parent, [int]$X, [int]$Y, [int]$W, [int]$H, [string]$Text, $Color, $Font) {
    $l = New-Object Windows.Forms.Label -Property @{ Location = [Drawing.Point]::new($X, $Y); Size = [Drawing.Size]::new($W, $H); Text = $Text
        BackColor = $Parent.BackColor; ForeColor = $(if ($Color) { $Color } else { $c.Text }); Font = $(if ($Font) { $Font } else { $fonts.Body })
        AutoEllipsis = $true
    }
    $Parent.Controls.Add($l)
    $l
}

function New-Card($Parent, [int]$X, [int]$Y, [int]$W, [int]$H, [string]$Title) {
    $p = New-Object Windows.Forms.Panel -Property @{ Location = [Drawing.Point]::new($X, $Y); Size = [Drawing.Size]::new($W, $H); BackColor = $c.Card }
    $Parent.Controls.Add($p)
    $null = New-Label $p 16 12 ($W - 32) 22 $Title $c.Text $fonts.Head
    $p
}

function New-Button($Parent, [int]$X, [int]$Y, [int]$W, [int]$H, [string]$Text, [bool]$Primary = $false) {
    $b = New-Object Windows.Forms.Button -Property @{ Location = [Drawing.Point]::new($X, $Y); Size = [Drawing.Size]::new($W, $H); Text = $Text
        FlatStyle = 'Flat'; UseVisualStyleBackColor = $false; Cursor = [Windows.Forms.Cursors]::Hand
    }
    if ($Primary) {
        $b.BackColor = $c.Accent; $b.ForeColor = [Drawing.Color]::White; $b.Font = $fonts.Start
        $b.FlatAppearance.BorderSize = 0; $b.FlatAppearance.MouseOverBackColor = $c.AccentHover
        # Dim while it cannot be pressed: a flat button that is off keeps its colour otherwise.
        $b.Add_EnabledChanged({ $this.BackColor = $(if ($this.Enabled) { $c.Accent } else { $c.Line }) })
    } else {
        $b.BackColor = $c.Input; $b.ForeColor = $c.Text; $b.Font = $fonts.Body
        $b.FlatAppearance.BorderColor = $c.Line; $b.FlatAppearance.MouseOverBackColor = $c.Line
    }
    $Parent.Controls.Add($b)
    $b
}

function Set-Tip($Control, [string]$Key) {
    if ($help[$Key]) { $tips.SetToolTip($Control, $help[$Key]) }
}

# A choice in a card: its name, the box and, unless -NoHint, under it a short line of what it
# does (52 high with the line, 34 without).
function Add-Choice($Card, [int]$Y, [string]$Key, [string]$Text, [string]$Hint, [scriptblock]$Idle = $null, [switch]$NoHint) {
    $name = New-Label $Card 16 ($Y + 4) 136 20 $Text $c.Muted
    $box = New-Object Windows.Forms.ComboBox -Property @{ DropDownStyle = 'DropDownList'; FlatStyle = 'Flat'; DrawMode = 'OwnerDrawFixed'
        ItemHeight = 20; Location = [Drawing.Point]::new(156, $Y); Size = [Drawing.Size]::new($Card.Width - 172, 26)
        BackColor = $c.Input; ForeColor = $c.Text; Font = $fonts.Body; Tag = $Idle
    }
    foreach ($o in $options[$Key]) { [void]$box.Items.Add($o[1]) }
    $box.SelectedIndex = [math]::Max(0, [array]::IndexOf(@($options[$Key] | ForEach-Object { $_[0] }), [string]$s[$Key]))
    $box.Add_DrawItem($drawItem)
    $box.Add_SelectedIndexChanged({ Update-View })
    Set-Tip $box $Key
    Set-Tip $name $Key
    $Card.Controls.Add($box)
    $boxes[$Key] = $box
    # Windows draws the box's own arrow light: a dark one over it, which opens the list as well.
    $null = $box.Handle
    $arrow = New-Object Windows.Forms.Panel -Property @{ BackColor = $c.Input; Cursor = [Windows.Forms.Cursors]::Hand; Tag = $box
        Location = [Drawing.Point]::new($box.Right - 20, $Y + 1); Size = [Drawing.Size]::new(19, $box.Height - 2)
    }
    $arrow.Add_Paint({
            $_.Graphics.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
            $x = $this.Width / 2
            $y = $this.Height / 2
            $tip = [Drawing.PointF[]]@([Drawing.PointF]::new($x - 4, $y - 2), [Drawing.PointF]::new($x + 4, $y - 2), [Drawing.PointF]::new($x, $y + 3))
            $brush = New-Object Drawing.SolidBrush($(if ($this.Tag.Enabled) { $c.Muted } else { $c.Line }))
            $_.Graphics.FillPolygon($brush, $tip)
            $brush.Dispose()
        })
    $arrow.Add_Click({ if ($this.Tag.Enabled) { $this.Tag.Focus(); $this.Tag.DroppedDown = $true } })
    $Card.Controls.Add($arrow)
    $arrows[$Key] = $arrow
    $arrow.BringToFront()
    # While a start runs: the choice as a dim field in place of the box (a disabled box has light edges).
    $field = New-Object Windows.Forms.Panel -Property @{ BackColor = $c.Line; Location = $box.Location; Size = $box.Size; Visible = $false }
    $fieldText = New-Object Windows.Forms.Label -Property @{ BackColor = $c.Card; ForeColor = $c.Muted; Font = $fonts.Body; AutoEllipsis = $true
        Location = [Drawing.Point]::new(1, 1); Size = [Drawing.Size]::new($box.Width - 2, $box.Height - 2); TextAlign = 'MiddleLeft'
        Padding = [Windows.Forms.Padding]::new(5, 0, 0, 0)
    }
    $field.Controls.Add($fieldText)
    $Card.Controls.Add($field)
    $field.BringToFront()
    Set-Tip $fieldText $Key
    $fixedFields[$Key] = @{ Field = $field; Text = $fieldText }
    if (-not $NoHint) { $hints[$Key] = New-Label $Card 156 ($Y + 29) ($Card.Width - 172) 18 $Hint $c.Muted $fonts.Small }
}

# A path in a card: its name, the box, Browse and Auto, and under it what the check of the path
# found (64 high). The box shows the path found by itself, dim, until another is picked or typed;
# Auto puts the one found by itself back.
function Add-Path($Card, [int]$Y, [string]$Key, [string]$Text, [bool]$Folder, [string]$Title) {
    $name = New-Label $Card 16 ($Y + 4) 190 20 $Text $c.Muted
    $box = New-Object Windows.Forms.TextBox -Property @{ Text = [string]$s[$Key]; Location = [Drawing.Point]::new(210, $Y + 1)
        Size = [Drawing.Size]::new($Card.Width - 210 - 192, 24); BackColor = $c.Input; ForeColor = $c.Text; BorderStyle = 'FixedSingle'
    }
    $browse = New-Button $Card ($Card.Width - 176) $Y 80 26 'Browse'
    $auto = New-Button $Card ($Card.Width - 92) $Y 76 26 'Auto'
    [void]$pathButtons.Add($browse)
    [void]$pathButtons.Add($auto)
    $browse.Tag = @{ Box = $box; Folder = $Folder; Title = $Title; Key = $Key }
    $auto.Tag = @{ Box = $box; Key = $Key }
    $box.Tag = $Key
    $picked[$Key] = [bool]$s[$Key]
    $browse.Add_Click({
            $t = $this.Tag
            if ($t.Folder) {
                $d = New-Object Windows.Forms.FolderBrowserDialog -Property @{ Description = $t.Title }
                if ($t.Box.Text -and (Test-Path -LiteralPath $t.Box.Text)) { $d.SelectedPath = $t.Box.Text }
                if ($d.ShowDialog() -eq [Windows.Forms.DialogResult]::OK) { $picked[$t.Key] = $true; $t.Box.Text = $d.SelectedPath; Update-View }
            } else {
                $d = New-Object Windows.Forms.OpenFileDialog -Property @{ Filter = $t.Title; Title = 'Pick a file' }
                $dir = $(if ($t.Box.Text) { Split-Path $t.Box.Text -Parent } else { '' })
                if ($dir -and (Test-Path -LiteralPath $dir)) { $d.InitialDirectory = $dir }
                if ($d.ShowDialog() -eq [Windows.Forms.DialogResult]::OK) { $picked[$t.Key] = $true; $t.Box.Text = $d.FileName; Update-View }
            }
        })
    $auto.Add_Click({
            $t = $this.Tag
            $picked[$t.Key] = $false
            $script:s[$t.Key] = ''
            $found = [string](Get-AutoValue $t.Key)
            $autoValues[$t.Key] = $found
            $script:filling = $true
            try { $t.Box.Text = $found } finally { $script:filling = $false }
            Update-View
        })
    $tips.SetToolTip($auto, 'The one found by itself, looked for again.')
    # Typed or browsed: the user's, kept as it is.
    $box.Add_TextChanged({ if (-not $script:filling) { $picked[$this.Tag] = $true; Update-View } })
    Set-Tip $box $Key
    Set-Tip $name $Key
    $Card.Controls.Add($box)
    $boxes[$Key] = $box
    $hints[$Key] = New-Label $Card 210 ($Y + 32) ($Card.Width - 226) 18 '' $c.Muted $fonts.Small
}

# A fact on the Play page: its name and what was found, coloured by whether it is ready.
function Add-Fact($Card, [int]$Y, [string]$Key, [string]$Text) {
    $null = New-Label $Card 16 $Y 112 20 $Text $c.Muted
    $facts[$Key] = New-Label $Card 128 $Y ($Card.Width - 144) 20 '' $c.Text
}

# The presets of what is made ahead, one tile each: its name, how long it takes, what it makes.
function Add-WarmTiles($Card, [int]$Y) {
    $i = 0
    foreach ($k in $warmPresets.Keys) {
        $w = $warmPresets[$k]
        $tile = New-Object Windows.Forms.Panel -Property @{ Location = [Drawing.Point]::new(16, $Y + 42 * $i); Size = [Drawing.Size]::new($Card.Width - 32, 38)
            BackColor = $c.Input; Cursor = [Windows.Forms.Cursors]::Hand
        }
        $Card.Controls.Add($tile)
        $mark = New-Object Windows.Forms.Panel -Property @{ Location = [Drawing.Point]::new(0, 0); Size = [Drawing.Size]::new(4, 38); BackColor = $c.Input }
        $tile.Controls.Add($mark)
        $name = New-Label $tile 12 3 80 18 $w.Name $c.Text $fonts.Tab
        # Recommended or experimental, beside the name.
        $flag = New-Label $tile 92 5 84 16 $w.Mark $(switch ($w.Mark) { 'experimental' { $c.Warn } 'recommended' { $c.Good } default { $c.Muted } }) $fonts.Small
        $time = New-Label $tile 176 4 ($tile.Width - 184) 18 $w.Time $c.Muted $fonts.Small
        $time.TextAlign = 'TopRight'
        $text = New-Label $tile 12 20 ($tile.Width - 20) 16 $w.Text $c.Muted $fonts.Small
        foreach ($x in @($tile, $mark, $name, $flag, $time, $text)) {
            $x.Tag = $k
            $x.Cursor = [Windows.Forms.Cursors]::Hand
            $x.Add_Click({ Select-Warm $this.Tag })
            $tips.SetToolTip($x, $w.Help)
        }
        $warmTiles[$k] = @{ Tile = $tile; Mark = $mark; Parts = @($name, $flag, $time, $text); Colors = @($name.ForeColor, $flag.ForeColor, $time.ForeColor, $text.ForeColor) }
        $i++
    }
}

function Select-Warm([string]$Key) {
    if ($script:locked) { return }
    $script:s.WarmPreset = $Key
    foreach ($k in $warmTiles.Keys) {
        $t = $warmTiles[$k]
        $back = $(if ($k -eq $Key) { $c.Pick } else { $c.Input })
        $t.Tile.BackColor = $back
        $t.Mark.BackColor = $(if ($k -eq $Key) { $c.Accent } else { $back })
        foreach ($l in $t.Parts) { $l.BackColor = $back }
    }
    Update-View
    if ($script:shown) { Start-Plan }
}

# The choices as the window has them; a path box that shows the one found by itself is kept as
# nothing, to be found by itself again next time, and one the user picked or typed as it is.
function Read-Form {
    foreach ($k in $options.Keys) { $script:s[$k] = $options[$k][$boxes[$k].SelectedIndex][0] }
    foreach ($k in $texts) {
        $v = $boxes[$k].Text.Trim().Trim('"')
        if ($picked.ContainsKey($k) -and -not $picked[$k]) { $v = '' }
        $script:s[$k] = $v
    }
}

# The path found by itself for $Key, as things stand with the other choices.
function Get-AutoValue([string]$Key) {
    $t = [ordered]@{}
    foreach ($k in $script:s.Keys) { $t[$k] = $script:s[$k] }
    $t[$Key] = ''
    switch ($Key) {
        'Exe' { (Resolve-Exe $t).Path }
        'Config' { Get-ConfigPath $t }
        'FidelityFX' { (Find-FidelityFX $t).Path }
    }
}

function Get-LevelColor([string]$Level) {
    switch ($Level) { 'ok' { $c.Good } 'warn' { $c.Warn } default { $c.Bad } }
}

function Set-Fact([string]$Key, [string]$Text, $Color) {
    $facts[$Key].Text = $Text
    $facts[$Key].ForeColor = $Color
    $tips.SetToolTip($facts[$Key], $Text)
}

# Everything that follows from the choices: the line play.ps1 gets, the warnings, what was
# found by itself, the hints that depend on other choices.
function Update-View {
    if (-not $script:ready) { return }
    Read-Form
    $S = $script:s
    # The paths found by itself, shown dim in their boxes (hle.toml first: the executable's comes
    # from it); one picked or typed shows bright.
    $script:filling = $true
    try {
        foreach ($k in 'Config', 'Exe', 'FidelityFX') {
            $found = [string](Get-AutoValue $k)
            $autoValues[$k] = $found
            if (-not $picked[$k]) {
                if ($boxes[$k].Text -ne $found) { $boxes[$k].Text = $found }
                $boxes[$k].ForeColor = $c.Muted
            } else { $boxes[$k].ForeColor = $c.Text }
        }
    } finally { $script:filling = $false }
    $pc = Get-PcInfo
    $exe = Resolve-Exe $S
    $config = Get-ConfigPath $S
    $ffx = Find-FidelityFX $S
    $build = Resolve-Build $S
    $built = Join-Path $repo "target\$build\hle.exe"
    $preset = Resolve-Preset $S
    $screen = $(if ($pc.Screen) { $pc.Screen } else { 'not known' })
    # What is picked or found, checked.
    $exeCheck = Test-TitleExe $exe.Path (Get-ConfigValue $config 'game_dir')
    $configCheck = Test-Config $(if ($S.Config) { $S.Config } else { $config })
    $ffxCheck = Test-FidelityFX $ffx.Path
    # The smaller console model needs them with FSR off too (Get-SmallerStop).
    if ($S.Console -eq 'series-s' -and -not $ffx.Path) { $ffxCheck = New-Check 'bad' 'Not found: the smaller console model needs them (README.md, AMD FidelityFX).' }
    # Play: what is ready.
    Set-Fact 'Exe' $(if ($exe.Path) { "$(Split-Path $exe.Path -Leaf): $($exeCheck.Text)" } else { $exeCheck.Text }) (Get-LevelColor $exeCheck.Level)
    Set-Fact 'Config' $(if ($config) { "$(Split-Path $config -Leaf): $($configCheck.Text)" } else { $configCheck.Text }) (Get-LevelColor $configCheck.Level)
    if (Test-Path $built) { Set-Fact 'Build' "$build, built $((Get-Item $built).LastWriteTime.ToString('MM-dd HH:mm', $en)); preset $preset" $c.Good }
    else { Set-Fact 'Build' "target\$build\hle.exe not built yet" $c.Bad }
    Set-Fact 'Ffx' $(if ($ffx.Path) { "$(Split-Path $ffx.Path -Leaf): $($ffxCheck.Text)" } else { $ffxCheck.Text }) $(if ($ffx.Path) { Get-LevelColor $ffxCheck.Level } else { $c.Muted })
    $amd = Test-Path (Join-Path $env:ProgramFiles 'AMD\CNext\CNext\RadeonSoftware.exe')
    Set-Fact 'Amd' $(if ($amd) { 'installed: no AFMF with frame generation' } else { 'not installed' }) $c.Text
    $card = (@($pc.Cards | Select-Object -First 1) -join '') -replace '^(AMD Radeon|NVIDIA GeForce|Intel\(R\)) ', ''
    Set-Fact 'Pc' ('{0}, {1} threads, {2} GB, {3}' -f $card, $pc.Threads, $pc.RamGB, $screen) $c.Text
    # Graphics: the hints that depend on other choices.
    $smaller = $S.Console -eq 'series-s'
    $stop = Get-SmallerStop $S
    $hints['Console'].Text = $(if ($stop) { $stop.Hint } elseif ($smaller) { 'A 1080p picture from a 720p scene.' } else { 'Every number here was measured on it.' })
    $hints['Console'].ForeColor = $(if ($stop) { $c.Bad } else { $c.Muted })
    $hints['Output'].Text = $(if ($smaller) { "The title's own here: 1920x1080, the most." } else { "This screen: $screen." })
    $hints['Fsr'].Text = $(if ($ffx.Path) { "AMD's DLLs: $($ffxCheck.Text)" } else { "AMD's DLLs not found: see Paths." })
    $hints['Fsr'].ForeColor = $(if ($S.Fsr -eq 'off' -and -not $smaller) { $c.Muted } elseif ($ffx.Path) { Get-LevelColor $ffxCheck.Level } else { $c.Warn })
    $hints['FrameGen'].Text = $(if ($S.Fsr -ne 'off') { 'Never together with AFMF in AMD Software.' } elseif ($smaller) { 'With FSR quality on the smaller model.' } else { 'Needs FSR: off without it.' })
    $hints['FrameGen'].ForeColor = $(if ($S.FrameGen -eq 'on' -and $S.Fsr -eq 'off' -and -not $smaller) { $c.Warn } else { $c.Muted })
    $hints['RenderScale'].Text = $(if ($smaller) { 'Not used on the smaller model.' } elseif ($S.Fsr -eq 'off') { "The title's own upscaler; tried at 1.0 only." } else { 'Not used with FSR.' })
    foreach ($k in 'FsrVersion', 'FrameGen', 'RenderScale') { $boxes[$k].Invalidate() }
    # Paths: what each check found, coloured by it.
    $from = @{ Exe = $exe.From; Config = 'HLE_CONFIG or this folder'; FidelityFX = $ffx.From }
    foreach ($pair in @(@('Exe', $exeCheck), @('Config', $configCheck), @('FidelityFX', $ffxCheck))) {
        $k = $pair[0]
        $check = $pair[1]
        $hints[$k].Text = $(if ($picked[$k]) { "Picked. $($check.Text)" } elseif ($autoValues[$k]) { "Found by itself ($($from[$k])). $($check.Text)" } else { $check.Text })
        $hints[$k].ForeColor = Get-LevelColor $check.Level
        $tips.SetToolTip($hints[$k], $hints[$k].Text)
    }
    $hints['Build'].Text = "Used: target\$build\hle.exe$(if (-not (Test-Path $built)) { ' (not built yet)' })"
    $hints['Preset'].Text = "Used: $preset$(if ($S.Preset -eq 'auto') { ' (found for this PC)' })"
    # What keeps Start from being pressed: what the start itself would refuse.
    $script:blocked = $(if ($exeCheck.Level -eq 'bad') { "your copy ($($exeCheck.Text))" }
        elseif (-not (Test-Path $built)) { "target\$build\hle.exe, to be built" }
        elseif ($configCheck.Level -eq 'bad') { "the settings file ($($configCheck.Text))" }
        elseif ($stop) { $stop.Wait }
        else { '' })
    # Play: the line and the warnings.
    $preview.Text = Format-PlayArgs (Get-PlayArgs $S $false)
    $warnings.Text = @(Get-Warnings $S) -join "`r`n"
    # Kept at once, at every change: what the user set is what the window shows next time.
    try { Save-Choices $S $Settings } catch { }
    Update-Status
}

# One start at a time: Start waits for the last one to end and for no hle.exe of another start
# to run, and while what the start needs is missing ($blocked).
# Locks what applies only at a start while one of this window runs (the caches made ahead, then the
# title), and opens it again after: a change then would only show what the next start takes. The
# choices the title takes while it runs ($liveKeys) stay open.
function Set-Locked([bool]$On) {
    if ($script:locked -eq $On) { return }
    $script:locked = $On
    foreach ($k in @($boxes.Keys)) {
        if ($liveKeys -contains $k) { continue }
        $b = $boxes[$k]
        if ($b -is [Windows.Forms.ComboBox]) {
            $b.Enabled = -not $On
            $f = $fixedFields[$k]
            if ($f) {
                $f.Text.Text = [string]$b.Text
                $f.Field.Visible = $On
                $b.Visible = -not $On
                if ($arrows[$k]) { $arrows[$k].Visible = -not $On }
            }
        } else {
            $b.ReadOnly = $On
            $b.BackColor = $(if ($On) { $c.Card } else { $c.Input })
        }
    }
    foreach ($b in $pathButtons) { $b.Enabled = -not $On }
    # The presets: the one in use as it is, the others dim.
    $hand = $(if ($On) { [Windows.Forms.Cursors]::Default } else { [Windows.Forms.Cursors]::Hand })
    foreach ($k in @($warmTiles.Keys)) {
        $w = $warmTiles[$k]
        foreach ($x in @($w.Tile, $w.Mark) + $w.Parts) { $x.Cursor = $hand }
        for ($i = 0; $i -lt $w.Parts.Count; $i++) { $w.Parts[$i].ForeColor = $(if ($On -and $k -ne $script:s.WarmPreset) { $c.Dim } else { $w.Colors[$i] }) }
    }
}

function Update-Status {
    $mine = $null -ne $script:started -and -not $script:started.HasExited
    Set-Locked $mine
    if ($null -ne $script:started -and -not $mine -and $null -eq $script:endedAt) {
        $script:endedAt = Get-Date
        $script:exitCode = $(try { $script:started.ExitCode } catch { $null })
        Start-Plan
    }
    $counting = $null -ne $planState.Proc -and -not $planState.Proc.HasExited
    $other = -not $mine -and -not $counting -and [bool](Get-Process -Name hle -ErrorAction SilentlyContinue)
    $startButton.Enabled = -not ($mine -or $other -or $counting -or $script:blocked)
    $prepareButton.Enabled = $startButton.Enabled
    $stopButton.Enabled = $mine
    $outputTab = $(if ($mine) { 'Output (live)' } else { 'Output' })
    if ($tabs[3].Text -ne $outputTab) { $tabs[3].Text = $outputTab }
    $ended = $(if ($null -ne $script:endedAt) {
            "ended at $($script:endedAt.ToString('HH:mm:ss', $en)) after $(Format-Seconds ($script:endedAt - $script:startedAt).TotalSeconds)$(if ($null -ne $script:exitCode) { ", exit code $($script:exitCode)" })"
        } else { '' })
    $text = $(if ($mine) { "Started at $($script:startedAt.ToString('HH:mm:ss', $en)): what applies at a start is locked until it ends; its output is on the Output page." }
        elseif ($counting) { 'Counting what is missing of the caches made ahead (after a restart the driver reads its cache first)...' }
        elseif ($other) { 'hle.exe is running (another start): one start at a time.' }
        elseif ($script:blocked) { "Start waits for $($script:blocked)." }
        elseif ($ended) { "The last start $ended." }
        else { "Ready. The choices are kept in $Settings." })
    if ($status.Text -ne $text) { $status.Text = $text }
    $outText = $(if ($mine) { "Running since $($script:startedAt.ToString('HH:mm:ss', $en))$(if ($out.File) { ': ' + $out.File })" }
        elseif ($ended) { "The start $ended$(if ($out.File -and -not $out.Temp) { '; kept in ' + $out.File })." }
        else { 'Nothing started yet: Start or Update preload (Play) show their output here.' })
    if ($outStatus.Text -ne $outText) { $outStatus.Text = $outText }
}

function ConvertFrom-Span([string]$Text) {
    $seconds = 0
    foreach ($part in ($Text -split ':')) { $seconds = $seconds * 60 + [int]$part }
    $seconds
}

function Format-Seconds([double]$Seconds) {
    $t = [TimeSpan]::FromSeconds([math]::Max(0.0, [math]::Floor($Seconds)))
    if ($t.TotalHours -ge 1) { '{0}:{1:mm\:ss}' -f [int][math]::Floor($t.TotalHours), $t } else { '{0:m\:ss}' -f $t }
}

# The bars of the shaders and pipelines being made, live: play.ps1 writes their state to the file
# this window names (-AheadState) at each line the programs tell, as something changes and at
# least every half second; read here every 100 ms, the times running on in between and the bar
# easing to where it is. A phase not known here is shown by its name.
function Update-Progress {
    $p = $script:started
    if ($null -eq $p -or -not $bar.File) { return }
    $now = Get-Date
    $state = $null
    $there = $false
    try {
        $info = [IO.FileInfo]::new($bar.File)
        $there = $info.Exists
        if ($there -and $info.LastWriteTimeUtc -ne $bar.Stamp) {
            $state = [IO.File]::ReadAllText($bar.File) | ConvertFrom-Json
            $bar.Stamp = $info.LastWriteTimeUtc
        }
    } catch { }
    if ($state -and $state.Done) {
        $bar.Done = $now
        Remove-Item -LiteralPath $bar.File -ErrorAction SilentlyContinue
    } elseif ($state) {
        $bar.Seen = $true
        $bar.At = $now
        $overall = [string]$state.Overall
        $bar.All = 0
        if ($overall -match '^(.*); ([\d:]+) in all$') { $overall = $Matches[1]; $bar.All = ConvertFrom-Span $Matches[2] }
        $bar.Step = $(if ($overall) { $overall.Substring(0, 1).ToUpper() + $overall.Substring(1) } else { '' })
        $phase = [string]$state.Phase
        if ($phase -and $knownPhases -notcontains $phase) { $bar.Step += " (phase: $phase)" }
        $bar.Status = [string]$state.Status
        $bar.Percent = [int]$state.Percent
        $bar.Left = [int]$state.Left
    }
    $running = -not $p.HasExited
    # Gone for 1.5 s without its last word, or with its process: it is over.
    if ($there) { $bar.Missing = $null } elseif ($bar.Seen -and $null -eq $bar.Missing) { $bar.Missing = $now }
    if ($bar.Seen -and -not $bar.Done -and (-not $running -or ($bar.Missing -and ($now - $bar.Missing).TotalSeconds -gt 1.5))) { $bar.Done = $now }
    if ($bar.Seen -and -not $bar.Done) {
        $since = ($now - $bar.At).TotalSeconds
        $parts = @($bar.Status, "$(Format-Seconds ($bar.All + $since)) in all")
        if ($bar.Left -ge 0) { $parts += "about $(Format-Seconds ($bar.Left - $since)) left" }
        Set-Text $barStep $bar.Step $c.Text
        Set-Text $barText ($parts -join '  |  ') $c.Muted
        Set-Text $barPercent $(if ($bar.Percent -ge 0) { "$($bar.Percent) %" } else { '' }) $c.Text
        if ($bar.Percent -ge 0) {
            $bar.Shown += ($bar.Percent / 100 - $bar.Shown) * 0.3
            $barFill.Left = 0
            $barFill.Width = [int]($barTrack.Width * [math]::Min(1.0, [math]::Max(0.0, [double]$bar.Shown)))
        } else {
            # Not known how many: a stretch running along.
            $bar.Tick = $bar.Tick + 1
            $barFill.Width = 90
            $barFill.Left = ($bar.Tick * 8) % ($barTrack.Width + 90) - 90
        }
    } elseif ($bar.Seen -or $bar.Done) {
        $made = $(if ($bar.Seen) { "Made in $(Format-Seconds ($bar.All + ($bar.Done - $bar.At).TotalSeconds))" } else { 'Nothing to make: they were ready' })
        Set-Text $barStep $(if ($bar.CachesOnly) { "$made." } else { "$made; the title starts." }) $c.Good
        Set-Text $barText '' $c.Muted
        Set-Text $barPercent $(if ($bar.Seen) { '100 %' } else { '' }) $c.Good
        $barFill.Left = 0
        $barFill.Width = $barTrack.Width
    } elseif ($running) {
        Set-Text $barStep 'Started: the bars show here as soon as there is something to make.' $c.Muted
        Set-Text $barText '' $c.Muted
    } else {
        Set-Text $barStep 'No bars this time: the start stopped before them (its window says why).' $c.Muted
        Set-Text $barText '' $c.Muted
    }
}

# A label's text and colour, set only when they change (no repaint ten times a second).
function Set-Text($Label, [string]$Text, $Color) {
    if ($Label.Text -ne $Text) { $Label.Text = $Text }
    if ($Label.ForeColor -ne $Color) { $Label.ForeColor = $Color }
}

function Start-FromWindow([bool]$CachesOnly) {
    Read-Form
    Save-Choices $script:s $Settings
    # The bars of this start, in a file of its own.
    if ($bar.File) { Remove-Item -LiteralPath $bar.File -ErrorAction SilentlyContinue }
    foreach ($k in @($bar.Keys)) { $bar.Remove($k) }
    $bar.File = Join-Path ([IO.Path]::GetTempPath()) ('hle-launcher-{0}-{1}.json' -f $PID, (Get-Date -Format 'HHmmssfff'))
    $bar.Shown = 0.0
    $bar.Tick = 0
    $bar.CachesOnly = $CachesOnly
    $barFill.Width = 0
    # Its output, which the Output page shows as it is written: in the logs folder with Log file
    # on, else in a file of its own that goes with the next start.
    if ($out.Temp -and $out.File) { Remove-Item -LiteralPath $out.File -ErrorAction SilentlyContinue }
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $out.Temp = $script:s.LogFile -ne 'on'
    $out.File = $(if ($out.Temp) { Join-Path ([IO.Path]::GetTempPath()) "hle-launcher-$PID-$stamp.log" }
        else { Join-Path $logs "run-$stamp$(if ($CachesOnly) { '-caches' }).log" })
    $out.Pos = 0L
    $out.Decoder = [Text.Encoding]::UTF8.GetDecoder()
    $outputBox.Clear()
    # No console window: the start runs hidden, and this window shows what it prints.
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$self`"", '-Run', '-Settings', "`"$Settings`"",
        '-State', "`"$($bar.File)`"", '-Log', "`"$($out.File)`"")
    if ($CachesOnly) { $argList += '-WarmOnly' }
    $script:started = Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -WorkingDirectory $repo -WindowStyle Hidden -PassThru
    # (Its handle held now, so that its exit code can be read when it ends.)
    $null = $script:started.Handle
    $script:startedAt = Get-Date
    $script:endedAt = $null
    $script:exitCode = $null
    Update-Status
    Update-Progress
}

# The count of what is missing for the preset picked (launcher.ps1 -Plan: play.ps1 -WarmPlan),
# in the background with no console: at the window's opening, at a change of preset and after
# each start; one at a time (a change meanwhile counts again after it). Only if this play.ps1 has
# it.
function Start-Plan {
    if (-not $planSupported) { return }
    if ($null -ne $planState.Proc -and -not $planState.Proc.HasExited) { $planState.Again = $true; return }
    if ($null -ne $script:started -and -not $script:started.HasExited) { return }
    if ($script:blocked) { Set-Text $planLabel '' $c.Muted; return }
    $planState.Again = $false
    $planState.File = Join-Path ([IO.Path]::GetTempPath()) "hle-launcher-plan-$PID.txt"
    Remove-Item -LiteralPath $planState.File -ErrorAction SilentlyContinue
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$self`"", '-Plan', '-Settings', "`"$Settings`"", '-Log', "`"$($planState.File)`"")
    $planState.Proc = Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -WorkingDirectory $repo -WindowStyle Hidden -PassThru
    Set-Text $planLabel 'Counting what is missing...' $c.Muted
    $tips.SetToolTip($planLabel, 'play.ps1 -WarmPlan counts what is missing of the caches made ahead and makes nothing; it opens the driver (after a restart of the PC the driver reads its whole cache first).')
    Update-Status
}

function Update-Plan {
    if ($null -eq $planState.Proc -or -not $planState.Proc.HasExited) { return }
    $planState.Proc = $null
    $lines = @()
    if ($planState.File -and (Test-Path -LiteralPath $planState.File)) {
        $lines = [IO.File]::ReadAllLines($planState.File)
        Remove-Item -LiteralPath $planState.File -ErrorAction SilentlyContinue
    }
    $f = Format-Plan (ConvertFrom-Plan $lines)
    if ($f.Short) {
        Set-Text $planLabel $f.Short (Get-LevelColor $f.Level)
        $tips.SetToolTip($planLabel, $f.Long)
    } else {
        Set-Text $planLabel 'What is missing could not be counted.' $c.Warn
        $tips.SetToolTip($planLabel, (@($lines) -join "`r`n"))
    }
    Update-Status
    if ($planState.Again) { Start-Plan }
}

# The start's output as it is written to its file: read every 100 ms from where the last read
# stopped (the file shared with its writer), a UTF-8 character cut in two left for the next read.
function Update-Output {
    if (-not $out.File) { return }
    try {
        $fs = [IO.FileStream]::new($out.File, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete)
    } catch { return }
    try {
        if ($fs.Length -le $out.Pos) { return }
        $null = $fs.Seek($out.Pos, [IO.SeekOrigin]::Begin)
        $want = [int][math]::Min(1MB, $fs.Length - $out.Pos)
        $bytes = New-Object byte[] $want
        $got = $fs.Read($bytes, 0, $want)
        $out.Pos += $got
        $chars = New-Object char[] ($got + 8)
        $n = $out.Decoder.GetChars($bytes, 0, $got, $chars, 0)
        $text = [string]::new($chars, 0, $n) -replace "(?<!`r)`n", "`r`n"
        # At most about 400,000 characters kept on the page (the whole output stays in its file).
        if ($outputBox.TextLength -gt 400000) { $outputBox.Text = $outputBox.Text.Substring($outputBox.TextLength - 200000) }
        $outputBox.AppendText($text)
    } catch { } finally { $fs.Dispose() }
}

function Show-AllSettings {
    Read-Form
    Save-Choices $script:s $Settings
    $form.Cursor = [Windows.Forms.Cursors]::WaitCursor
    try {
        $text = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $self -ListSettings -Settings $Settings 2>&1 | Out-String
    } finally { $form.Cursor = [Windows.Forms.Cursors]::Default }
    $view = New-Object Windows.Forms.Form -Property @{ Text = 'Every setting play.ps1 would start with (play.ps1 -List)'
        Size = [Drawing.Size]::new(900, 420); StartPosition = 'CenterParent'; BackColor = $c.Back
    }
    $view.Controls.Add((New-Object Windows.Forms.TextBox -Property @{ Multiline = $true; ReadOnly = $true; ScrollBars = 'Vertical'
                WordWrap = $true; Dock = 'Fill'; Font = $fonts.Mono; Text = $text; BackColor = $c.Card; ForeColor = $c.Text; BorderStyle = 'None'
            }))
    [void]$view.ShowDialog($form)
}

# A question in the window's own colours and words (Windows' own box would answer in its language).
function Confirm-Dark([string]$Text, [string]$Yes, [string]$No) {
    $ask = New-Object Windows.Forms.Form -Property @{ Text = 'hle-d3d12-amd'; StartPosition = 'CenterParent'; FormBorderStyle = 'FixedDialog'
        MaximizeBox = $false; MinimizeBox = $false; ShowInTaskbar = $false; ClientSize = [Drawing.Size]::new(440, 150)
        BackColor = $c.Card; ForeColor = $c.Text; Font = $fonts.Body
    }
    $null = New-Label $ask 20 20 400 60 $Text $c.Text $fonts.Body
    $yesButton = New-Button $ask 20 96 190 36 $Yes
    $noButton = New-Button $ask 230 96 190 36 $No $true
    $yesButton.DialogResult = [Windows.Forms.DialogResult]::Yes
    $noButton.DialogResult = [Windows.Forms.DialogResult]::No
    $ask.AcceptButton = $noButton
    $ask.CancelButton = $noButton
    $ask.Add_HandleCreated({ try { $on = 1; [void][HleStart.Win]::DwmSetWindowAttribute($this.Handle, 20, [ref]$on, 4) } catch { } })
    $answer = $ask.ShowDialog($form)
    $ask.Dispose()
    $answer -eq [Windows.Forms.DialogResult]::Yes
}

function Show-Page([int]$N) {
    for ($i = 0; $i -lt $pages.Count; $i++) {
        $pages[$i].Visible = $i -eq $N
        $tabs[$i].ForeColor = $(if ($i -eq $N) { $c.Text } else { $c.Muted })
    }
    $underline.Left = $tabs[$N].Left
    $script:page = $N
}

try {
    # The top: the name and the tabs.
    $null = New-Label $form 22 12 300 32 'hle-d3d12-amd' $c.Text $fonts.Title
    $null = New-Label $form 24 44 600 18 'Start the title, its graphics and where its files are. Hover anything for what it does.' $c.Muted $fonts.Small
    $names = @('Play', 'Graphics', 'Paths', 'Output')
    for ($i = 0; $i -lt $names.Count; $i++) {
        $t = New-Object Windows.Forms.Label -Property @{ Text = $names[$i]; Font = $fonts.Tab; TextAlign = 'MiddleCenter'; Tag = $i
            Location = [Drawing.Point]::new(24 + 116 * $i, 68); Size = [Drawing.Size]::new(112, 32); BackColor = $c.Back; ForeColor = $c.Muted
            Cursor = [Windows.Forms.Cursors]::Hand
        }
        $t.Add_Click({ Show-Page $this.Tag })
        $t.Add_MouseEnter({ $this.ForeColor = $c.Text })
        $t.Add_MouseLeave({ if ($this.Tag -ne $script:page) { $this.ForeColor = $c.Muted } })
        $form.Controls.Add($t)
        $tabs += $t
    }
    $underline = New-Object Windows.Forms.Panel -Property @{ BackColor = $c.Accent; Location = [Drawing.Point]::new(24, 100); Size = [Drawing.Size]::new(112, 3) }
    $rule = New-Object Windows.Forms.Panel -Property @{ BackColor = $c.Line; Location = [Drawing.Point]::new(24, 103); Size = [Drawing.Size]::new(852, 1) }
    $form.Controls.AddRange(@($underline, $rule))
    for ($i = 0; $i -lt $names.Count; $i++) {
        $p = New-Object Windows.Forms.Panel -Property @{ Location = [Drawing.Point]::new(24, 116); Size = [Drawing.Size]::new(852, 498); BackColor = $c.Back; Visible = $false }
        $form.Controls.Add($p)
        $pages += $p
    }

    # Play: what is ready, the shaders and pipelines made ahead with their bars, Start.
    $ready1 = New-Card $pages[0] 0 0 414 180 'Ready to start'
    Add-Fact $ready1 44 'Exe' 'Your copy'
    Add-Fact $ready1 66 'Config' 'Settings'
    Add-Fact $ready1 88 'Build' 'Program'
    Add-Fact $ready1 110 'Ffx' "AMD's DLLs"
    Add-Fact $ready1 132 'Amd' 'AMD Software'
    Add-Fact $ready1 154 'Pc' 'This PC'
    $warm = New-Card $pages[0] 0 190 414 308 'Shaders and pipelines made ahead'
    Add-WarmTiles $warm 40
    $barStep = New-Label $warm 16 212 300 18 'Nothing is being made now.' $c.Muted $fonts.Body
    $barPercent = New-Label $warm 318 210 80 20 '' $c.Text $fonts.Head
    $barPercent.TextAlign = 'MiddleRight'
    $barTrack = New-Object Windows.Forms.Panel -Property @{ BackColor = $c.Input; Location = [Drawing.Point]::new(16, 234); Size = [Drawing.Size]::new(382, 12) }
    $barFill = New-Object Windows.Forms.Panel -Property @{ BackColor = $c.Accent; Location = [Drawing.Point]::new(0, 0); Size = [Drawing.Size]::new(0, 12) }
    $barTrack.Controls.Add($barFill)
    $warm.Controls.Add($barTrack)
    $barText = New-Label $warm 16 250 382 18 'The bars show here, live, while they are made.' $c.Muted $fonts.Small
    $prepareButton = New-Button $warm 16 272 190 28 'Update preload'
    $planLabel = New-Label $warm 216 270 182 34 'only what is missing; the title does not start' $c.Muted $fonts.Small
    $tips.SetToolTip($prepareButton, 'Makes only what is missing of the caches made ahead, with the preset picked above (play.ps1 -Warm only), and stops without starting the title; its output on the Output page.')
    $go = New-Card $pages[0] 438 0 414 498 'Start'
    Add-Choice $go 44 'PcControls' 'Mouse and keyboard' 'Off: the keyboard drives a stand-in pad.'
    Add-Choice $go 96 'SkipMovies' 'Opening movies' 'Skip all: the menu backgrounds stay dark.'
    $null = New-Label $go 16 150 382 18 'Starts with' $c.Muted $fonts.Small
    $preview = New-Object Windows.Forms.TextBox -Property @{ Multiline = $true; ReadOnly = $true; WordWrap = $true; BorderStyle = 'None'
        Location = [Drawing.Point]::new(16, 170); Size = [Drawing.Size]::new(382, 80); Font = $fonts.Mono; BackColor = $c.Card; ForeColor = $c.Muted
    }
    $go.Controls.Add($preview)
    $warnings = New-Label $go 16 256 382 84 '' $c.Warn $fonts.Small
    $null = New-Label $go 16 344 382 34 'In game: Alt+Enter or F11 switch fullscreen and a window; F3 the numbers panel (diag build, Graphics).' $c.Muted $fonts.Small
    $startButton = New-Button $go 16 386 382 52 'Start' $true
    $listButton = New-Button $go 16 446 186 30 'All settings'
    $logsButton = New-Button $go 212 446 186 30 'Logs'
    $tips.SetToolTip($startButton, 'Starts the title with these choices: scripts\play.ps1, the shaders and pipelines made ahead first as picked; no console window, its output on the Output page.')
    $tips.SetToolTip($listButton, "Every setting play.ps1 would start with (play.ps1 -List): the preset's and these.")
    $tips.SetToolTip($logsButton, "Opens $logs, where a start's output is kept with Log file on (Paths).")

    # Graphics: the console model and the picture, AMD FidelityFX, ray tracing.
    $picture = New-Card $pages[1] 0 0 414 368 'Picture'
    Add-Choice $picture 44 'Console' 'Console model' ''
    Add-Choice $picture 96 'Output' 'Resolution' ''
    Add-Choice $picture 148 'RenderScale' 'Render scale' '' { $script:s.Fsr -ne 'off' -or $script:s.Console -eq 'series-s' }
    Add-Choice $picture 200 'Window' 'Window *' 'Alt+Enter or F11 switch it in game.'
    Add-Choice $picture 252 'Fps' 'Menus and videos' 'Light frames; the world stays at 30.'
    Add-Choice $picture 304 'Panel' 'Numbers panel *' 'F3 in game; diag build only.'
    $ffxCard = New-Card $pages[1] 438 0 414 212 'AMD FidelityFX'
    Add-Choice $ffxCard 44 'Fsr' 'Upscaling' ''
    Add-Choice $ffxCard 96 'FsrVersion' 'FSR version' 'Their pick on an RX 7000 card: 4.1.2.' { $script:s.Fsr -eq 'off' }
    Add-Choice $ffxCard 148 'FrameGen' 'Frame generation' '' { $script:s.Fsr -eq 'off' -and $script:s.Console -ne 'series-s' }
    $rt = New-Card $pages[1] 438 224 414 104 'Ray tracing'
    Add-Choice $rt 44 'RayTracing' 'Ray tracing' 'Lit interiors; about a third slower.'
    $null = New-Label $pages[1] 0 380 852 36 ('* also in game. The rest takes effect at the next start. Hover a choice for what it does and what it ' +
        'measured (docs/tuning.md).') $c.Muted $fonts.Small

    # Output: what the start prints, as it prints it (it has no console window of its own).
    $outCard = New-Card $pages[3] 0 0 852 498 'Output of the start'
    $outStatus = New-Label $outCard 16 36 820 18 '' $c.Muted $fonts.Small
    $outputBox = New-Object Windows.Forms.TextBox -Property @{ Multiline = $true; ReadOnly = $true; WordWrap = $true; ScrollBars = 'Vertical'
        Location = [Drawing.Point]::new(16, 58); Size = [Drawing.Size]::new(820, 384); Font = $fonts.Mono; BorderStyle = 'None'
        BackColor = [Drawing.Color]::FromArgb(18, 19, 22); ForeColor = $c.Text; MaxLength = [int]::MaxValue
    }
    $outCard.Controls.Add($outputBox)
    # Dark scroll bars too, where Windows has them (its own dark theme for controls).
    $outputBox.Add_HandleCreated({ try { [void][HleStart.Win]::SetWindowTheme($this.Handle, 'DarkMode_Explorer', $null) } catch { } })
    $stopButton = New-Button $outCard 16 452 130 32 'Stop'
    $openLogButton = New-Button $outCard 156 452 150 32 'Open the log'
    $copyButton = New-Button $outCard 316 452 110 32 'Copy all'
    $clearButton = New-Button $outCard 436 452 90 32 'Clear'
    $tips.SetToolTip($stopButton, 'Ends the start under way: the title and what it started, at once (it asks first).')
    $tips.SetToolTip($openLogButton, "The whole output in its file (in $logs with Log file on).")
    $stopButton.Add_Click({
            $p = $script:started
            if ($null -eq $p -or $p.HasExited) { return }
            if (-not (Confirm-Dark 'Stop the start under way? The title is closed at once, without saving.' 'Stop it' 'Keep it running')) { return }
            Start-Process -FilePath 'taskkill.exe' -ArgumentList '/PID', $p.Id, '/T', '/F' -WindowStyle Hidden -Wait
            Update-Status
        })
    $openLogButton.Add_Click({ if ($out.File -and (Test-Path -LiteralPath $out.File)) { Start-Process -FilePath 'notepad.exe' -ArgumentList "`"$($out.File)`"" } })
    $copyButton.Add_Click({ if ($outputBox.TextLength) { [Windows.Forms.Clipboard]::SetText($outputBox.Text) } })
    $clearButton.Add_Click({ $outputBox.Clear() })

    # Paths: each found by itself unless one is picked.
    $found = New-Card $pages[2] 0 0 852 240 'Found by itself'
    Add-Path $found 44 'Exe' "Your copy's executable" $false 'Programs (*.exe)|*.exe'
    Add-Path $found 108 'Config' 'Settings file (hle.toml)' $false 'Settings (*.toml)|*.toml'
    Add-Path $found 172 'FidelityFX' "AMD's FidelityFX DLLs" $true "The folder with AMD's FidelityFX DLLs for PC"
    $made = New-Card $pages[2] 0 252 414 212 'Build and preset'
    Add-Choice $made 44 'Build' 'Build' ''
    Add-Choice $made 96 'Preset' 'Preset' ''
    # A desktop shortcut that opens this window with no console at all (minimized, then hidden).
    $shortcutButton = New-Button $made 16 162 190 30 'Desktop shortcut'
    $shortcutText = New-Label $made 216 168 182 18 'opens this window, no console' $c.Muted $fonts.Small
    $tips.SetToolTip($shortcutButton, 'Makes hle-d3d12-amd.lnk on the desktop: it opens this window with no console window at all.')
    $shortcutButton.Add_Click({
            try {
                $lnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'hle-d3d12-amd.lnk'
                $link = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
                $link.TargetPath = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
                $link.Arguments = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$self`""
                $link.WorkingDirectory = $repo
                $link.WindowStyle = 7
                $link.Description = 'hle-d3d12-amd: the start window (scripts\launcher.ps1)'
                $link.Save()
                Set-Text $shortcutText 'made on the desktop' $c.Good
            } catch { Set-Text $shortcutText "not made: $($_.Exception.Message)" $c.Bad }
        })
    $other = New-Card $pages[2] 438 252 414 212 'Other'
    Add-Choice $other 44 'LogFile' 'Log file' "Kept in %LOCALAPPDATA%\hle\logs."
    $null = New-Label $other 16 100 136 20 'More settings' $c.Muted
    $more = New-Object Windows.Forms.TextBox -Property @{ Text = [string]$s.More; Location = [Drawing.Point]::new(156, 97); Size = [Drawing.Size]::new(242, 24)
        BackColor = $c.Input; ForeColor = $c.Text; BorderStyle = 'FixedSingle'
    }
    $more.Add_TextChanged({ Update-View })
    Set-Tip $more 'More'
    $other.Controls.Add($more)
    $boxes['More'] = $more
    $null = New-Label $other 156 125 242 18 'NAME=value;NAME=value (play.ps1 -More)' $c.Muted $fonts.Small
    Add-Choice $other 148 'Translate' 'Shaders translated' 'A new translator or driver changes their key.'

    $status = New-Label $form 24 624 852 20 '' $c.Muted $fonts.Small
    $prepareButton.Add_Click({ Start-FromWindow $true })
    $startButton.Add_Click({ Start-FromWindow $false })
    $listButton.Add_Click({ Show-AllSettings })
    $logsButton.Add_Click({
            New-Item -ItemType Directory -Force $logs | Out-Null
            Start-Process -FilePath 'explorer.exe' -ArgumentList "`"$logs`""
        })
    $form.Add_Shown({
            # Windows gives the first window of a process the state the process was started in: started hidden or
            # minimized (Start-Process -WindowStyle, a shortcut) without PowerShell's own -WindowStyle Hidden, this
            # window would stay hidden or small. Shown here as a window, in front.
            try {
                if (-not [HleStart.Win]::IsWindowVisible($form.Handle) -or [HleStart.Win]::IsIconic($form.Handle)) {
                    [void][HleStart.Win]::ShowWindow($form.Handle, 9)
                    $form.TopMost = $true
                    $form.TopMost = $false
                    $form.Activate()
                }
            } catch { }
            $script:shown = $true
            Start-Plan
        })
    $form.Add_FormClosing({
            try { Read-Form; Save-Choices $script:s $Settings } catch { }
            if ($bar.File) { Remove-Item -LiteralPath $bar.File -ErrorAction SilentlyContinue }
            if ($out.Temp -and $out.File) { Remove-Item -LiteralPath $out.File -ErrorAction SilentlyContinue }
        })
    $timer = New-Object Windows.Forms.Timer -Property @{ Interval = 1000 }
    $timer.Add_Tick({ Update-Status })
    $liveTimer = New-Object Windows.Forms.Timer -Property @{ Interval = 100 }
    $liveTimer.Add_Tick({ Update-Progress; Update-Output; Update-Plan })
    Show-Page 0
    $ready = $true
    Select-Warm $s.WarmPreset
    Update-Status
    if ($Smoke) {
        $null = $form.Handle
        Write-Output ('window built: {0} controls' -f $form.Controls.Count)
        Write-Output "starts with: $($preview.Text)"
        foreach ($w in @(Get-Warnings $s)) { Write-Output "warning: $w" }
        $form.Dispose()
        exit 0
    }
    $timer.Start()
    $liveTimer.Start()
    [void]$form.ShowDialog()
    $liveTimer.Stop()
    $timer.Stop()
} catch {
    if ($Smoke) { throw }
    [void][Windows.Forms.MessageBox]::Show("The window could not be made: $($_.Exception.Message)", 'hle-d3d12-amd', 'OK', 'Error')
    exit 1
}
