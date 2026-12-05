# hle-d3d12-amd start window: how the title starts, on seven pages, kept for the next time, and
# the start itself.
#   launcher.cmd             in the repository folder: double-click for the window
#   scripts\launcher.ps1     the same, from a PowerShell window
#   -Run                     starts the title with the kept choices, in this window (the window's
#                            Start runs this hidden, with -Log, and shows its output itself)
#   -Run -WarmOnly           only makes the caches ahead with them (the window's Preload now)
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
#   -GetFidelityFX -Log <file>  gets AMD's FidelityFX DLLs for PC from AMD's own SDK repository into
#                            %LOCALAPPDATA%\hle\fidelityfx, each checked against the bytes AMD
#                            published and AMD's signature (the window's Get AMD's DLLs; it asks first)
# Pages: Play (what is ready, the shaders and pipelines made ahead by a preset with their bars live,
# Start), Graphics (the console model and the picture, AMD FidelityFX, ray tracing, the resource
# counter), Engine (how pipelines and shaders are made and kept, textures, the shaders' float math,
# and the caches: their size, emptying them), Memory (the page file this PC wants, estimated and
# measured in the starts made here, and setting it), Paths (your copy, hle.toml, AMD's DLLs, the
# build and the preset, each found by itself unless one is picked, and each checked to be what it
# should: the title's executable, a valid hle.toml, AMD's DLLs signed by AMD), Output (what the start
# prints, as it prints it; it opens no console window) and Tuning (the presets' measured switches by
# what they do, each the preset's unless set by hand).
# Every choice is a switch of scripts\play.ps1 (docs/tuning.md says what each one measured): the
# window only keeps them and starts play.ps1 with them. They take effect at the start, as each
# changes how the title starts, but for the window mode (Alt+Enter or F11 in game) and the resource
# counter with the numbers panel (F3). Nothing is downloaded but AMD's DLLs, and only when asked
# (Get AMD's DLLs: Paths, or Start with FSR and none found).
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
    [switch]$Plan,
    [switch]$GetFidelityFX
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
    # (Made for this screen once its size is known: Get-OutputOptions.)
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
    # Engine: each first value is the program's own default, which the start then does not name.
    PipelineWait  = @(@('500', '500 ms (the default)'), @('50', '50 ms'), @('5', '5 ms'))
    LibraryDelta  = @(@('on', 'on (the default)'), @('off', 'off: one library, as before'))
    ShaderPack    = @(@('on', 'on (the default)'), @('off', 'off: a file a translation'))
    RootShare     = @(@('on', 'on (the default)'), @('off', 'off: one for each pipeline'))
    Bc7Dictionary = @(@('on', 'read whole (the default, the fix)'), @('off', 'as before the fix'))
    FastBc7       = @(@('off', 'off (the default)'), @('on', 'on (where the CPU has BMI2)'))
    PartlyClamp   = @(@('off', 'off (the default)'), @('on', 'on'))
    MipDrop       = @(@('0', 'all levels (the default)'), @('1', 'one level less'), @('2', 'two levels less'), @('3', 'three levels less'))
    F32Denorm     = @(@('title', 'as translated (the default)'), @('ftz', 'flushed to zero'), @('preserve', 'preserved'))
    HdrClamp      = @(@('off', 'off (the default)'), @('on', 'on'))
    LdsBounds     = @(@('off', 'off (the default)'), @('on', 'on'))
    # The resource counter (Graphics): F3 shows and hides it in game.
    Counter       = @(@('remembered', 'as F3 last left it'), @('on', 'shown at the start'), @('hidden', 'hidden: F3 shows it'), @('off', 'off: F3 does nothing'))
    CounterCorner = @(@('top-left', 'top left'), @('top-right', 'top right'), @('bottom-left', 'bottom left'), @('bottom-right', 'bottom right'))
    CounterSize   = @(@('1', 'normal'), @('0.8', 'small'), @('1.25', 'large'), @('1.5', 'larger'), @('2', 'largest'))
    CounterStyle  = @(@('card', 'on a dark card, with the graph'), @('card-nograph', 'on a dark card, no graph'),
        @('text', 'text and graph only'), @('text-nograph', 'text only'))
    # Tuning: each first value is the preset's, which the start then does not name ($tuning).
    TuneSkipWcBack    = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneCcd           = @(@('preset', "the preset's"), @('near', 'near the game'), @('far', 'all on the other CCD'), @('off', 'off: as Windows puts them'))
    TuneConstants     = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneJournal       = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneHeapPass      = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneGuardLock     = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneDescriptors   = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneHighBuffers   = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneSyncInPlace   = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneTranslators   = @(@('preset', "the preset's"), @('2', '2'), @('4', '4'), @('6', '6'), @('8', '8'), @('12', '12'))
    TuneTitlePriority = @(@('preset', "the preset's"), @('on', 'below normal'), @('off', 'as the game sets them'))
    TuneJoinParts     = @(@('preset', "the preset's"), @('1', '1 (none joined)'), @('4', '4'), @('8', '8'), @('16', '16'), @('32', '32'))
    TuneRelay         = @(@('preset', "the preset's"), @('2', 'two stages'), @('1', 'one stage: waits for all'), @('0', 'off'))
    TunePresentPace   = @(@('off', 'off (the default)'), @('on', 'on'))
    TuneSoftViews     = @(@('preset', "the preset's"), @('copies', 'on'), @('verify', 'on, checked (slower)'), @('off', 'off'))
    TuneSections      = @(@('preset', "the preset's"), @('128', '128 MB'), @('256', '256 MB'), @('512', '512 MB'), @('off', 'off: one block'))
    TuneInPlace       = @(@('preset', "the preset's"), @('768', '768 MB'), @('1536', '1536 MB'), @('3072', '3072 MB'), @('4096', '4096 MB'))
    TuneCardBuffers   = @(@('preset', "the preset's"), @('512', '512 MB'), @('1024', '1024 MB'), @('1536', '1536 MB'), @('2048', '2048 MB'), @('4096', '4096 MB'))
    TuneWindowsBar    = @(@('preset', "the preset's"), @('off', 'off'), @('2048', 'up to 2048 MB'), @('4096', 'up to 4096 MB'), @('6144', 'up to 6144 MB'))
    TunePreludePool   = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneChunkTrim     = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneListLazy      = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneWindowPool    = @(@('off', 'off (the default)'), @('256', '256 MB'), @('1024', '1024 MB'), @('4096', '4096 MB'))
    TuneTextureTurn   = @(@('preset', "the preset's"), @('8', 'every 8th frame'), @('16', 'every 16th'), @('32', 'every 32nd'), @('64', 'every 64th'), @('128', 'every 128th'))
    TuneKeepShown     = @(@('preset', "the preset's"), @('2', 'the old one, any kind'), @('1', 'the old one, same kind'), @('0', 'nothing'))
    TuneShowAfter     = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneMeshOneDim    = @(@('preset', "the preset's"), @('on', 'on'), @('off', 'off'))
    TuneNullCopied    = @(@('off', 'off (the default)'), @('on', 'on'))
}
# The Tuning page: the presets' measured switches by what they do (docs/tuning.md), in three groups.
# Vars: the settings a value sets (on is 1, off is 0, any other value as it is; the first value sets
# nothing). By: what each preset has, as the first value shows it (Get-TuneShown): RX7900XTX,
# Tuned, Safe, base; a scriptblock for what -Tuned sizes to this PC.
$tuneGroups = [ordered]@{
    speed  = 'Speed: the thread that submits to the card'
    memory = 'Memory: RAM and the card'
    view   = 'Textures and the picture'
}
$tuning = [ordered]@{
    TuneSkipWcBack    = @{ Group = 'speed'; Name = 'Skip reading back CPU-only buffers'; Hint = 'The biggest gain: frames -22.9 %.'; Vars = @('HLE_SKIP_WC_BACK'); By = @('on', 'on', 'off', 'off') }
    TuneCcd           = @{ Group = 'speed'; Name = 'Threads on two-CCD Ryzens'; Hint = 'Near: driving -14.8 % on a 5900X.'; Vars = @('HLE_CCD'); By = @('near', 'near', 'off', 'off') }
    TuneConstants     = @{ Group = 'speed'; Name = 'Constants read in place'; Hint = 'Changed: shaders translated again.'; Vars = @('HLE_PORT_CONSTANTS', 'HLE_PORT_CBV'); By = @('on', 'on', 'off', 'off') }
    TuneJournal       = @{ Group = 'speed'; Name = 'Heap records at submit time'; Hint = 'Frames -6.2 % with 8 translators.'; Vars = @('HLE_PORT_JOURNAL'); By = @('on', 'on', 'off', 'off') }
    TuneHeapPass      = @{ Group = 'speed'; Name = 'Heap pass shared and early'; Hint = 'Frames -1.3 ms, more even.'; Vars = @('HLE_HEAP_PASS_WIDE', 'HLE_HEAP_PASS_EARLY'); By = @('on', 'on', 'off', 'off') }
    TuneGuardLock     = @{ Group = 'speed'; Name = 'Shared lock of the guards'; Hint = 'Lock waits 26.4 -> 4.0 ms a frame.'; Vars = @('HLE_PORT_GUARD'); By = @('on', 'on', 'off', 'off') }
    TuneDescriptors   = @{ Group = 'speed'; Name = 'Descriptor writes told'; Hint = 'Heap records 27.9 -> 19.3 ms.'; Vars = @('HLE_PORT_DESCRIPTORS'); By = @('on', 'on', 'off', 'off') }
    TuneHighBuffers   = @{ Group = 'speed'; Name = 'Buffers above 4 GiB in place'; Hint = 'Snapshots 4.5 -> 2.6 ms a frame.'; Vars = @('HLE_PORT_BUFFERS'); By = @('on', 'on', 'off', 'off') }
    TuneSyncInPlace   = @{ Group = 'speed'; Name = 'Records compared in place'; Hint = 'Reading them 4.6 -> 3.3 ms a frame.'; Vars = @('HLE_SYNC_IN_PLACE'); By = @('on', 'on', 'off', 'off') }
    TuneTranslators   = @{ Group = 'speed'; Name = 'Threads translating lists'; Hint = '8 against 4: frames -1 to -3 %.'; Vars = @('HLE_THIN_THREADS')
        By = @('8', { $n = (Get-PcInfo).Threads; $(if ($n -ge 24) { '8' } elseif ($n -ge 16) { '4' } elseif ($n -ge 12) { '3' } elseif ($n -ge 8) { '2' } else { '1' }) }, 'none', '8') }
    TuneTitlePriority = @{ Group = 'speed'; Name = "The game's idle threads"; Hint = 'Below normal: they wait their turn.'; Vars = @('HLE_TITLE_PRIORITIES'); By = @('below normal', 'below normal', 'as set', 'as set') }
    TuneJoinParts     = @{ Group = 'speed'; Name = 'Submissions joined into one'; Hint = 'Worth an A/B on your PC.'; Vars = @('HLE_JOIN_PARTS'); By = @('16', '16', '1', '8') }
    TuneRelay         = @{ Group = 'speed'; Name = 'Card copies relayed back'; Hint = 'Off only after a DXGI device reset.'; Vars = @('HLE_RELAY'); By = @('two stages', 'two stages', 'two stages', 'two stages') }
    TunePresentPace   = @{ Group = 'speed'; Name = 'Even frame pacing'; Hint = 'Evens uneven frame pairs. Not run in game.'; Vars = @('HLE_PRESENT_PACE'); By = $null }
    TuneSoftViews     = @{ Group = 'memory'; Name = 'Page-mapping views on demand'; Hint = 'Driving: remapping 316 -> 118 ms/s.'; Vars = @('HLE_SOFT_VIEWS'); By = @('on', 'on', 'off', 'off') }
    TuneSections      = @{ Group = 'memory'; Name = 'Page pool in sections'; Hint = 'Against slow remapping near the city.'; Vars = @('HLE_SECTION_MB'); By = @('256 MB', '256 MB', 'off', 'off') }
    TuneInPlace       = @{ Group = 'memory'; Name = 'RAM locked for in-place memory'; Hint = 'Lower it if the PC pages (16 GB).'; Vars = @('HLE_INPLACE_MB')
        By = @('3072 MB', { $gb = (Get-PcInfo).RamGB; $(if ($gb -ge 32) { '3072 MB' } elseif ($gb -ge 16) { '1536 MB' } else { '768 MB' }) }, 'not used', 'not used') }
    TuneCardBuffers   = @{ Group = 'memory'; Name = 'Buffer copies in card memory'; Hint = 'Too much on a 12 GB card fills it.'; Vars = @('HLE_CARD_BUFFERS_MB'); By = @('1536 MB', 'by the card', 'by the card', 'by the card') }
    TuneWindowsBar    = @{ Group = 'memory'; Name = 'Windows in card memory (BAR)'; Hint = 'Less RAM, not speed; cards over 16 GB.'; Vars = @('HLE_WINDOWS_BAR_MB'); By = @('up to 6144 MB', 'up to 6144 MB', 'off', 'off') }
    TunePreludePool   = @{ Group = 'memory'; Name = 'One pool of list preludes'; Hint = '-1.5 GB of memory; frames +1.6 %.'; Vars = @('HLE_PRELUDE_POOL'); By = @('on', 'on', 'off', 'off') }
    TuneChunkTrim     = @{ Group = 'memory'; Name = 'Keep list memory in use'; Hint = 'The sweep 0.43 -> 0.10 ms a frame.'; Vars = @('HLE_CHUNK_TRIM_IDLE'); By = @('on', 'on', 'off', 'off') }
    TuneListLazy      = @{ Group = 'memory'; Name = 'Host lists only while recording'; Hint = 'About 400 fewer host lists.'; Vars = @('HLE_LIST_LAZY'); By = @('on', 'on', 'off', 'off') }
    TuneWindowPool    = @{ Group = 'memory'; Name = 'Reuse window buffers'; Hint = 'Not run in game.'; Vars = @('HLE_WINDOW_POOL_MB'); By = $null }
    TuneTextureTurn   = @{ Group = 'view'; Name = 'Idle textures checked'; Hint = 'Hashed 17.3 -> 5.5 MB a frame at 32.'; Vars = @('HLE_TEXTURE_TURN'); By = @('every 32nd', 'every 32nd', 'every 8th', 'every 8th') }
    TuneKeepShown     = @{ Group = 'view'; Name = 'While a new texture loads, show'; Hint = 'Against black or missing surfaces.'; Vars = @('HLE_KEEP_SHOWN'); By = @('any kind', 'any kind', 'same kind', 'any kind') }
    TuneShowAfter     = @{ Group = 'view'; Name = 'Textures being paged shown later'; Hint = 'Shown a frame later, whole.'; Vars = @('HLE_SHOW_AFTER'); By = @('on', 'on', 'on', 'on') }
    TuneMeshOneDim    = @{ Group = 'view'; Name = 'Terrain mesh fix'; Hint = 'Off: beaches and terrain can go black.'; Vars = @('HLE_MESH_ONE_DIM'); By = @('on', 'on', 'on', 'on') }
    TuneNullCopied    = @{ Group = 'view'; Name = 'Empty views copied, not made'; Hint = 'Not run in game.'; Vars = @('HLE_NULL_COPIED'); By = $null }
}
# The Engine page's switches that are part of the shaders' translations: changed, the shaders are
# translated again at the next start (their key changes), and the pipelines made again.
$translationKeys = @('F32Denorm', 'HdrClamp', 'LdsBounds')
# What is made ahead of a start, so that the title does not stop to make it in game (a pipeline it
# meets for the first time is a frame of up to half a second, a slow one seconds): the shaders when
# their key changed, the pipelines earlier runs drew with, the slow ones known, and then as many
# more as the preset says, in the order the title made them (it makes a family of pipelines
# together, so the ones next to those already drawn are the likeliest next ones): -WarmNear and
# -WarmMinutes of scripts\play.ps1. Times of the reference PC, on a book of about 84,000 pipelines
# the title made and 4,544 drawn with. The first one is the default. Likely and Most likely are
# experimental: in one drive the title made again some 50 heavy compute pipelines the warm had
# made, and whether these are why is being measured. For all of them, after a restart of the PC
# the driver reads its whole cache again before the title, about 14 ms a MB.
$warmPresets = [ordered]@{
    played = @{ Name = 'Played'; Minutes = 5; Near = 0; Time = 'seconds; 8-10 min after a new driver'; Mark = 'recommended'
        Text = 'What your runs met before, and the slow ones known. New places can stutter.'
        Help = 'Makes ahead the pipelines your earlier runs drew with that the driver does not have yet, then the ones known to take long, at most 5 minutes a start (-WarmNear 0 -WarmMinutes 5). Usually a few seconds; 8-10 minutes once after a new graphics driver, AMD Software or translator (measured: 459-567 s for 2,870 pipelines, 4 processes). A place you have not been to yet can still stutter the first time.'
    }
    likely = @{ Name = 'Likely'; Minutes = 15; Near = 5; Time = 'about 9 min once, then seconds'; Mark = 'experimental'
        Text = 'Also the likeliest next ones: 2 in 3 of what a new place asks for.'
        Help = 'Experimental. Also the pipelines the title made right next to ones your runs drew with (within 5 places in its own order, -WarmNear 5 -WarmMinutes 15): about 8,700 more, which held 2 in 3 of the new pipelines of a drive through new places (67-69 %, two lists read offline). Some 9 minutes once and about 0.75 GB more of driver cache (estimated); at most 15 minutes a start, the next start goes on where one stopped.'
    }
    most   = @{ Name = 'Most likely'; Minutes = 30; Near = 20; Time = 'about 14 min once, +1.2 GB'; Mark = 'experimental'
        Text = 'Also most of the rest nearby: 9 in 10 of what a new place asks for.'
        Help = 'Experimental. Also the pipelines a little further along (within 20 places, -WarmNear 20 -WarmMinutes 30): about 14,400 more, which held 9 in 10 of the new pipelines of a drive (91-92 %). Measured: 13,646 pipelines in 822 s and a driver cache 1.2 GB larger; once per translator or driver, at most 30 minutes a start, the next start goes on where one stopped.'
    }
    all    = @{ Name = 'All'; Minutes = 1440; Near = 100000; Time = 'about an hour once (estimated)'; Mark = 'long, once'
        Text = 'Every pipeline the title has made: about 84,000, the likeliest first.'
        Help = 'Every pipeline in the book of those the title made in your runs, not only the ones near those drawn (-WarmNear 100000 -WarmMinutes 1440): about 84,000 on the reference PC, the likeliest first, with no time limit. Estimated, not measured: about an hour once (60 % of them are small interface ones, about 20 ms each) and a few GB more of driver cache, which a cold start reads first (about 14 ms a MB, so up to a minute after a restart of the PC); whether the driver keeps them all is not known (it kept 2.2 GB). Preload now makes them without starting the title; stopped, the next start goes on where it was.'
    }
}
# The presets' earlier names, read as the ones they became (Off is gone: the first preset).
$renamedPresets = @{ base = 'played'; near5 = 'likely'; near20 = 'most'; around = 'likely'; complete = 'most'; none = 'played'; off = 'played' }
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
    Output      = "The size the title renders and lays out its picture for (HLE_OUTPUT), in place of its own 3840x2160: one of its own sizes, all 16:9 (another shape was tried, 3440x1440: the title still shows a 16:9 picture and its scene comes out broken). This screen's size: the largest of them that fits this screen. On a screen of another shape (21:9, 16:10) the picture keeps its 16:9 shape, with black bars beside it. Below 3840x2160 the title lays its interface out too large (menus overlap, seen at 2560x1440): its own 3840x2160, scaled to the screen, keeps it right."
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
    PipelineWait  = "How long a frame may wait in all for pipelines still being made (HLE_PIPELINE_WAIT_MS). Past it, a draw whose pipeline is not made yet is left out of that frame (it shows a frame or more late) instead of the frame waiting on. 500 ms: the program's default. Less: fewer long frames where the title meets new pipelines, more things that show late. Not measured here."
    LibraryDelta  = 'The pipeline library earlier runs saved is kept as it is, and the pipelines a run makes go to a second, small library beside it (HLE_LIBRARY_DELTA): a save no longer writes the whole library (up to 1,352 MB) again for a handful of new pipelines. Off: one library, as before.'
    ShaderPack    = "The shaders' translations in one file a translation key (HLE_SHADER_PACK), checked record by record, in place of a file each: fewer files to open and look for at a start. Off: a file a translation, as before."
    RootShare     = "Pipelines with the same root signature share one (HLE_ROOT_SHARE), so that the root arguments bound stay bound from one pipeline to the next. Off: one for each pipeline, as before."
    Bc7Dictionary = "How the BC7 dictionary entries of the title's packed textures are read (HLE_BC7_DICTIONARY). Read whole is the fix: read as before, every index of those entries landed one pixel early, and so did every block predicted from them (2,101,646 of the title's 2,866,176 BC7 blocks differed from the reference decoder). It changes what the textures look like, not the speed."
    FastBc7       = 'BC7 blocks of packed textures made from indices kept packed in 64-bit fields (HLE_BCPACK_FAST_BC7): the same bytes as the usual way (checked over 4,096 varied records), on a CPU with BMI2 (Ryzen, and Intel Core from 2013 on); elsewhere the usual way runs. Not measured in game.'
    PartlyClamp   = "A placed texture the title has mapped only in part is shown from its first whole level instead of black, and whole again when all of it is there (HLE_PARTLY_CLAMP). Our runs have 4,114 to 4,546 uploads of textures not all mapped. Its slots are made again at each change, which costs CPU time: off until an A/B says how much."
    MipDrop       = "Host copies of the title's placed textures of at least 1024 texels start this many levels lower (HLE_TEXTURE_MIP_DROP; at least two levels are kept): less of the card's memory, blurrier textures. For cards with 8 to 12 GB. Not measured in game."
    F32Denorm     = "How the translated shaders treat 32-bit floats too small for their normal form (HLE_F32_DENORM): as translated (nothing set, as before), flushed to zero, or preserved. Part of the translations: changed, the shaders are translated again at the next start (a few minutes) and the pipelines made again."
    HdrClamp      = "A pixel shader's float colour outputs held in [-65024, 65024], and a NaN made 0 (HLE_HDR_CLAMP), after the NaN guard that is always on: against white or black dots from values past what a 16-bit float target holds. Part of the translations (see Float denormals). Not measured in game."
    LdsBounds     = "A shader's reads of its shared memory past what its header declares read 0, and its writes there are skipped (HLE_LDS_BOUNDS): against a shader that strays and writes over its neighbours' data. Part of the translations (see Float denormals). Never tried in game."
    Counter       = 'A small counter on the picture with frames a second, the 1 % low, frame time and a graph of the last frames, the card busy, its memory, the processor, the RAM and pipelines being made (HLE_HUD). F3 shows and hides it in game, and the next start remembers it (%LOCALAPPDATA%\hle\hud.txt). Shown at the start: always shown first. Hidden: F3 shows it. Off: not drawn at all, F3 does nothing. In both builds; it costs a copy and a draw a frame (well under a millisecond).'
    CounterCorner = 'The corner of the picture the counter sits in (HLE_HUD_CORNER). In the diag build, with the numbers panel shown, a counter at the top left goes below it.'
    CounterSize   = "The counter's size (HLE_HUD_SIZE), on top of its own scaling with the picture's height (1080 lines: normal)."
    CounterStyle  = 'On a dark card: the numbers on a dark, rounded card, readable over any scene. Text only: the numbers with a thin dark rim and nothing behind them (HLE_HUD_CARD=0). Without the graph of the last frames: HLE_HUD_GRAPH=0.'
    TuneSkipWcBack    = "What shaders write to the game's write-combined memory (written by its CPU, never read back) is not fetched back from the card, for buffers of 1 MiB and more (HLE_SKIP_WC_BACK). In-run A/B, 12 pairs: frames 70.1 -> 54.4 ms (-22.9 % median), the submitting thread 55.2 -> 35.8 ms; drives without errors or defects. The biggest single gain. Off only to look for a picture defect."
    TuneCcd           = "On a processor with two core complexes (a Ryzen 9 with 12 or 16 cores), where our threads run (HLE_CCD). Near: the submitting thread and its helpers beside the game's threads, only the list translators on the other complex. All on the other CCD (far): all of ours away from the game. Measured on a 5900X: far against off -3.3 % (17 of 18 pairs); near against far -1.5 % standing (p90 -6.6 %) and -14.8 % driving (p90 -13.7 %). Nothing changes on one complex, an X3D or a CPU with two kinds of cores."
    TuneConstants     = "Renderer ports 1 and 5 (HLE_PORT_CONSTANTS, HLE_PORT_CBV): the game's 174 MB ring of constants read and written by the card where it is, and constant buffers read in place. The submitting thread 76-78 -> 60-63 ms a frame (two runs each). Part of the translations: changed, the shaders are translated again at the next start (a few minutes) and the pipelines made again."
    TuneJournal       = "Renderer port 7 (HLE_PORT_JOURNAL): a round of the heaps' records is asked for when the game submits, so it runs while the submission waits in line. In-run A/B with eight list translators, 10 pairs standing: the submitting thread's wait for the records 6.6 -> 2.4 ms a frame, frames 49.1 -> 46.1 ms (-6.2 %). With four translators it was neutral."
    TuneHeapPass      = "The once-a-frame pass over the heap's buffer views done by the threads that look at them, and most of the next frame's begun when the game's present ends (HLE_HEAP_PASS_WIDE and HLE_HEAP_PASS_EARLY). In-run A/B standing, 9 pairs: frames 44.65 -> 43.2 ms (8 of 9 lower), frame-to-frame unevenness -5.6 ms. Off in Safe."
    TuneGuardLock     = "Renderer port 6 (HLE_PORT_GUARD): the guards' lock shared, each block changed under its own claim, so the game's write faults and the refreshes no longer queue behind one another. In-run A/B: all threads' waits for the lock 26.4 -> 4.0 ms a frame, frames -2.6 % (6 of 7)."
    TuneDescriptors   = "Renderer port 2 (HLE_PORT_DESCRIPTORS): the game's six descriptor stores tell which slots of its view heap they wrote, in place of the whole heap being asked every round. In-run A/B: the heaps' records 27.9 -> 19.3 ms a frame, the submitting thread 55.2 -> 50.9 ms, frames -1.5 % (6 of 7)."
    TuneHighBuffers   = "Renderer port 1 also for the game's buffers above 4 GiB that lie in one stretch (about 80 small ones, 15 MB; HLE_PORT_BUFFERS). The submitting thread's snapshots 4.5 -> 2.6 ms a frame, 10 MB a frame less compared (four runs)."
    TuneSyncInPlace   = "The heaps' descriptor records read where they are and compared with AVX2, in place of a copy of each changed page first (HLE_SYNC_IN_PLACE). In-run A/B, 19 pairs: reading and comparing 4.6 -> 3.3 ms a frame, lower in every pair; frames within the noise."
    TuneTranslators   = "Our threads that translate the game's command lists (HLE_THIN_THREADS). Tuned sizes them to the processor: 8 from 24 logical processors, 4 from 16, 3 from 12, 2 from 8. On 24 with near: eight against four, frames -0.8 % and -3.4 %, p90 -7 % and -9 %. On 16, more than 4 starved the game's own threads. Safe translates on one thread (none of these)."
    TuneTitlePriority = "The game's idle threads (those it asks to run at the lowest priorities) at below normal (HLE_TITLE_PRIORITIES): on 16 threads there are not enough processors for them to wait their turn. Measured on an older line for 20 fps on a 7800X3D; not measured alone here."
    TuneJoinParts     = "How many of the game's submissions go to the card as one (HLE_JOIN_PARTS): fewer calls to the card, a little later. Tuned 16, the base line 8, Safe 1. Measured on an older line; docs/tuning.md calls it worth an A/B on another PC."
    TuneRelay         = "How the card's copies of the game's memory come back (HLE_RELAY). Two stages: a submission waits only for the work that writes what it reads (the walls of the first room drawn in every run with it). One stage: it waits for everything in the air. Off: only if a DXGI device reset appears (docs/tuning.md, When something is wrong)."
    TunePresentPace   = "Even presents (HLE_PRESENT_PACE): the present waits until 92 % of the recent mean time between presents has passed, at most 15 ms, never under 20 ms (videos, menus). The world's frames come in uneven pairs (31 then 45 ms in most of our runs). Written here, not run in game yet: an A/B to try."
    TuneSoftViews     = "The views of the game's page-mapping copies kept in our books and mapped only when touched (HLE_SOFT_VIEWS), in place of a map and an unmap call a page. Two drives: remapping 316 -> 118 ms a second, p99 457 -> 271 ms, time in frames of 250 ms or more 13.3 -> 5.4 %; the median the same. Driving only. Checked: mapped as before and compared (slower, to look for a defect)."
    TuneSections      = "The game's 6.1 GB page pool made of sections instead of one block (HLE_SECTION_MB): Windows walks one list of a section's views under one lock at every map and unmap. Five drives: without it the game's remapping turned 5-15 times slower near the city (one call held 3.2 s, cars without textures); with 256 MB, no slow period. Frames the same."
    TuneInPlace       = "How much of the PC's memory may be locked for windows of the game's memory used in place (HLE_INPLACE_MB; Tuned turns in-place on). 3072 MB measured with 32 GB of RAM; Tuned takes 1536 with 16-31 GB and 768 under 16 (not measured). Lower it if the PC pages. The base line and Safe do not use in-place memory."
    TuneCardBuffers   = "The most card memory for copies of the game's buffers that shaders write (HLE_CARD_BUFFERS_MB). RX7900XTX: 1536 MB. Otherwise the build sizes it by the card's budget: 512 MB up to 12 GiB, 2048 MB for 16 and 20 GB cards, a quarter of the budget from 20 GiB. Forcing much on a 12 GB card can fill its memory."
    TuneWindowsBar    = "The windows (1 MiB copies of the game's memory the card reads) in card memory the CPU maps (resizable BAR), up to this much (HLE_WINDOWS_BAR_MB), none under a card budget of 17 GiB. Drives: the PC's memory pinned for the card 7.7-10.2 -> 4.0-5.3 GB, free RAM at the world's load 0.9-2.0 -> 5.2 GB; frames within the noise. Memory, not speed."
    TunePreludePool   = "One pool of list preludes shared by all lists, handed back when their submission is done, in place of a command allocator (about 1.5 MB, never given back) for each list (HLE_PRELUDE_POOL). Write-combined memory 13.93 -> 12.43 GB; frames +1.6 % (within the 2 % kept). Memory, not speed."
    TuneChunkTrim     = "With the PC's memory short (under 3 GB free), the once-a-second sweep lets go only of the list memory no list took since the last sweep, not of all of it (HLE_CHUNK_TRIM_IDLE). In-run A/B, 10 pairs: the sweep 0.43 -> 0.10 ms a frame, its longest call 19-28 -> 5-12 ms, frames -0.35 ms (8 of 10)."
    TuneListLazy      = "Lists of ours hold a host list only while they record (HLE_LIST_LAZY): about 400 fewer host lists alive, 1-2 MB of the driver's memory each. Frames not compared in a drive yet."
    TuneWindowPool    = "The buffer of a window of the game's memory that goes is kept, and the next window of the same kind and size takes it instead of a new one being made (HLE_WINDOW_POOL_MB, at most 4096). Written here, not run in game yet."
    TuneTextureTurn   = "How often a texture the guard saw unwritten is hashed to check it did not change behind it (HLE_TEXTURE_TURN); hot textures and videos keep every 8th frame. In-run A/B with every 32nd, 11 pairs standing: hashed 17.3 -> 5.5 MB a frame, the submitting thread -1.4 ms, frames -1.1 % (8 of 11). Driving not measured."
    TuneKeepShown     = "What a slot given another texture shows until the new one is made and uploaded (HLE_KEEP_SHOWN). Any kind: the old texture of the same dimension. Same kind: only one of the same kind is kept, others read zeros. Measured once driving: with any kind no grey or missing textures; with same kind a flicker on the road and a car without textures. Nothing: zeros, then a neutral texture."
    TuneShowAfter     = 'A texture new to a slot is shown only once the submission with its upload has finished, a frame later, instead of half-made (HLE_SHOW_AFTER). In every preset.'
    TuneMeshOneDim    = "An indirect mesh draw runs its first count alone, as the console does (HLE_MESH_ONE_DIM): the game's terrain stores its counts as (n, 0, 0), which otherwise ran nothing and beaches and terrain could be shaded black. In every preset."
    TuneNullCopied    = 'The two plain empty views made once and copied where one is wanted, not made in each slot (HLE_NULL_COPIED). Written here, not run in game yet.'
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

# A size's shape as people name it: 16:9, 21:9, 32:9, 16:10, 4:3, or its numbers.
function Get-ShapeName([int]$W, [int]$H) {
    $r = $W / $H
    foreach ($s in @(@('16:9', (16 / 9)), @('21:9', 2.37), @('32:9', (32 / 9)), @('16:10', 1.6), @('4:3', (4 / 3)), @('5:4', 1.25))) {
        if ([math]::Abs($r / $s[1] - 1) -le 0.02) { return $s[0] }
    }
    [string]::Format($en, '{0:0.00}:1', $r)
}

# The title's own sizes (crates\hle-loader\src\resolution.rs, MODES), all 16:9: the only ones it
# takes as its output.
$wideSizes = @('3840x2160', '2560x1440', '1920x1080', '1664x936', '1280x720')

# This screen's size and shape: @{ W; H; Shape }, or $null when not known.
function Get-Screen {
    if ((Get-PcInfo).Screen -notmatch '^(\d+)x(\d+)$') { return $null }
    $w = [int]$Matches[1]
    $h = [int]$Matches[2]
    @{ W = $w; H = $h; Shape = (Get-ShapeName $w $h) }
}

# The largest of the title's sizes that fits this screen.
function Get-ScreenMode {
    $screen = Get-Screen
    if (-not $screen) { return 'title' }
    foreach ($m in $wideSizes) {
        $size = $m -split 'x'
        if ([int]$size[0] -le $screen.W -and [int]$size[1] -le $screen.H) { return $m }
    }
    '1280x720'
}

# The resolutions the window offers: the title's own, the screen's, and its other sizes.
function Get-OutputOptions {
    $mode = Get-ScreenMode
    $list = @(@('title', "the title's own (3840x2160)"),
        @('screen', $(if ($mode -ne 'title') { "this screen's size ($mode)" } else { "the screen's size" })))
    foreach ($m in $wideSizes) { if ($m -ne '3840x2160') { $list += , @($m, $m) } }
    $list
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

# Where this window gets AMD's DLLs into (Get AMD's DLLs), and the first place looked in.
$ffxHome = Join-Path $kept 'fidelityfx'
# AMD's DLLs as AMD publishes them in its own FidelityFX SDK repository (GPUOpen-LibrariesAndSDKs/
# FidelityFX-SDK, tag v2.4.0, folder Kits/FidelityFX/signedbin, and AMD's license beside them): each
# one got here must be these bytes (SHA-256), and each DLL signed by AMD as well.
$ffxSource = 'https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/v2.4.0/Kits/FidelityFX'
$ffxFiles = @(
    @{ From = 'signedbin/amd_fidelityfx_upscaler_dx12.dll'; Name = 'amd_fidelityfx_upscaler_dx12.dll'; Bytes = 57664272
        Sha = 'AAD4FCCCCB29084A655F9A4F9F613BD22C8C03FB4A0F8840148CC6543B4CCACE' }
    @{ From = 'signedbin/amd_fidelityfx_framegeneration_dx12.dll'; Name = 'amd_fidelityfx_framegeneration_dx12.dll'; Bytes = 29679376
        Sha = 'E6843252F58B0341A0D80F6A20BC0D840643EE95BC48C22CAC08745344577BB6' }
    @{ From = 'signedbin/amd_fidelityfx_loader_dx12.dll'; Name = 'amd_fidelityfx_loader_dx12.dll'; Bytes = 39184
        Sha = 'E2191D3C0828BE45EB8AFFD4E3EC0378F2293ADC345B772A7170EDCF3B021ECB' }
    @{ From = 'docs/license.md'; Name = 'AMD-FidelityFX-SDK-license.md'; Bytes = 65770
        Sha = '32357259B965D6A8001E9E508BA60EDA6034027C5923A7D226FFBAFF813C2BFB' }
)
$ffxMB = [int][math]::Round((($ffxFiles | ForEach-Object { $_.Bytes } | Measure-Object -Sum).Sum) / 1MB)

# The copy of the repository a folder lies in ('' if none): the program refuses AMD's DLLs there.
function Get-RepoAbove([string]$Path) {
    try { $at = [IO.Path]::GetFullPath($Path) } catch { return '' }
    for (; $at; $at = Split-Path $at -Parent) {
        if (Test-Path -LiteralPath (Join-Path $at '.hle-root') -PathType Leaf) { return $at }
    }
    ''
}

# AMD's DLLs on this PC, looked for once: where this window gets them, and the folders next to this
# repository's folder, in Downloads and on the desktop (a
# folder of them, or the SDK unpacked there: its Kits\FidelityFX\signedbin); none inside a copy of
# the repository. '' if none.
function Search-FidelityFX {
    $places = @($ffxHome)
    $parents = @((Split-Path $repo -Parent), (Join-Path $env:USERPROFILE 'Downloads'), [Environment]::GetFolderPath('Desktop'))
    foreach ($p in $parents) {
        if ($p) { $places += @(Get-ChildItem -LiteralPath $p -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending | ForEach-Object { $_.FullName }) }
    }
    foreach ($p in $places) {
        foreach ($d in @($p, (Join-Path $p 'Kits\FidelityFX\signedbin'), (Join-Path $p 'signedbin'))) {
            if ((Test-Path -LiteralPath (Join-Path $d 'amd_fidelityfx_upscaler_dx12.dll') -PathType Leaf) -and -not (Get-RepoAbove $d)) { return $d }
        }
    }
    ''
}

# AMD's DLLs: the folder picked, or where the program finds them itself (HLE_FIDELITYFX_DIR,
# fidelityfx_dir in hle.toml), or one found on this PC (Search-FidelityFX). @{ Path; From }.
function Find-FidelityFX($S) {
    if ($S.FidelityFX) { return @{ Path = $S.FidelityFX; From = 'picked' } }
    if ($env:HLE_FIDELITYFX_DIR) { return @{ Path = $env:HLE_FIDELITYFX_DIR; From = 'HLE_FIDELITYFX_DIR' } }
    $dir = Get-ConfigValue (Get-ConfigPath $S) 'fidelityfx_dir'
    if ($dir) { return @{ Path = $dir; From = 'hle.toml' } }
    if ($null -eq $script:ffxFound) { $script:ffxFound = Search-FidelityFX }
    if (-not $script:ffxFound) { return @{ Path = ''; From = '' } }
    $where = $(if ($script:ffxFound -eq $ffxHome) { 'where Get AMD''s DLLs puts them' } else { 'on this PC' })
    @{ Path = $script:ffxFound; From = "found $where" }
}

# Gets AMD's DLLs from AMD's repository into $Into, saying each step with $Say: into a folder of
# their own first, each file checked (its size, its SHA-256 against $ffxFiles, a DLL's signature
# by AMD), and only all of them checked take the place of what $Into held. 0 if got, else 1.
function Get-FidelityFXFromAmd([string]$Into, [scriptblock]$Say) {
    if (Get-Process -Name hle -ErrorAction SilentlyContinue) { & $Say 'Not now: hle.exe is running, and it may hold the DLLs open.'; return 1 }
    $part = "$Into.part"
    $web = $null
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part -Recurse -Force }
        New-Item -ItemType Directory -Force $part | Out-Null
        $web = New-Object Net.WebClient
        $web.Headers['User-Agent'] = 'hle-d3d12-amd start window'
        $i = 0
        foreach ($f in $ffxFiles) {
            $i++
            & $Say ([string]::Format($en, "{0}/{1}: {2} ({3:N1} MB) from AMD's FidelityFX SDK, v2.4.0...", $i, $ffxFiles.Count, $f.Name, ($f.Bytes / 1MB)))
            $to = Join-Path $part $f.Name
            $web.DownloadFile("$ffxSource/$($f.From)", $to)
            $len = (Get-Item -LiteralPath $to).Length
            if ($len -ne $f.Bytes) { throw "$($f.Name) came with $len bytes, not AMD's $($f.Bytes)" }
            $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $to).Hash
            if ($sha -ne $f.Sha) { throw "$($f.Name) is not the file AMD published (its SHA-256 is $sha)" }
            if ($f.Name -like '*.dll') {
                $sig = Get-AuthenticodeSignature -LiteralPath $to
                if ($sig.Status -ne 'Valid' -or -not $sig.SignerCertificate -or $sig.SignerCertificate.Subject -notmatch 'Advanced Micro Devices') {
                    throw "$($f.Name) does not carry AMD's signature (Windows says $($sig.Status))"
                }
            }
        }
        if (Test-Path -LiteralPath $Into) { Remove-Item -LiteralPath $Into -Recurse -Force }
        Move-Item -LiteralPath $part -Destination $Into
        & $Say "Got: $($ffxFiles.Count) files in $Into, the same bytes AMD published, the DLLs signed by AMD. AMD's license is beside them."
        0
    } catch {
        & $Say "Not got: $($_.Exception.Message). Nothing was kept."
        Remove-Item -LiteralPath $part -Recurse -Force -ErrorAction SilentlyContinue
        1
    } finally { if ($web) { $web.Dispose() } }
}

# The cache folder the program uses: HLE_CACHE_DIR, cache_dir in hle.toml (a relative one from the
# repository's folder, where starts run), else %LOCALAPPDATA%\hle\cache, as crates\hle-core\src\config.rs.
function Get-CacheDir($S) {
    $dir = $env:HLE_CACHE_DIR
    if (-not $dir) { $dir = Get-ConfigValue (Get-ConfigPath $S) 'cache_dir' }
    if ($dir) { return $(if ([IO.Path]::IsPathRooted($dir)) { $dir } else { Join-Path $repo $dir }) }
    Join-Path $env:LOCALAPPDATA 'hle\cache'
}

# What emptying the caches removes, in $Dir: the shaders' translations (made again at the next
# start), and the pipeline library with what was made ahead of it (made again by the next start's
# preload). What the title made is kept: the list of its pipelines and shaders, which preload goes
# by and only playing writes again. @(@{ Path; What }).
function Get-CacheParts([string]$Dir) {
    $pipes = Join-Path $Dir 'pipelines'
    $list = @(@{ Path = (Join-Path $Dir 'shaders'); What = 'translations' }, @{ Path = (Join-Path $Dir 'shaders-done.txt'); What = 'translations' })
    foreach ($n in 'host-pipelines.bin', 'host-pipelines.next', 'host-pipelines-delta.bin', 'host-pipelines-delta.next', 'warm-done.txt', 'warm-bad.txt') {
        $list += @{ Path = (Join-Path $pipes $n); What = 'library' }
    }
    @($list | Where-Object { Test-Path -LiteralPath $_.Path })
}

# The bytes and files under $Path (a file or a folder); counted up to 400,000 files.
function Measure-Bytes([string]$Path) {
    $r = @{ Bytes = 0L; Files = 0; More = $false }
    try {
        if (Test-Path -LiteralPath $Path -PathType Leaf) { $r.Bytes = (Get-Item -LiteralPath $Path).Length; $r.Files = 1; return $r }
        foreach ($f in ([IO.DirectoryInfo]::new($Path)).EnumerateFiles('*', [IO.SearchOption]::AllDirectories)) {
            $r.Bytes += $f.Length
            $r.Files++
            if ($r.Files -ge 400000) { $r.More = $true; break }
        }
    } catch { }
    $r
}

function Format-Bytes([double]$Bytes) {
    if ($Bytes -ge 1GB) { [string]::Format($en, '{0:0.0} GB', $Bytes / 1GB) } elseif ($Bytes -ge 1MB) { [string]::Format($en, '{0:0} MB', $Bytes / 1MB) } else { [string]::Format($en, '{0:0} KB', $Bytes / 1KB) }
}

function Resolve-Build($S) {
    if ($S.Build -ne 'auto') { return $S.Build }
    if (-not (Test-Path (Join-Path $repo 'target\diag\hle.exe')) -and (Test-Path (Join-Path $repo 'target\release\hle.exe'))) { 'release' } else { 'diag' }
}

function Resolve-Preset($S) {
    if ($S.Preset -ne 'auto') { return $S.Preset }
    (Get-PcInfo).Preset
}

# What the preset in use has for a Tuning switch, as its first value shows it ('' when no preset
# sets it).
function Get-TuneShown([string]$Key, [string]$Preset) {
    $by = $tuning[$Key].By
    if (-not $by) { return '' }
    $i = [array]::IndexOf(@('RX7900XTX', 'Tuned', 'Safe', 'base'), $Preset)
    if ($i -lt 0) { $i = 1 }
    $v = $by[$i]
    if ($v -is [scriptblock]) { $v = & $v }
    [string]$v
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
        if ($line -notmatch '^\s*([A-Za-z][A-Za-z0-9]*)\s*=(.*)$') { continue }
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
    # The checks (-Smoke) only read.
    if ($Smoke) { return }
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
    # The preset's caches made ahead (only them, without the title: -Warm only).
    $warm = $warmPresets[$S.WarmPreset]
    $a.Warm = $(if ($CachesOnly) { 'only' } elseif ($S.Translate -eq 'always') { 'always' } else { 'auto' })
    $a.WarmMinutes = [int]$warm.Minutes
    if ($warm.Near -gt 0) { $a.WarmNear = [int]$warm.Near }
    $more = @{}
    $output = $(if ($S.Output -eq 'screen') { Get-ScreenMode } else { $S.Output })
    # The smaller console model's own picture is 1920x1080; above it, its scene passes the 720p its
    # memory budgets are made for, and play.ps1 does not start it. The screen's size is at most
    # 1920x1080 there.
    if ($smaller -and $S.Output -eq 'screen' -and $output -match '^(\d+)x(\d+)$' -and ([int]$Matches[1] -gt 1920 -or [int]$Matches[2] -gt 1080)) { $output = '1920x1080' }
    if ($output -ne 'title' -and $output -ne '3840x2160') { $more.HLE_OUTPUT = $output }
    if ($S.RenderScale -ne 'title') { $more.HLE_RENDER_SCALE = $S.RenderScale }
    if ($S.PcControls -eq 'on') { $more.HLE_PC_CONTROLS = '1' }
    if ($S.Panel -eq 'on') { $more.HLE_PANEL = '1' }
    # The Engine page: each switch named only away from the program's own default.
    if ($S.PipelineWait -ne '500') { $more.HLE_PIPELINE_WAIT_MS = $S.PipelineWait }
    foreach ($e in @(@('LibraryDelta', 'HLE_LIBRARY_DELTA'), @('ShaderPack', 'HLE_SHADER_PACK'), @('RootShare', 'HLE_ROOT_SHARE'), @('Bc7Dictionary', 'HLE_BC7_DICTIONARY'))) {
        if ($S[$e[0]] -eq 'off') { $more[$e[1]] = '0' }
    }
    foreach ($e in @(@('FastBc7', 'HLE_BCPACK_FAST_BC7'), @('PartlyClamp', 'HLE_PARTLY_CLAMP'), @('HdrClamp', 'HLE_HDR_CLAMP'), @('LdsBounds', 'HLE_LDS_BOUNDS'))) {
        if ($S[$e[0]] -eq 'on') { $more[$e[1]] = '1' }
    }
    if ($S.MipDrop -ne '0') { $more.HLE_TEXTURE_MIP_DROP = $S.MipDrop }
    if ($S.F32Denorm -ne 'title') { $more.HLE_F32_DENORM = $S.F32Denorm }
    # The resource counter: each named only away from its own default.
    switch ($S.Counter) { 'on' { $more.HLE_HUD = '1' } 'hidden' { $more.HLE_HUD = 'hidden' } 'off' { $more.HLE_HUD = '0' } }
    if ($S.CounterCorner -ne 'top-left') { $more.HLE_HUD_CORNER = $S.CounterCorner }
    if ($S.CounterSize -ne '1') { $more.HLE_HUD_SIZE = $S.CounterSize }
    if ($S.CounterStyle -like 'text*') { $more.HLE_HUD_CARD = '0' }
    if ($S.CounterStyle -like '*-nograph') { $more.HLE_HUD_GRAPH = '0' }
    # Tuning: each switch named only away from its first value (play.ps1 puts -More over the preset's).
    foreach ($k in $tuning.Keys) {
        $v = [string]$S[$k]
        if ($v -eq $options[$k][0][0]) { continue }
        $value = $(if ($v -eq 'on') { '1' } elseif ($v -eq 'off') { '0' } else { $v })
        foreach ($name in $tuning[$k].Vars) { $more[$name] = $value }
    }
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
    if (-not $Path) { return New-Check 'warn' "Not found: only FSR and frame generation need them. Get AMD's DLLs (Paths) fetches them from AMD, or pick their folder." }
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
    $math = @($translationKeys | Where-Object { $S[$_] -ne $options[$_][0][0] })
    if ($math.Count) { $w += "Engine, shader math changed: the shaders' key changes with it; the next start translates them again (a few minutes) and makes the pipelines again." }
    if ($S.MipDrop -ne '0') { $w += "Engine, textures $($S.MipDrop) level(s) less: blurrier textures, less of the card's memory." }
    if ($S.TuneConstants -ne 'preset' -and $S.TuneConstants -ne (Get-TuneShown 'TuneConstants' (Resolve-Preset $S))) {
        $w += "Tuning, constants read in place changed: part of the shaders' translations; the next start translates them again (a few minutes)."
    }
    $tuned = @($tuning.Keys | Where-Object { $S[$_] -ne $options[$_][0][0] })
    if ($tuned.Count) { $w += "Tuning: $($tuned.Count) switch(es) set by hand over the preset's; its measured numbers no longer hold as they are." }
    $asked = (Get-PlayArgs $S $false).More
    $size = $(if ($asked -and $asked.HLE_OUTPUT) { $asked.HLE_OUTPUT } else { '' })
    if ($size -and $wideSizes -notcontains $size) {
        $w += "Resolution $size (More): not one of the title's sizes (all 16:9): the program leaves the title's own 3840x2160."
    } elseif ($size -and -not $smaller) {
        $w += "Resolution ${size}: below 3840x2160 the title lays its interface out too large (menus overlap). The title's own 3840x2160, scaled to the screen, keeps it right."
    }
    $preset = $warmPresets[$S.WarmPreset]
    if ($preset.Mark -eq 'experimental') { $w += "Made ahead, $($preset.Name): experimental (whether making these ahead makes the title make others again is being measured)." }
    if ($S.WarmPreset -eq 'all') { $w += 'Made ahead, All: the first start makes every pipeline the title made (about an hour, estimated) before the title; Preload now does it without starting it.' }
    if ($S.Panel -eq 'on' -and $build -ne 'diag') { $w += 'The numbers panel is in the diag build only.' }
    if ($memory -and $memory.Short) { $w += $memory.Short }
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

# The resolutions this screen allows (a kept one it does not is left at the default).
$options.Output = @(Get-OutputOptions)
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
if ($GetFidelityFX) {
    # Each step said as it happens, in the -Log file the window reads (and here).
    $sayStep = {
        param([string]$Text)
        Write-Host $Text
        if ($Log) { [IO.File]::AppendAllText($Log, $Text + "`r`n", (New-Object Text.UTF8Encoding $false)) }
    }
    exit (Get-FidelityFXFromAmd $ffxHome $sayStep)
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
    if ($P.Off) { return @{ Short = 'Nothing is made ahead (-Warm off).'; Long = 'Nothing is made ahead of the start (-Warm off, from More settings): every new pipeline is made in game, a stutter each.'; Level = 'warn' } }
    # The parts as play.ps1 names them, in words.
    $words = @{ drawn = 'met before'; heavy = 'slow ones'; near = $(if ($script:s.WarmPreset -eq 'all') { 'others' } else { 'likely next' }) }
    $name = { param($k) if ($words.ContainsKey($k)) { $words[$k] } else { $k } }
    $all = @($P.Parts.Keys | ForEach-Object { [string]::Format($en, '{0}: {1:N0} of {2:N0} still to make', (& $name $_), $P.Parts[$_][0], $P.Parts[$_][1]) }) -join '; '
    if ($P.Ready) { return @{ Short = 'All made: nothing missing.'; Long = "Everything this preset makes is made: the shaders, and $all."; Level = 'ok' } }
    $what = @($P.Parts.Keys | Where-Object { $P.Parts[$_][0] -gt 0 } | ForEach-Object { [string]::Format($en, '{0:N0} {1}', $P.Parts[$_][0], (& $name $_)) })
    if ($P.Shaders -ne 'ready') { $what = @('the shaders') + $what }
    $time = $(if ($P.Estimate -ge 0) { "about $(Format-Seconds $P.Estimate)" } else { 'time not known' })
    $lost = $(if ($P.Lost) { " The driver's cache was emptied (a new driver?): what it lost is made again." } else { '' })
    @{ Short = "Still to make: $($what -join ', '); $time."; Long = "Still to make: $($what -join ', ') ($time, estimated).$lost Preload now makes only those, without starting the game. In all: $all."; Level = 'warn' }
}

# ---------------------------------------------------------------------------
# The page file (the Memory page). What the title commits on this PC at its peak is estimated before
# any start from the card's memory (41-44 GB measured with a 24 GB card, 1.33-1.44 GB more for each
# GB of the card it fills, 6 GB less on the smaller console model at the peak); with what the PC
# commits without it and 6 GB kept free (the layer's memory pressure starts at 4 GB left and cuts
# textures from 1.5 GB: crates\hle-gpu\src\residency.rs), less the RAM, that is the page file it
# wants. Each start of this window that runs the title is measured too: the PC's commit every second,
# and the layer's own lines in the start's output; the most a start needed holds over the estimate
# when it is larger. Kept in %LOCALAPPDATA%\hle\memory.ini. Setting it is scripts\pagefile.ps1 -Set
# with these sizes (Windows asks for administrator rights).
$memoryFile = Join-Path $kept 'memory.ini'
$memoryMargin = 6
$pagefileScript = Join-Path $PSScriptRoot 'pagefile.ps1'

# The PC's commit now, in bytes: in use, the limit (the RAM and the page files), the RAM. $null if
# not known.
function Get-Commit {
    if ($null -eq $script:commitReady) {
        try {
            Add-Type -Namespace HleStart -Name Mem -MemberDefinition (
                '[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)] public struct Info { public uint cb; ' +
                'public System.UIntPtr CommitTotal, CommitLimit, CommitPeak, PhysicalTotal, PhysicalAvailable, SystemCache, KernelTotal, KernelPaged, KernelNonpaged, PageSize; ' +
                'public uint HandleCount, ProcessCount, ThreadCount; }' +
                '[System.Runtime.InteropServices.DllImport("psapi.dll")] public static extern bool GetPerformanceInfo(out Info info, uint size);')
            $script:commitReady = $true
        } catch { $script:commitReady = $false }
    }
    if (-not $script:commitReady) { return $null }
    $i = New-Object HleStart.Mem+Info
    if (-not [HleStart.Mem]::GetPerformanceInfo([ref]$i, [uint32][Runtime.InteropServices.Marshal]::SizeOf($i))) { return $null }
    $page = [double]$i.PageSize.ToUInt64()
    @{ Used = $i.CommitTotal.ToUInt64() * $page; Limit = $i.CommitLimit.ToUInt64() * $page; Ram = $i.PhysicalTotal.ToUInt64() * $page }
}

# The card's own memory in GB: the largest the display drivers write down (a 64-bit value;
# Win32_VideoController's is at most 4 GB). 0 if not known.
function Get-CardMemoryGB {
    if ($null -ne $script:cardGB) { return $script:cardGB }
    $most = 0.0
    $class = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
    foreach ($key in @(Get-ChildItem -LiteralPath $class -ErrorAction SilentlyContinue)) {
        try {
            $v = (Get-ItemProperty -LiteralPath $key.PSPath -Name 'HardwareInformation.qwMemorySize' -ErrorAction Stop).'HardwareInformation.qwMemorySize'
            if ($v -is [byte[]]) { $v = [BitConverter]::ToUInt64($v, 0) }
            if ($v) { $most = [math]::Max($most, [double]$v / 1GB) }
        } catch { }
    }
    $script:cardGB = [int][math]::Round($most)
    $script:cardGB
}

function Read-MemoryKept {
    $k = @{}
    if (Test-Path -LiteralPath $memoryFile -PathType Leaf) {
        foreach ($line in [IO.File]::ReadAllLines($memoryFile)) { if ($line -match '^\s*([A-Za-z]+)\s*=(.*)$') { $k[$Matches[1]] = $Matches[2].Trim() } }
    }
    $k
}

function Save-MemoryKept($K) {
    New-Item -ItemType Directory -Force $kept | Out-Null
    $lines = @("# What the start window found of the memory its starts took (scripts\launcher.ps1, Memory page).")
    foreach ($key in @($K.Keys | Sort-Object)) { $lines += "$key=$($K[$key])" }
    [IO.File]::WriteAllText("$memoryFile.new", ($lines -join "`r`n") + "`r`n", (New-Object Text.UTF8Encoding $false))
    Move-Item -LiteralPath "$memoryFile.new" -Destination $memoryFile -Force
}

function Get-KeptNumber($K, [string]$Key) {
    $v = 0.0
    if ($K[$Key] -and [double]::TryParse([string]$K[$Key], [Globalization.NumberStyles]::Float, $en, [ref]$v)) { $v } else { 0.0 }
}

# What the title commits at its peak on this PC, GB, estimated from the card's memory (taken as 16 GB
# when not known, and as 8 to 24 GB: the cards measured or estimated).
function Get-TitleCommitGB($S) {
    $card = Get-CardMemoryGB
    if (-not $card) { $card = 16 }
    $gb = 9.4 + 1.44 * [math]::Min(24, [math]::Max(8, $card))
    if ($S.Console -eq 'series-s') { $gb -= 6 }
    [math]::Round($gb, 1)
}

# The page file this PC wants, GB: @{ RamGB; BaseGB; TitleGB; EstimateGB; MeasuredGB; PageGB; MaxGB;
# From }. The PC's own commit is the one now when the title is not running, else the one kept.
function Get-PageNeed($S) {
    $now = Get-Commit
    $saved = Read-MemoryKept
    $ramGB = $(if ($now) { $now.Ram / 1GB } else { [double](Get-PcInfo).RamGB })
    $running = [bool](Get-Process -Name hle -ErrorAction SilentlyContinue)
    $baseGB = $(if ($now -and -not $running) { $now.Used / 1GB } else { Get-KeptNumber $saved 'BaseGB' })
    if (-not $baseGB) { $baseGB = 8.0 }
    $title = Get-TitleCommitGB $S
    $estimate = [int][math]::Max(0, [math]::Ceiling($baseGB + $title + $memoryMargin - $ramGB))
    $measured = [int][math]::Ceiling((Get-KeptNumber $saved 'NeedGB'))
    $page = [math]::Max($estimate, $measured)
    $max = $(if ($page -gt 0) { [int][math]::Max($page, [math]::Min([math]::Ceiling($page * 1.5), [math]::Ceiling(3 * $ramGB))) } else { 0 })
    @{ RamGB = $ramGB; BaseGB = $baseGB; TitleGB = $title; EstimateGB = $estimate; MeasuredGB = $measured; PageGB = $page; MaxGB = $max
        From = $(if ($measured -gt $estimate) { 'measured' } else { 'estimated' })
    }
}

# The memory of the start of this window under way, every second while the title runs (hle.exe at
# 4 GB or more of its own: the caches made ahead are hle.exe too, much smaller); when it ended, what it
# found (Complete-MemoryRun). Starts that only make the caches ahead are not measured.
$memory = @{ Run = $null; Need = $null; Short = ''; Set = $null }
# The Engine page's caches as last looked at (Update-CachePage): the folder, what emptying removes.
$cache = @{ Dir = ''; Parts = @() }
function Update-Memory {
    $mine = $null -ne $script:started -and -not $script:started.HasExited
    if ($mine -and -not $bar.CachesOnly) {
        $game = @(Get-Process -Name hle -ErrorAction SilentlyContinue)
        $private = [double](($game | Measure-Object PrivateMemorySize64 -Sum).Sum)
        $now = $(if ($game.Count) { Get-Commit } else { $null })
        if ($now) {
            if (-not $memory.Run) { $memory.Run = @{ Began = Get-Date; Last = Get-Date; PeakUsed = 0.0; LimitAtPeak = 0.0; LeastLeft = [double]::MaxValue; PeakGame = 0.0; Samples = 0 } }
            $r = $memory.Run
            if ($now.Used -gt $r.PeakUsed) { $r.PeakUsed = $now.Used; $r.LimitAtPeak = $now.Limit }
            $r.LeastLeft = [math]::Min($r.LeastLeft, $now.Limit - $now.Used)
            $r.PeakGame = [math]::Max($r.PeakGame, $private)
            if ($private -ge 4GB) { $r.Samples++ }
            $r.Last = Get-Date
        }
    } elseif ($memory.Run -and -not $mine) {
        Complete-MemoryRun
    }
}

# What a start found, kept: its peak, the least left, the page file it needed, the layer's words in
# its output. A start with less than a minute of the title running says nothing.
function Complete-MemoryRun {
    $r = $memory.Run
    $memory.Run = $null
    if (-not $r -or $r.Samples -lt 60) { return }
    $now = Get-Commit
    $ramGB = $(if ($now) { $now.Ram / 1GB } else { [double](Get-PcInfo).RamGB })
    $peakGB = $r.PeakUsed / 1GB
    $leftGB = $r.LeastLeft / 1GB
    $needGB = [int][math]::Max(0, [math]::Ceiling($peakGB + $memoryMargin - $ramGB))
    $pressure = 0
    $critical = -1
    $ranOut = $false
    $read = $false
    if ($out.File -and (Test-Path -LiteralPath $out.File) -and (Get-Item -LiteralPath $out.File).Length -lt 400MB) {
        try {
            $read = $true
            foreach ($m in @(Select-String -LiteralPath $out.File -SimpleMatch -Pattern 'host memory pressure: limiting', 'passes cut by a host-RAM cap', '0x8007000E')) {
                $line = $m.Line -replace "$([char]27)\[[0-9;]*m", ''
                if ($line -like '*host memory pressure: limiting*') { $pressure++ }
                elseif ($line -match 'passes cut by a host-RAM cap (\d+) critical') { $critical = [int]$Matches[1] }
                elseif ($line -notlike 'page file:*') { $ranOut = $true }
            }
        } catch { $read = $false }
    }
    $saved = Read-MemoryKept
    $saved.LastWhen = $r.Began.ToString('yyyy-MM-dd HH:mm', $en)
    $saved.LastMinutes = [string][int](($r.Last - $r.Began).TotalMinutes)
    $saved.LastPeakGB = [string]::Format($en, '{0:0.0}', $peakGB)
    $saved.LastLimitGB = [string]::Format($en, '{0:0.0}', $r.LimitAtPeak / 1GB)
    $saved.LastLeftGB = [string]::Format($en, '{0:0.0}', $leftGB)
    $saved.LastGameGB = [string]::Format($en, '{0:0.0}', $r.PeakGame / 1GB)
    $saved.LastPressure = $(if ($read) { [string]$pressure } else { '' })
    $saved.LastCritical = $(if ($read) { [string]$critical } else { '' })
    $saved.LastOutOfMemory = $(if ($ranOut) { 'yes' } else { 'no' })
    $saved.LastNeedGB = [string]$needGB
    $saved.NeedGB = [string][int][math]::Max($needGB, (Get-KeptNumber $saved 'NeedGB'))
    $saved.Runs = [string]([int](Get-KeptNumber $saved 'Runs') + 1)
    try { Save-MemoryKept $saved } catch { }
    if ($script:shown) { Update-MemoryPage }
}

# ---------------------------------------------------------------------------
# The window: dark, six pages chosen by the tabs at its top.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
# The page file's own functions (Get-PageState, Get-PageFiles, Get-PageVerdict, Format-PageFiles).
. $pagefileScript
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
# What the first value of each Tuning switch shows: the preset's, with its value (Update-View).
$tuneShown = @{}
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
# Getting AMD's DLLs (Start-FidelityFXGet): its process and the file it tells its steps in; whether
# Start asked for it (Start then says it may be pressed again).
$ffxGet = @{ Proc = $null; File = ''; FromStart = $false }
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
    $text = [string]$this.Items[$e.Index]
    # A Tuning switch's first value: the preset's, with what the preset in use has (Update-View).
    if ($e.Index -eq 0 -and $tuneShown[$this.Name]) { $text = $tuneShown[$this.Name] }
    [Windows.Forms.TextRenderer]::DrawText($e.Graphics, $text, $this.Font, $area,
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
# does (52 high with the line, 34 without). -NameWidth and -BoxWidth size the name and the box (the
# box reaches the card's right edge by default); -HintRight puts the line right of the box, in one
# row 30 high (the Tuning page's list).
function Add-Choice($Card, [int]$Y, [string]$Key, [string]$Text, [string]$Hint, [scriptblock]$Idle = $null, [switch]$NoHint,
    [int]$NameWidth = 136, [int]$BoxWidth = 0, [switch]$HintRight) {
    $name = New-Label $Card 16 ($Y + 4) $NameWidth 20 $Text $c.Muted
    $boxX = 20 + $NameWidth
    $box = New-Object Windows.Forms.ComboBox -Property @{ DropDownStyle = 'DropDownList'; FlatStyle = 'Flat'; DrawMode = 'OwnerDrawFixed'
        ItemHeight = 20; Location = [Drawing.Point]::new($boxX, $Y); Size = [Drawing.Size]::new($(if ($BoxWidth) { $BoxWidth } else { $Card.Width - $boxX - 16 }), 26)
        BackColor = $c.Input; ForeColor = $c.Text; Font = $fonts.Body; Tag = $Idle; Name = $Key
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
    # (Right of the box, it leaves room for the list's scroll bar.)
    if ($HintRight) { $hints[$Key] = New-Label $Card ($box.Right + 14) ($Y + 5) ($Card.Width - $box.Right - 50) 18 $Hint $c.Muted $fonts.Small }
    elseif (-not $NoHint) { $hints[$Key] = New-Label $Card $boxX ($Y + 29) ($Card.Width - $boxX - 16) 18 $Hint $c.Muted $fonts.Small }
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
        $name = New-Label $tile 12 3 96 18 $w.Name $c.Text $fonts.Tab
        # Recommended, experimental or long, beside the name.
        $flag = New-Label $tile 108 5 76 16 $w.Mark $(switch ($w.Mark) { 'experimental' { $c.Warn } 'recommended' { $c.Good } default { $c.Muted } }) $fonts.Small
        $time = New-Label $tile 184 4 ($tile.Width - 192) 18 $w.Time $c.Muted $fonts.Small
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
    $screenInfo = Get-Screen
    $outSize = $(if ($S.Output -eq 'screen') { Get-ScreenMode } elseif ($S.Output -eq 'title') { '3840x2160' } else { $S.Output })
    $otherShape = $screenInfo -and $outSize -match '^(\d+)x(\d+)$' -and [math]::Abs(([int]$Matches[1] / [int]$Matches[2]) / ($screenInfo.W / $screenInfo.H) - 1) -gt 0.005
    $hints['Output'].Text = $(if ($smaller) { "The title's own here: 1920x1080, the most." }
        elseif (-not $screenInfo) { 'This screen: not known.' }
        elseif ($otherShape) { "This screen: $screen ($($screenInfo.Shape)); another shape: black bars beside it." }
        else { "This screen: $screen ($($screenInfo.Shape))." })
    $hints['Fsr'].Text = $(if ($ffx.Path) { "AMD's DLLs: $($ffxCheck.Text)" } else { "AMD's DLLs not found: Get AMD's DLLs (Paths)." })
    $hints['Fsr'].ForeColor = $(if ($S.Fsr -eq 'off' -and -not $smaller) { $c.Muted } elseif ($ffx.Path) { Get-LevelColor $ffxCheck.Level } else { $c.Warn })
    $hints['FrameGen'].Text = $(if ($S.Fsr -ne 'off') { 'Never together with AFMF in AMD Software.' } elseif ($smaller) { 'With FSR quality on the smaller model.' } else { 'Needs FSR: off without it.' })
    $hints['FrameGen'].ForeColor = $(if ($S.FrameGen -eq 'on' -and $S.Fsr -eq 'off' -and -not $smaller) { $c.Warn } else { $c.Muted })
    $hints['RenderScale'].Text = $(if ($smaller) { 'Not used on the smaller model.' } elseif ($S.Fsr -eq 'off') { "The title's own upscaler; tried at 1.0 only." } else { 'Not used with FSR.' })
    foreach ($k in 'FsrVersion', 'FrameGen', 'RenderScale') { $boxes[$k].Invalidate() }
    # Tuning: each first value with what the preset in use has.
    foreach ($k in $tuning.Keys) {
        $has = Get-TuneShown $k $preset
        $first = $(if ($has) { "the preset's: $has" } else { [string]$boxes[$k].Items[0] })
        if ($tuneShown[$k] -ne $first) { $tuneShown[$k] = $first; $boxes[$k].Invalidate() }
    }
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
                $f.Text.Text = $(if ($b.SelectedIndex -eq 0 -and $tuneShown[$k]) { $tuneShown[$k] } else { [string]$b.Text })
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
    $getting = $null -ne $ffxGet.Proc -and -not $ffxGet.Proc.HasExited
    $startButton.Enabled = -not ($mine -or $other -or $counting -or $getting -or $script:blocked)
    $ffxGetButton.Enabled = -not ($mine -or $other -or $getting)
    $clearButton2.Enabled = -not ($mine -or $other) -and $cache.Parts.Count -gt 0
    $prepareButton.Enabled = $startButton.Enabled
    $stopButton.Enabled = $mine
    $outputTab = $(if ($mine) { 'Output (live)' } else { 'Output' })
    if ($tabs[5].Text -ne $outputTab) { $tabs[5].Text = $outputTab }
    $ended = $(if ($null -ne $script:endedAt) {
            "ended at $($script:endedAt.ToString('HH:mm:ss', $en)) after $(Format-Seconds ($script:endedAt - $script:startedAt).TotalSeconds)$(if ($null -ne $script:exitCode) { ", exit code $($script:exitCode)" })"
        } else { '' })
    $text = $(if ($mine) { "Started at $($script:startedAt.ToString('HH:mm:ss', $en)): what applies at a start is locked until it ends; its output is on the Output page." }
        elseif ($getting) { "Getting AMD's DLLs (Paths)..." }
        elseif ($counting) { 'Counting what is missing of the caches made ahead (after a restart the driver reads its cache first)...' }
        elseif ($other) { 'hle.exe is running (another start): one start at a time.' }
        elseif ($script:blocked) { "Start waits for $($script:blocked)." }
        elseif ($ended) { "The last start $ended." }
        else { "Ready. The choices are kept in $Settings." })
    if ($status.Text -ne $text) { $status.Text = $text }
    $outText = $(if ($mine) { "Running since $($script:startedAt.ToString('HH:mm:ss', $en))$(if ($out.File) { ': ' + $out.File })" }
        elseif ($ended) { "The start $ended$(if ($out.File -and -not $out.Temp) { '; kept in ' + $out.File })." }
        else { 'Nothing started yet: Start or Preload now (Play) show their output here.' })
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
        $made = $(if ($bar.Seen) { "Made in $(Format-Seconds ($bar.All + ($bar.Done - $bar.At).TotalSeconds))" } else { 'Nothing to make: all was ready' })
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
    # FSR or frame generation asked for and AMD's DLLs nowhere: offered once, before the start (the
    # title keeps its own upscaler without them).
    if (-not $CachesOnly -and $script:s.Fsr -ne 'off' -and -not (Find-FidelityFX $script:s).Path) {
        $text = "FSR needs AMD's FidelityFX DLLs for PC, and none were found on this PC. Get them now from AMD's own FidelityFX SDK repository on GitHub (v2.4.0, about $ffxMB MB)? Each file is checked against the bytes AMD published and AMD's signature; AMD's license comes with them. Not now: the title starts with its own upscaler."
        if (Confirm-Dark $text "Get them" 'Not now') {
            Start-FidelityFXGet $true
            return
        }
    }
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

# Gets AMD's DLLs in the background (launcher.ps1 -GetFidelityFX), its steps shown on the Paths
# page as they come; it asks first unless Start just asked ($Asked).
function Start-FidelityFXGet([bool]$Asked) {
    if ($null -ne $ffxGet.Proc -and -not $ffxGet.Proc.HasExited) { return }
    if (Get-Process -Name hle -ErrorAction SilentlyContinue) {
        Set-Text $ffxGetText 'Not while hle.exe runs: it may hold the DLLs open.' $c.Warn
        return
    }
    if (-not $Asked) {
        $text = "Get AMD's FidelityFX DLLs for PC from AMD's own FidelityFX SDK repository on GitHub (GPUOpen-LibrariesAndSDKs/FidelityFX-SDK, v2.4.0): the upscaler, frame generation, AMD's loader and AMD's license, about $ffxMB MB, into $ffxHome? Each file is checked against the bytes AMD published and AMD's signature, and kept only if all are right. AMD's license applies to them."
        if (-not (Confirm-Dark $text 'Get them' 'Not now')) { return }
    }
    $ffxGet.FromStart = $Asked
    $ffxGet.File = Join-Path ([IO.Path]::GetTempPath()) "hle-launcher-fidelityfx-$PID.txt"
    Remove-Item -LiteralPath $ffxGet.File -ErrorAction SilentlyContinue
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$self`"", '-GetFidelityFX', '-Settings', "`"$Settings`"", '-Log', "`"$($ffxGet.File)`"")
    try {
        $ffxGet.Proc = Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -WorkingDirectory $repo -WindowStyle Hidden -PassThru
        $null = $ffxGet.Proc.Handle
        Set-Text $ffxGetText "Getting them from AMD ($ffxMB MB)..." $c.Muted
    } catch { Set-Text $ffxGetText "Not started: $($_.Exception.Message)" $c.Bad }
    Update-Status
}

function Update-FidelityFXGet {
    $p = $ffxGet.Proc
    if ($null -eq $p) { return }
    $lines = @()
    if ($ffxGet.File -and (Test-Path -LiteralPath $ffxGet.File)) {
        try { $lines = @([IO.File]::ReadAllLines($ffxGet.File) | Where-Object { $_.Trim() }) } catch { }
    }
    if (-not $p.HasExited) {
        if ($lines.Count) { Set-Text $ffxGetText $lines[-1] $c.Muted }
        return
    }
    $ffxGet.Proc = $null
    Remove-Item -LiteralPath $ffxGet.File -ErrorAction SilentlyContinue
    $code = $(try { $p.ExitCode } catch { 1 })
    $last = $(if ($lines.Count) { $lines[-1] } else { "Ended (exit code $code)." })
    if ($code -eq 0 -and $ffxGet.FromStart) { $last += ' Press Start.' }
    Set-Text $ffxGetText $last $(if ($code -eq 0) { $c.Good } else { $c.Bad })
    $tips.SetToolTip($ffxGetText, ($lines -join "`r`n"))
    # Looked for again: the folder they went to is the first place.
    $script:ffxFound = $null
    Update-View
}

# The Engine page's caches as they are now: the folder, the translations, the library, what is kept.
function Update-CachePage {
    $form.Cursor = [Windows.Forms.Cursors]::WaitCursor
    try {
        $dir = Get-CacheDir $script:s
        $cache.Dir = $dir
        Set-Fact 'CacheDir' $dir $(if (Test-Path -LiteralPath $dir) { $c.Text } else { $c.Muted })
        $parts = @(Get-CacheParts $dir)
        $sum = @{ translations = @{ Bytes = 0L; Files = 0; More = $false }; library = @{ Bytes = 0L; Files = 0; More = $false } }
        foreach ($part in $parts) {
            $m = Measure-Bytes $part.Path
            $sum[$part.What].Bytes += $m.Bytes; $sum[$part.What].Files += $m.Files; $sum[$part.What].More = $sum[$part.What].More -or $m.More
        }
        $say = { param($x) if ($x.Files) { [string]::Format($en, '{0}, {1:N0}{2} files', (Format-Bytes $x.Bytes), $x.Files, $(if ($x.More) { '+' } else { '' })) } else { 'none' } }
        Set-Fact 'CacheShaders' (& $say $sum.translations) $c.Text
        Set-Fact 'CachePipes' (& $say $sum.library) $c.Text
        $book = @('known-pipelines.bin', 'known-shaders.bin' | ForEach-Object { Join-Path $dir "pipelines\$_" } | Where-Object { Test-Path -LiteralPath $_ })
        $bookBytes = 0L
        foreach ($b in $book) { $bookBytes += (Get-Item -LiteralPath $b).Length }
        Set-Fact 'CacheBook' $(if ($book.Count) { "$(Format-Bytes $bookBytes): kept when the caches are emptied" } else { 'none yet: written as the title plays' }) $c.Muted
        $cache.Parts = $parts
        $clearButton2.Enabled = $parts.Count -gt 0
    } finally { $form.Cursor = [Windows.Forms.Cursors]::Default }
}

# Empties the caches that are made again by themselves (Get-CacheParts), after asking; not while
# a start runs.
function Clear-Caches {
    $running = ($null -ne $script:started -and -not $script:started.HasExited) -or [bool](Get-Process -Name hle -ErrorAction SilentlyContinue)
    if ($running) { Set-Text $cacheText 'Not while a start or hle.exe runs.' $c.Warn; return }
    Update-CachePage
    if (-not $cache.Parts.Count) { Set-Text $cacheText 'Nothing to empty.' $c.Muted; return }
    $text = "Empty the caches in $($cache.Dir)? The shaders' translations ($($facts['CacheShaders'].Text)) and the pipeline library ($($facts['CachePipes'].Text)) go. The next start translates the shaders again (a few minutes) and its preload makes the pipelines again from the list of those the title made, which is kept. AMD's driver keeps its own cache. For a cache that went bad, or after trying settings of the shaders."
    if (-not (Confirm-Dark $text 'Empty them' 'Keep them')) { return }
    $failed = @()
    foreach ($part in $cache.Parts) {
        try { Remove-Item -LiteralPath $part.Path -Recurse -Force -ErrorAction Stop } catch { $failed += (Split-Path $part.Path -Leaf) }
    }
    Set-Text $cacheText $(if ($failed.Count) { "Not all emptied (in use?): $($failed -join ', ')." } else { 'Emptied: the next start makes them again.' }) $(if ($failed.Count) { $c.Warn } else { $c.Good })
    Update-CachePage
    Start-Plan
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
    # As tall as the text needs (at least the three lines it always had).
    $high = [math]::Max(60, [Windows.Forms.TextRenderer]::MeasureText($Text, $fonts.Body, [Drawing.Size]::new(400, 0), [Windows.Forms.TextFormatFlags]'WordBreak').Height + 6)
    $ask = New-Object Windows.Forms.Form -Property @{ Text = 'hle-d3d12-amd'; StartPosition = 'CenterParent'; FormBorderStyle = 'FixedDialog'
        MaximizeBox = $false; MinimizeBox = $false; ShowInTaskbar = $false; ClientSize = [Drawing.Size]::new(440, 90 + $high)
        BackColor = $c.Card; ForeColor = $c.Text; Font = $fonts.Body
    }
    $null = New-Label $ask 20 20 400 $high $Text $c.Text $fonts.Body
    $yesButton = New-Button $ask 20 (36 + $high) 190 36 $Yes
    $noButton = New-Button $ask 230 (36 + $high) 190 36 $No $true
    $yesButton.DialogResult = [Windows.Forms.DialogResult]::Yes
    $noButton.DialogResult = [Windows.Forms.DialogResult]::No
    $ask.AcceptButton = $noButton
    $ask.CancelButton = $noButton
    $ask.Add_HandleCreated({ try { $on = 1; [void][HleStart.Win]::DwmSetWindowAttribute($this.Handle, 20, [ref]$on, 4) } catch { } })
    $answer = $ask.ShowDialog($form)
    $ask.Dispose()
    $answer -eq [Windows.Forms.DialogResult]::Yes
}

# The Memory page as things stand: this PC, its page files, what it wants and why, what the last
# start measured. Also what Get-Warnings says of it.
function Update-MemoryPage {
    $form.Cursor = [Windows.Forms.Cursors]::WaitCursor
    try {
        $S = $script:s
        $need = Get-PageNeed $S
        $memory.Need = $need
        $state = $null
        $files = @()
        try { $state = Get-PageState; $files = @(Get-PageFiles $state) } catch { $state = $null }
        $saved = Read-MemoryKept
        $running = [bool](Get-Process -Name hle -ErrorAction SilentlyContinue)
        if (-not $running) {
            $saved.BaseGB = [string]::Format($en, '{0:0.0}', $need.BaseGB)
            try { Save-MemoryKept $saved } catch { }
        }
        $now = Get-Commit
        $card = Get-CardMemoryGB
        $f1 = { param($v) [string]::Format($en, '{0:0.0}', $v) }
        Set-Fact 'MemRam' ([string]::Format($en, '{0:0} GB', $need.RamGB)) $c.Text
        Set-Fact 'MemCard' $(if ($card) { "$card GB" } else { 'not known: taken as 16 GB' }) $c.Text
        Set-Fact 'MemFiles' $(if ($state) { Format-PageFiles $files } else { 'not known' }) $c.Text
        Set-Fact 'MemLimit' $(if ($now) { "$(& $f1 ($now.Limit / 1GB)) GB: the RAM and the page files" } else { 'not known' }) $c.Text
        Set-Fact 'MemUsed' $(if ($now) { "$(& $f1 ($now.Used / 1GB)) GB$(if ($running) { ', hle.exe running' } else { ', the title not running' })" } else { 'not known' }) $c.Text
        $why = $(if ($need.From -eq 'measured') { "Measured: a start made here needed $($need.MeasuredGB) GB (estimated: $($need.EstimateGB) GB)." }
            else { "Estimated: the title commits about $(& $f1 $need.TitleGB) GB at its peak with a $(if ($card) { $card } else { 16 }) GB card, this PC $(& $f1 $need.BaseGB) GB without it, and $memoryMargin GB are kept free; less the $([math]::Round($need.RamGB)) GB of RAM. A start made here measures it." })
        if ($need.PageGB -le 0) {
            Set-Text $memAsk 'None needed' $c.Good
            Set-Text $memWhy $why $c.Muted
            Set-Text $memNow 'The RAM holds it all: the page file can stay as it is.' $c.Good
            $memory.Short = ''
            $memSetButton.Enabled = $false
        } else {
            Set-Text $memAsk "$($need.PageGB) GB, up to $($need.MaxGB) GB" $c.Text
            Set-Text $memWhy $why $c.Muted
            $verdict = $(if ($state) { Get-PageVerdict $state @([double]($need.PageGB * 1024), [double]($need.MaxGB * 1024)) } else { '' })
            $reach = [double](($files | Measure-Object ReachMB -Sum).Sum) / 1024
            switch ($verdict) {
                'ok' { Set-Text $memNow 'Now: as recommended.' $c.Good; $memory.Short = '' }
                'grows' {
                    Set-Text $memNow "Now: Windows can grow it that far, but only from 90 % of the limit on, and a start's bursts (7 GB in 40 s) can outrun that: Set it makes it that size from the start." $c.Warn
                    $memory.Short = "Page file: it reaches the $($need.PageGB) GB this PC wants only by growing during the game, and it can grow too late: Set it on the Memory page makes it that size now."
                }
                'short' {
                    Set-Text $memNow ([string]::Format($en, 'Now: short. The page files reach {0:0} GB of the {1} GB: the title can slow down (memory held back) or end with 0x8007000E.', $reach, $need.PageGB)) $c.Bad
                    $memory.Short = [string]::Format($en, 'Page file: short for this PC, {0:0} GB of the {1} GB it wants (Memory page).', $reach, $need.PageGB)
                }
                default { Set-Text $memNow 'Now: the page files could not be read.' $c.Warn; $memory.Short = '' }
            }
            $memSetButton.Enabled = $verdict -ne 'ok' -and $null -eq $memory.Set
        }
        # What the last start measured.
        if ($saved.LastWhen) {
            $left = Get-KeptNumber $saved 'LastLeftGB'
            $level = $(if ($saved.LastOutOfMemory -eq 'yes' -or $left -lt 1.5) { 'bad' } elseif ($left -lt 5) { 'warn' } else { 'ok' })
            Set-Fact 'RunWhen' "$($saved.LastWhen), $($saved.LastMinutes) min of the title" $c.Text
            Set-Fact 'RunPeak' "$($saved.LastPeakGB) GB in use of $($saved.LastLimitGB) GB" $c.Text
            Set-Fact 'RunLeft' "$($saved.LastLeftGB) GB at the worst moment" (Get-LevelColor $level)
            Set-Fact 'RunGame' "$($saved.LastGameGB) GB of its own at its peak" $c.Text
            $words = @()
            if ($saved.LastPressure -eq '') { $words += 'not read (no output kept)' }
            else {
                if ([int]$saved.LastPressure -gt 0) { $words += "memory held back $($saved.LastPressure) times" }
                if ([int]$saved.LastCritical -gt 0) { $words += "textures cut $($saved.LastCritical) times" }
            }
            if ($saved.LastOutOfMemory -eq 'yes') { $words += 'it ran out (0x8007000E)' }
            if (-not $words.Count) { $words += 'no memory pressure' }
            Set-Fact 'RunLayer' ($words -join ', ') $(if ($words.Count -eq 1 -and $words[0] -eq 'no memory pressure') { $c.Good } else { $c.Text })
            Set-Text $memVerdict $(switch ($level) {
                    'ok' { "Enough: at least $($saved.LastLeftGB) GB were left at the worst moment." }
                    'warn' { "Tight: only $($saved.LastLeftGB) GB left at the worst moment; that start wanted a page file of $($saved.LastNeedGB) GB." }
                    default { "Short: $($saved.LastLeftGB) GB left at the worst moment; that start wanted a page file of $($saved.LastNeedGB) GB." }
                }) (Get-LevelColor $level)
        } else {
            foreach ($k in 'RunWhen', 'RunPeak', 'RunLeft', 'RunGame', 'RunLayer') { Set-Fact $k '-' $c.Muted }
            Set-Text $memVerdict 'No start measured yet: Start one from Play, with at least a minute in the game.' $c.Muted
        }
        Set-Text $memRuns $(if ($saved.Runs) { "Starts measured: $($saved.Runs); the most one wanted: $($saved.NeedGB) GB of page file." } else { '' }) $c.Muted
    } finally { $form.Cursor = [Windows.Forms.Cursors]::Default }
    Update-View
}

# Set it: scripts\pagefile.ps1 -Set with the sizes recommended, asked first here, then by Windows for
# administrator rights; its words shown when it ends (Update-PageSet).
function Start-PageSet {
    $need = $memory.Need
    if (-not $need -or $need.PageGB -le 0 -or $memory.Set) { return }
    $text = "Set the page file to $($need.PageGB) GB, up to $($need.MaxGB) GB? Windows asks for administrator rights next. A larger file is taken at once where Windows allows it, else at the next restart."
    if (-not (Confirm-Dark $text 'Set it' 'Not now')) { return }
    $file = Join-Path ([IO.Path]::GetTempPath()) "hle-launcher-pagefile-$PID.txt"
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$pagefileScript`"", '-Set', '-Yes',
        '-InitialMB', "$([int]($need.PageGB * 1024))", '-MaximumMB', "$([int]($need.MaxGB * 1024))")
    try {
        $proc = Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -WindowStyle Hidden -PassThru -RedirectStandardOutput $file
        $null = $proc.Handle
        $memory.Set = @{ Proc = $proc; File = $file }
        $memSetButton.Enabled = $false
        Set-Text $memSetText 'Setting it: Windows asks for administrator rights...' $c.Muted
    } catch { Set-Text $memSetText "Not started: $($_.Exception.Message)" $c.Bad }
}

function Update-PageSet {
    $p = $memory.Set
    if (-not $p -or -not $p.Proc.HasExited) { return }
    $memory.Set = $null
    $lines = @()
    if (Test-Path -LiteralPath $p.File) {
        $lines = @([IO.File]::ReadAllLines($p.File) | Where-Object { $_.Trim() })
        Remove-Item -LiteralPath $p.File -ErrorAction SilentlyContinue
    }
    $code = $(try { $p.Proc.ExitCode } catch { -1 })
    $said = (@($lines | Select-Object -Last 3) -join ' ')
    Set-Text $memSetText $(if ($said) { $said } else { "Ended (exit code $code)." }) $(if ($code -eq 0) { $c.Good } else { $c.Warn })
    $tips.SetToolTip($memSetText, ($lines -join "`r`n"))
    Update-MemoryPage
}

function Show-Page([int]$N) {
    for ($i = 0; $i -lt $pages.Count; $i++) {
        $pages[$i].Visible = $i -eq $N
        $tabs[$i].ForeColor = $(if ($i -eq $N) { $c.Text } else { $c.Muted })
    }
    $underline.Left = $tabs[$N].Left
    $script:page = $N
    if ($N -eq 2 -and $script:ready) { Update-CachePage }
    if ($N -eq 3 -and $script:ready) { Update-MemoryPage }
}

try {
    # The top: the name and the tabs.
    $null = New-Label $form 22 12 300 32 'hle-d3d12-amd' $c.Text $fonts.Title
    $null = New-Label $form 24 44 600 18 'Start the title, its graphics and where its files are. Hover anything for what it does.' $c.Muted $fonts.Small
    $names = @('Play', 'Graphics', 'Engine', 'Memory', 'Paths', 'Output', 'Tuning')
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
    $warm = New-Card $pages[0] 0 190 414 308 'Preload: made ahead, so the game does not stop'
    $tips.SetToolTip($warm.Controls[0], ('A pipeline the title meets for the first time is made in game: a frame of up to half a second, a slow one seconds. ' +
            'Made ahead, before the title, it costs nothing in game. Pick how much: the more, the longer it takes once (it is kept for the next starts), ' +
            'and the fewer stutters in places you have not been to yet. A new graphics driver or translator makes them all again once.'))
    Add-WarmTiles $warm 40
    $barStep = New-Label $warm 16 212 300 18 'Nothing is being made now.' $c.Muted $fonts.Body
    $barPercent = New-Label $warm 318 210 80 20 '' $c.Text $fonts.Head
    $barPercent.TextAlign = 'MiddleRight'
    $barTrack = New-Object Windows.Forms.Panel -Property @{ BackColor = $c.Input; Location = [Drawing.Point]::new(16, 234); Size = [Drawing.Size]::new(382, 12) }
    $barFill = New-Object Windows.Forms.Panel -Property @{ BackColor = $c.Accent; Location = [Drawing.Point]::new(0, 0); Size = [Drawing.Size]::new(0, 12) }
    $barTrack.Controls.Add($barFill)
    $warm.Controls.Add($barTrack)
    $barText = New-Label $warm 16 250 382 18 'With Start or Preload now, how far it is shows here, live.' $c.Muted $fonts.Small
    $prepareButton = New-Button $warm 16 272 190 28 'Preload now (no game)'
    $planLabel = New-Label $warm 216 270 182 34 'makes what is missing, then stops: the game does not start' $c.Muted $fonts.Small
    $tips.SetToolTip($prepareButton, 'Makes only what is still missing for the preset picked above (play.ps1 -Warm only) and stops, without starting the game: the next Start is then quick. Its output is on the Output page; Stop there ends it, and the next one goes on where it was.')
    $go = New-Card $pages[0] 438 0 414 498 'Start'
    Add-Choice $go 44 'PcControls' 'Mouse and keyboard' 'Off: the keyboard drives a stand-in pad.'
    Add-Choice $go 96 'SkipMovies' 'Opening movies' 'Skip all: the menu backgrounds stay dark.'
    $null = New-Label $go 16 150 382 18 'Starts with' $c.Muted $fonts.Small
    $preview = New-Object Windows.Forms.TextBox -Property @{ Multiline = $true; ReadOnly = $true; WordWrap = $true; BorderStyle = 'None'
        Location = [Drawing.Point]::new(16, 170); Size = [Drawing.Size]::new(382, 80); Font = $fonts.Mono; BackColor = $c.Card; ForeColor = $c.Muted
    }
    $go.Controls.Add($preview)
    $warnings = New-Label $go 16 256 382 84 '' $c.Warn $fonts.Small
    $null = New-Label $go 16 344 382 34 'In game: Alt+Enter or F11 switch fullscreen and a window; F3 shows and hides the resource counter (Graphics).' $c.Muted $fonts.Small
    $startButton = New-Button $go 16 386 382 52 'Start' $true
    $listButton = New-Button $go 16 446 186 30 'All settings'
    $logsButton = New-Button $go 212 446 186 30 'Logs'
    $tips.SetToolTip($startButton, 'Starts the title with these choices: scripts\play.ps1, the shaders and pipelines made ahead first as picked; no console window, its output on the Output page.')
    $tips.SetToolTip($listButton, "Every setting play.ps1 would start with (play.ps1 -List): the preset's and these.")
    $tips.SetToolTip($logsButton, "Opens $logs, where a start's output is kept with Log file on (Paths).")

    # Graphics: the console model and the picture, AMD FidelityFX, ray tracing, the resource counter.
    $picture = New-Card $pages[1] 0 0 414 368 'Picture'
    Add-Choice $picture 44 'Console' 'Console model' ''
    Add-Choice $picture 96 'Output' 'Resolution' ''
    Add-Choice $picture 148 'RenderScale' 'Render scale' '' { $script:s.Fsr -ne 'off' -or $script:s.Console -eq 'series-s' }
    Add-Choice $picture 200 'Window' 'Window *' 'Alt+Enter or F11 switch it in game.'
    Add-Choice $picture 252 'Fps' 'Menus and videos' 'Light frames; the world stays at 30.'
    Add-Choice $picture 304 'Panel' 'Numbers panel *' 'F3 with the counter; diag build only.'
    $ffxCard = New-Card $pages[1] 438 0 414 212 'AMD FidelityFX'
    Add-Choice $ffxCard 44 'Fsr' 'Upscaling' ''
    Add-Choice $ffxCard 96 'FsrVersion' 'FSR version' 'Their pick on an RX 7000 card: 4.1.2.' { $script:s.Fsr -eq 'off' }
    Add-Choice $ffxCard 148 'FrameGen' 'Frame generation' '' { $script:s.Fsr -eq 'off' -and $script:s.Console -ne 'series-s' }
    $rt = New-Card $pages[1] 438 224 414 80 'Ray tracing'
    Add-Choice $rt 44 'RayTracing' 'Ray tracing' '' -NoHint
    $counterCard = New-Card $pages[1] 438 316 414 182 'Resource counter *'
    Add-Choice $counterCard 44 'Counter' 'At the start' '' -NoHint
    Add-Choice $counterCard 78 'CounterCorner' 'Corner' '' -NoHint
    Add-Choice $counterCard 112 'CounterSize' 'Size' '' -NoHint
    Add-Choice $counterCard 146 'CounterStyle' 'Look' '' -NoHint
    $tips.SetToolTip($counterCard.Controls[0], $help.Counter)
    $null = New-Label $pages[1] 0 380 414 60 ('* also in game: F3 shows and hides the counter, Alt+Enter or F11 switch the window. The rest takes effect at the ' +
        'next start. Hover a choice for what it does and what it measured (docs/tuning.md).') $c.Muted $fonts.Small

    # Engine: how pipelines and shaders are made and kept, textures, the shaders' float math, and
    # the caches.
    $shaderCard = New-Card $pages[2] 0 0 414 498 'Pipelines and shaders'
    Add-Choice $shaderCard 44 'PipelineWait' 'Pipeline wait' 'Less: fewer long frames, more things late.'
    Add-Choice $shaderCard 96 'LibraryDelta' 'Second library' 'A save writes only the new pipelines.'
    Add-Choice $shaderCard 148 'ShaderPack' 'One file' "The translations in one file a key."
    Add-Choice $shaderCard 200 'RootShare' 'Shared roots' 'Root arguments stay bound across pipelines.'
    $null = New-Label $shaderCard 16 262 382 22 'Caches' $c.Text $fonts.Head
    Add-Fact $shaderCard 288 'CacheDir' 'Folder'
    Add-Fact $shaderCard 310 'CacheShaders' 'Translations'
    Add-Fact $shaderCard 332 'CachePipes' 'Pipelines'
    Add-Fact $shaderCard 354 'CacheBook' "The title's list"
    $clearButton2 = New-Button $shaderCard 16 384 190 30 'Empty the caches'
    $cacheOpenButton = New-Button $shaderCard 216 384 182 30 'Open the folder'
    $cacheText = New-Label $shaderCard 16 422 382 62 ('Emptied, the shaders are translated again and the pipelines made again by themselves; ' +
        "the list of what the title made is kept. AMD's driver keeps its own cache.") $c.Muted $fonts.Small
    $tips.SetToolTip($clearButton2, "Removes the shaders' translations and the pipeline library from the cache folder (it asks first); the list of the pipelines and shaders the title made, which preload goes by, is kept. Not while a start runs.")
    $tips.SetToolTip($cacheOpenButton, 'Opens the cache folder the program uses (HLE_CACHE_DIR, cache_dir in hle.toml, or %LOCALAPPDATA%\hle\cache).')
    $clearButton2.Add_Click({ Clear-Caches })
    $cacheOpenButton.Add_Click({ if ($cache.Dir -and (Test-Path -LiteralPath $cache.Dir)) { Start-Process -FilePath 'explorer.exe' -ArgumentList "`"$($cache.Dir)`"" } })
    $texCard = New-Card $pages[2] 438 0 414 262 'Textures'
    Add-Choice $texCard 44 'Bc7Dictionary' 'BC7 dictionary' 'Read whole: the fix (textures, not speed).'
    Add-Choice $texCard 96 'FastBc7' 'Packed BC7' 'Same bytes, another way; needs BMI2.'
    Add-Choice $texCard 148 'PartlyClamp' 'Partly mapped' 'Shown from the first whole level, not black.'
    Add-Choice $texCard 200 'MipDrop' 'Fewer levels' 'Less card memory, blurrier: 8-12 GB cards.'
    $mathCard = New-Card $pages[2] 438 274 414 224 'Shader math'
    Add-Choice $mathCard 44 'F32Denorm' 'Float denormals' "Changed: the shaders are translated again."
    Add-Choice $mathCard 96 'HdrClamp' 'Colour clamp' 'Against white or black dots.'
    Add-Choice $mathCard 148 'LdsBounds' 'Shared memory' 'Reads past its end read 0. Never tried.'
    $null = New-Label $mathCard 16 200 382 18 'Hover a choice for what it does and what it measured.' $c.Muted $fonts.Small

    # Tuning: the presets' measured switches by what they do, in a list that scrolls; each first
    # value is the preset's and shows what the preset in use has.
    $tuneCard = New-Card $pages[6] 0 0 852 498 "Tuning: the presets' switches, by what they do"
    $null = New-Label $tuneCard 16 36 820 18 ("Each starts as the preset's (its value shown); set by hand, it goes over the preset, and More (Paths) over both. " +
        'Hover a switch for what it does and what it measured.') $c.Muted $fonts.Small
    $tuneList = New-Object Windows.Forms.Panel -Property @{ Location = [Drawing.Point]::new(0, 60); Size = [Drawing.Size]::new(852, 438); BackColor = $c.Card
        AutoScroll = $true; AutoScrollMargin = [Drawing.Size]::new(0, 8)
    }
    $tuneList.Add_HandleCreated({ try { [void][HleStart.Win]::SetWindowTheme($this.Handle, 'DarkMode_Explorer', $null) } catch { } })
    $tuneCard.Controls.Add($tuneList)
    $y = 4
    foreach ($g in $tuneGroups.Keys) {
        $null = New-Label $tuneList 16 $y 780 22 $tuneGroups[$g] $c.Text $fonts.Head
        $y += 30
        foreach ($k in @($tuning.Keys | Where-Object { $tuning[$_].Group -eq $g })) {
            Add-Choice $tuneList $y $k $tuning[$k].Name $tuning[$k].Hint -NameWidth 236 -BoxWidth 200 -HintRight
            # The wheel over a closed box scrolls the list, not the box's value.
            $boxes[$k].Add_MouseWheel({
                    if ($this.DroppedDown) { return }
                    $_.Handled = $true
                    $list = $this.Parent
                    $list.AutoScrollPosition = [Drawing.Point]::new(0, [math]::Max(0, -$list.AutoScrollPosition.Y - $_.Delta))
                })
            $y += 32
        }
        $y += 12
    }

    # Memory: the page file this PC wants, estimated and measured, and setting it.
    $pf = New-Card $pages[3] 0 0 414 498 'Page file'
    $tips.SetToolTip($pf.Controls[0], ('Windows gives programs memory up to its commit limit: the RAM and the page files together. The title takes far more than it uses at ' +
            'once (35-44 GB at its peak, in bursts of 7 GB in 40 s), so a PC of 32 GB of RAM or less needs a page file. Too small, the layer first holds memory ' +
            'back (slower), then cuts textures, and at the limit the run ends with 0x8007000E.'))
    Add-Fact $pf 44 'MemRam' 'RAM'
    Add-Fact $pf 66 'MemCard' 'Card memory'
    Add-Fact $pf 88 'MemFiles' 'Page files'
    Add-Fact $pf 110 'MemLimit' 'Commit limit'
    Add-Fact $pf 132 'MemUsed' 'In use now'
    $null = New-Label $pf 16 164 382 22 'Recommended for this PC' $c.Text $fonts.Head
    $memAsk = New-Label $pf 16 188 382 26 '' $c.Text $fonts.Start
    $memWhy = New-Label $pf 16 216 382 50 '' $c.Muted $fonts.Small
    $memNow = New-Label $pf 16 268 382 40 '' $c.Muted $fonts.Small
    $memSetButton = New-Button $pf 16 312 190 32 'Set it'
    $memLookButton = New-Button $pf 216 312 182 32 'Look again'
    $memSetText = New-Label $pf 16 352 382 56 '' $c.Muted $fonts.Small
    $null = New-Label $pf 16 414 382 70 ('Set it runs scripts\pagefile.ps1 -Set with these sizes: it asks first, then Windows asks for administrator rights. A larger file is ' +
        'taken at once where Windows allows it, else at the next restart. To undo it: System > About > Advanced system settings > Performance > ' +
        'Settings > Advanced > Virtual memory.') $c.Muted $fonts.Small
    $tips.SetToolTip($memSetButton, 'Sets the page file to the size recommended here (scripts\pagefile.ps1 -Set -InitialMB -MaximumMB), on the disk with a page file and room; it asks first.')
    $tips.SetToolTip($memLookButton, 'Reads the page files, the commit and the last start again.')
    $runCard = New-Card $pages[3] 438 0 414 498 'Measured in the starts made here'
    $null = New-Label $runCard 16 40 382 96 ("While a start of this window runs the title, the window reads the PC's commit every second: what all the programs took of the RAM and " +
        "the page files together. Right is at least $memoryMargin GB left at the worst moment: from 4 GB left the layer holds memory back (slower), " +
        'from 1.5 GB it cuts textures, at none the run ends (0x8007000E). The most a start wanted sets the recommendation when it is more than the estimate.') $c.Muted $fonts.Small
    Add-Fact $runCard 144 'RunWhen' 'Last start'
    Add-Fact $runCard 166 'RunPeak' 'PC at its peak'
    Add-Fact $runCard 188 'RunLeft' 'Least left'
    Add-Fact $runCard 210 'RunGame' 'The title'
    Add-Fact $runCard 232 'RunLayer' "The layer's words"
    $memVerdict = New-Label $runCard 16 264 382 54 '' $c.Muted $fonts.Body
    $memRuns = New-Label $runCard 16 324 382 36 '' $c.Muted $fonts.Small
    $memSetButton.Add_Click({ Start-PageSet })
    $memLookButton.Add_Click({ Update-MemoryPage })

    # Output: what the start prints, as it prints it (it has no console window of its own).
    $outCard = New-Card $pages[5] 0 0 852 498 'Output of the start'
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
    $found = New-Card $pages[4] 0 0 852 240 'Found by itself'
    Add-Path $found 44 'Exe' "Your copy's executable" $false 'Programs (*.exe)|*.exe'
    Add-Path $found 108 'Config' 'Settings file (hle.toml)' $false 'Settings (*.toml)|*.toml'
    Add-Path $found 172 'FidelityFX' "AMD's FidelityFX DLLs" $true "The folder with AMD's FidelityFX DLLs for PC"
    $made = New-Card $pages[4] 0 252 414 212 'Build and preset'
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
    $other = New-Card $pages[4] 438 252 414 212 'Other'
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
    $ffxGetButton = New-Button $pages[4] 0 470 190 28 "Get AMD's DLLs"
    $ffxGetText = New-Label $pages[4] 200 474 652 20 "From AMD's own FidelityFX SDK (v2.4.0, about $ffxMB MB), checked against AMD's bytes and signature; it asks first." $c.Muted $fonts.Small
    $tips.SetToolTip($ffxGetButton, "Gets AMD's FidelityFX DLLs for PC (the upscaler, frame generation, AMD's loader, and AMD's license) from GPUOpen-LibrariesAndSDKs/FidelityFX-SDK on GitHub, tag v2.4.0, into $ffxHome, where this window and play.ps1 find them. Each file must be the bytes AMD published (SHA-256) and each DLL signed by AMD, or nothing is kept.")
    $ffxGetButton.Add_Click({ Start-FidelityFXGet $false })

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
            # (The page file once, for the warnings: it reads Windows' settings, a moment.)
            try { Update-MemoryPage } catch { }
        })
    $form.Add_FormClosing({
            try { Read-Form; Save-Choices $script:s $Settings } catch { }
            if ($bar.File) { Remove-Item -LiteralPath $bar.File -ErrorAction SilentlyContinue }
            if ($out.Temp -and $out.File) { Remove-Item -LiteralPath $out.File -ErrorAction SilentlyContinue }
        })
    $timer = New-Object Windows.Forms.Timer -Property @{ Interval = 1000 }
    $timer.Add_Tick({ Update-Status; Update-Memory })
    $liveTimer = New-Object Windows.Forms.Timer -Property @{ Interval = 100 }
    $liveTimer.Add_Tick({ Update-Progress; Update-Output; Update-Plan; Update-PageSet; Update-FidelityFXGet })
    Show-Page 0
    $ready = $true
    Select-Warm $s.WarmPreset
    Update-Status
    if ($Smoke) {
        $null = $form.Handle
        Write-Output ('window built: {0} controls' -f $form.Controls.Count)
        Write-Output "starts with: $($preview.Text)"
        Update-MemoryPage
        foreach ($k in 'MemRam', 'MemCard', 'MemFiles', 'MemLimit', 'MemUsed', 'RunWhen', 'RunLeft') { Write-Output "memory $($k): $($facts[$k].Text)" }
        Write-Output "memory asked: $($memAsk.Text) | $($memWhy.Text) | $($memNow.Text)"
        Write-Output "resolutions: $(@($options.Output | ForEach-Object { $_[0] }) -join ', ')"
        Update-CachePage
        foreach ($k in 'CacheDir', 'CacheShaders', 'CachePipes', 'CacheBook') { Write-Output "cache $($k): $($facts[$k].Text)" }
        $ffx = Find-FidelityFX $s
        Write-Output "AMD's DLLs: $(if ($ffx.Path) { "$($ffx.Path) ($($ffx.From))" } else { 'not found' })"
        foreach ($w in @(Get-Warnings $s)) { Write-Output "warning: $w" }
        Write-Output "tuning: $($tuning.Count) switches; $((@($tuning.Keys) | Select-Object -First 4 | ForEach-Object { "$($tuning[$_].Name) = $(if ($boxes[$_].SelectedIndex -eq 0) { $tuneShown[$_] } else { $boxes[$_].Text })" }) -join '; ')"
        Write-Output "tuning list: $($tuneList.DisplayRectangle.Height) px high in $($tuneList.ClientSize.Height), $($tuneList.ClientSize.Width) wide; horizontal bar: $($tuneList.HorizontalScroll.Visible)"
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
