# hle-d3d12-amd start window's engine: the choices of a start, kept for the next time, what is found
# and checked of this PC, and the start itself. The window is hle-launcher.exe (apps\hle-launcher: a
# WebView2 page over this script), which runs this script for each of the switches below.
#   launcher.cmd             in the repository folder: double-click for the window
#   scripts\launcher.ps1     with none of the switches below: opens the window, hle-launcher.exe (built
#                            first when it is not there: cargo build --locked --release -p hle-launcher)
#   -Settings <file>         the choices in that file, not %LOCALAPPDATA%\hle\launcher.ini (the window
#                            opens on it too)
#   -Preset, -Build          start with these in place of the kept ones (scripts\setup.ps1 hands over the
#                            ones it was given), kept from then on
#   -Keep                    with -Preset or -Build: only keeps them in the choices file, and stops
#   -Run                     starts the title with the kept choices, in this window (the window's Start
#                            runs this hidden, with -State and -Log, and shows the bars and the output)
#   -Run -WarmOnly           only makes the caches ahead with them (the window's Preload now)
#   -State <file>            with -Run: the bars' state for the window (play.ps1 -AheadState, and
#                            -NoAheadWindow: the window shows them itself)
#   -Log <file>              with -Run: the start's output in that file; with the switches below, what
#                            they found, in that file (UTF-8)
#   -PrintArgs               prints the scripts\play.ps1 line the kept choices make, and stops
#   -ListSettings            every setting play.ps1 would start with (play.ps1 -List)
#   -Plan                    what is missing of the caches made ahead, counted and not made (play.ps1
#                            -WarmPlan), as JSON
#   -GetFidelityFX           gets AMD's FidelityFX DLLs for PC from AMD's own SDK repository into
#                            %LOCALAPPDATA%\hle\fidelityfx, each checked against the bytes AMD published
#                            and AMD's signature, each step said as it happens (the window's Get AMD's
#                            DLLs; it asks first)
#   -Spec                    the choices, their words, the Tuning switches and the presets made ahead as
#                            JSON (hle-launcher.exe carries them: apps\hle-launcher\src\ui\spec.json)
#   -Facts                   what the window shows of this PC and these choices as JSON: what is found
#                            and checked, what keeps Start back, the warnings, the play.ps1 line
#   -Memory                  the page file this PC wants (estimated, and measured in the window's starts)
#                            and what it has, as JSON (the window's Memory tab)
#   -MemoryRun <file>        keeps what the window measured of a start that ran the title (its numbers in
#                            that file) in %LOCALAPPDATA%\hle\memory.ini, with the layer's words in its output
#   -Caches                  the cache folder and what emptying it removes, as JSON (the Engine tab)
#   -EmptyCaches             empties them (not while hle.exe runs) and says how it went, as JSON
# Every choice is a switch of scripts\play.ps1 (docs/tuning.md says what each one measured): the window
# only keeps them and starts play.ps1 with them. They take effect at the start, as each changes how the
# title starts, but for the window mode (Alt+Enter or F11 in game) and the resource counter with the
# numbers panel (F3). Nothing is downloaded but AMD's DLLs, and only when asked (Get AMD's DLLs on the
# window's Files tab, or Start with FSR and none found).
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
param(
    [string]$Settings = '',
    [switch]$Run,
    [switch]$WarmOnly,
    [switch]$Pause,
    [switch]$PrintArgs,
    [switch]$ListSettings,
    [string]$State = '',
    [string]$Preset = '',
    [string]$Build = '',
    [switch]$Keep,
    [string]$Log = '',
    [switch]$Plan,
    [switch]$GetFidelityFX,
    [switch]$Spec,
    [switch]$Facts,
    [switch]$Memory,
    [string]$MemoryRun = '',
    [switch]$Caches,
    [switch]$EmptyCaches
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
$exeFound = $null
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
    # The resource counter (the Display tab): F3 shows and hides it in game.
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
# The Tuning tab: the presets' measured switches by what they do (docs/tuning.md), in three groups.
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
    TuneHighBuffers   = @{ Group = 'speed'; Name = 'Buffers above 4 GiB in place'; Hint = 'Off: copies kept old bytes.'; Vars = @('HLE_PORT_BUFFERS'); By = @('off', 'off', 'off', 'off') }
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
# The Engine tab's switches that are part of the shaders' translations: changed, the shaders are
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
    Fsr         = "AMD FidelityFX upscaling in place of the title's own (HLE_FSR): native renders at the output size, quality at 2/3, balanced at 1/1.7, performance at 1/2. Needs AMD's DLLs (Files): without them the title keeps its own upscaler and the log says why. The title picks its upscaler as it starts. Measured in the title (diagnostics build, standing): quality with FSR 4.1.2, 2560x1440 to 3840x2160, about 48 ms a frame and 21 frames a second, as with the title's own upscaler at that size (the frame is the CPU's); sharp, no trails."
    FsrVersion  = "The upscaler among those AMD's DLLs offer for the card (HLE_FIDELITYFX_UPSCALER). Their own pick is their newest: on an RX 7000 card 4.1.2, measured here at about 48 ms a frame as the title's own upscaler (the frame is the CPU's). Other reports find 4.1.2 slower than 3.1 on these cards; 3.1 against it was not measured here."
    FrameGen    = "AMD frame generation (3.x) between the title's frames (HLE_FIDELITYFX_FRAMEGEN): more frames shown, not more of the title's, and a frame more of latency. Needs FSR. AMD asks for about 60 frames a second of the title's own; below that, moving things smear. Never together with AFMF in AMD Software. Measured in the title (FSR performance, frame generation 3.1.6, on and off in turns in one run): about 40 frames shown a second against 20, the title's own frames the same (47-48 ms). The window's caption then shows the frames shown, real and generated."
    RayTracing  = "The title's own ray-traced indirect light (HLE_BVH_BUILDER): lit interiors, about a third slower (some 40 ms more of the card a frame in an interior, measured on an older line; not on this one). Off, an estimate of the indirect light stands in (HLE_AMBIENT)."
    Translate   = "The title's shaders are translated again when their cache key changed (a new translator, other settings, another card: a few minutes, a run's log 209 s), or at every start (-Warm always)."
    SkipMovies  = 'Skips the opening movies (-SkipMovies): the logos and intros, or also the looping menu backgrounds, which then stay dark.'
    PcControls  = 'Full mouse and keyboard play (HLE_PC_CONTROLS; README.md, PC controls, lists the keys). Off, the keyboard drives a stand-in pad.'
    LogFile     = "The start's output kept in $logs too, a file a start."
    More        = 'Any other setting, NAME=value;NAME=value (play.ps1 -More), over the ones the tabs make.'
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
    TuneHighBuffers   = "Renderer port 1 also for the game's buffers above 4 GiB that lie in one stretch (about 80 small ones, 15 MB; HLE_PORT_BUFFERS). Off in every preset: the game shows the same pages inside bigger buffers that get a copy, and the card's writes into the placed ones left those copies with old bytes (verifier drives, 2026-12-05: 143 misses with it, 0 without). It took the submitting thread's snapshots 4.5 -> 2.6 ms a frame (four runs)."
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

# -Spec: the tables above as JSON for hle-launcher.exe, which carries them (apps/hle-launcher/src/ui/
# spec.json, checked against this by its tests). The Output choices are the fixed ones (-Facts says
# this screen's); a Tuning value sized to the PC is said so.
if ($Spec) {
    $tune = [ordered]@{}
    foreach ($k in $tuning.Keys) {
        $t = $tuning[$k]
        $by = $(if ($t.By) { @($t.By | ForEach-Object { if ($_ -is [scriptblock]) { 'sized to this PC' } else { [string]$_ } }) } else { $null })
        $tune[$k] = [ordered]@{ group = $t.Group; name = $t.Name; hint = $t.Hint; vars = @($t.Vars); by = $by }
    }
    $warm = [ordered]@{}
    foreach ($k in $warmPresets.Keys) {
        $p = $warmPresets[$k]
        $warm[$k] = [ordered]@{ name = $p.Name; minutes = $p.Minutes; near = $p.Near; time = $p.Time; mark = $p.Mark; text = $p.Text; help = $p.Help }
    }
    # The same on every PC: a folder of this PC's (the logs') named as %LOCALAPPDATA% names it.
    $tips = [ordered]@{}
    foreach ($k in @($help.Keys | Sort-Object)) { $tips[$k] = $help[$k].Replace($kept, '%LOCALAPPDATA%\hle') }
    $renamed = [ordered]@{}
    foreach ($k in @($renamedPresets.Keys | Sort-Object)) { $renamed[$k] = $renamedPresets[$k] }
    $json = [ordered]@{ options = $options; help = $tips; tuneGroups = $tuneGroups; tuning = $tune; warmPresets = $warm
        renamedPresets = $renamed; texts = $texts; translationKeys = $translationKeys; wideSizes = $wideSizes
    } | ConvertTo-Json -Depth 8 -Compress
    if ($Log) { [IO.File]::WriteAllText($Log, $json, (New-Object Text.UTF8Encoding $false)) } else { $json }
    exit 0
}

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

# The executable names a folder's manifest gives (`MicrosoftGame.config`'s <Executable Name="...">),
# in the folder and one folder down (installs differ from PC to PC: bin\, Win64\, ...).
function Get-ManifestExeNames([string]$Dir) {
    if (-not $Dir -or -not (Test-Path -LiteralPath $Dir -PathType Container)) { return @() }
    $manifest = Join-Path $Dir 'MicrosoftGame.config'
    if (-not (Test-Path -LiteralPath $manifest -PathType Leaf)) { return @() }
    @([regex]::Matches([IO.File]::ReadAllText($manifest), '<Executable\b[^>]*?\bName="([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
}

# The title's executable in a game folder: the one its manifest names, else the biggest (a title's
# own executable is far larger than the tools beside it). One folder down is looked in too.
# '' if none.
function Find-TitleExe([string]$Dir) {
    if (-not $Dir -or -not (Test-Path -LiteralPath $Dir -PathType Container)) { return '' }
    $dirs = @($Dir) + @(Get-ChildItem -LiteralPath $Dir -Directory -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
    foreach ($d in $dirs) {
        foreach ($n in @(Get-ManifestExeNames $d)) {
            $p = Join-Path $d $n
            if (Test-Path -LiteralPath $p -PathType Leaf) { return $p }
        }
    }
    foreach ($d in $dirs) {
        $found = @(Get-ChildItem -LiteralPath $d -Filter *.exe -File -ErrorAction SilentlyContinue | Sort-Object Length -Descending)
        if ($found.Count) { return $found[0].FullName }
    }
    ''
}

# Where a copy of the title is kept on this PC, for choices that came from another PC (a picked path
# or a game_dir that is not here). A folder is preferred when it holds the same executable's name
# ($ExeName) or has the same folder name ($FolderName); failing both, any copy beside this repository,
# where the copy of a PC set up for this title usually is. The manifest in the usual places, one
# folder down: beside the repository, the user's folders, and the games folders of each fixed drive.
# '' if none. Looked for once.
function Search-GameDir([string]$ExeName, [string]$FolderName) {
    $roots = @()
    $beside = (Split-Path $repo -Parent)
    foreach ($p in @($beside, (Join-Path $env:USERPROFILE 'Downloads'), (Join-Path $env:USERPROFILE 'Desktop'),
            (Join-Path $env:USERPROFILE 'Documents'))) {
        if ($p) { $roots += $p }
    }
    try {
        foreach ($d in [IO.DriveInfo]::GetDrives()) {
            if ($d.DriveType -eq 'Fixed' -and $d.IsReady) {
                foreach ($sub in @('Games', 'Game', 'XboxGames', 'SteamLibrary\steamapps\common', 'Epic Games')) {
                    $roots += (Join-Path $d.RootDirectory.FullName $sub)
                }
            }
        }
    } catch { }
    $found = @()
    foreach ($r in $roots) {
        if (-not (Test-Path -LiteralPath $r -PathType Container)) { continue }
        foreach ($c in @($r) + @(Get-ChildItem -LiteralPath $r -Directory -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })) {
            if (Test-Path -LiteralPath (Join-Path $c 'MicrosoftGame.config') -PathType Leaf) { $found += $c }
        }
    }
    if ($ExeName) {
        foreach ($c in $found) { if (@(Get-ManifestExeNames $c) -contains $ExeName) { return $c } }
    }
    if ($FolderName) {
        foreach ($c in $found) { if ((Split-Path $c -Leaf) -ieq $FolderName) { return $c } }
    }
    if (-not $ExeName -and -not $FolderName) {
        foreach ($c in $found) { if (Test-Inside $c $beside) { return $c } }
    }
    # Nothing with the same name: a copy beside this repository is still the likely one.
    foreach ($c in $found) { if (Test-Inside $c $beside) { return $c } }
    ''
}

# Your copy's executable: the one picked, when it is still there (the choices may come from another
# PC); else that in HLE_GAME_DIR or in the game folder of hle.toml; else a copy found on this PC.
# @{ Path; From }.
function Resolve-Exe($S) {
    if ($S.Exe -and (Test-Path -LiteralPath $S.Exe -PathType Leaf)) { return @{ Path = $S.Exe; From = 'picked' } }
    $dir = $env:HLE_GAME_DIR
    $from = 'HLE_GAME_DIR'
    if (-not $dir) { $dir = Get-ConfigValue (Get-ConfigPath $S) 'game_dir'; $from = 'game_dir of hle.toml' }
    $why = $(if ($S.Exe) { ' (the picked path is not here)' } else { '' })
    $found = Find-TitleExe $dir
    if ($found) { return @{ Path = $found; From = "$from$why" } }
    if ($null -eq $script:exeFound) {
        $exeName = $(if ($S.Exe) { Split-Path $S.Exe -Leaf } else { '' })
        $folderName = $(if ($dir) { Split-Path $dir -Leaf } else { '' })
        $script:exeFound = Search-GameDir $exeName $folderName
    }
    $found = Find-TitleExe $script:exeFound
    if ($found) { return @{ Path = $found; From = "found on this PC$why" } }
    @{ Path = ''; From = '' }
}

# Where the window gets AMD's DLLs into (Get AMD's DLLs), and the first place looked in.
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

# AMD's DLLs on this PC, looked for once: where the window gets them, the folders next to this
# repository's folder, the title's own folder and the one above it, in Downloads and on the desktop
# (a folder of them, or the SDK unpacked there: its Kits\FidelityFX\signedbin); none inside a copy
# of the repository. '' if none.
function Search-FidelityFX([string]$GameDir) {
    $places = @($ffxHome)
    if ($GameDir) { $places += @($GameDir, (Split-Path $GameDir -Parent)) }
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

# AMD's DLLs: the folder picked (when it is still there: the choices may come from another PC), or
# where the program finds them itself (HLE_FIDELITYFX_DIR, fidelityfx_dir in hle.toml, when there),
# or one found on this PC. @{ Path; From }.
function Find-FidelityFX($S) {
    $hasDll = { param($d) $d -and (Test-Path -LiteralPath (Join-Path $d 'amd_fidelityfx_upscaler_dx12.dll') -PathType Leaf) }
    $why = $(if ($S.FidelityFX) { ' (the picked folder is not here)' } else { '' })
    if (& $hasDll $S.FidelityFX) { return @{ Path = $S.FidelityFX; From = 'picked' } }
    if (& $hasDll $env:HLE_FIDELITYFX_DIR) { return @{ Path = $env:HLE_FIDELITYFX_DIR; From = 'HLE_FIDELITYFX_DIR' } }
    $dir = Get-ConfigValue (Get-ConfigPath $S) 'fidelityfx_dir'
    if (& $hasDll $dir) { return @{ Path = $dir; From = 'hle.toml' } }
    if ($null -eq $script:ffxFound) {
        $gameExe = (Resolve-Exe $S).Path
        $gameDir = $(if ($gameExe) { Split-Path $gameExe -Parent } else { '' })
        $script:ffxFound = Search-FidelityFX $gameDir
    }
    if (-not $script:ffxFound) { return @{ Path = ''; From = '' } }
    $where = $(if ($script:ffxFound -eq $ffxHome) { 'where Get AMD''s DLLs puts them' } else { 'on this PC' })
    @{ Path = $script:ffxFound; From = "found $where$why" }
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

# Paths in the environment that another PC set (a copied launcher's start, or a moved drive): the
# ones whose folder this PC has not are removed before play.ps1, so that the program reads this PC's
# settings file or its own defaults instead of failing on a path that is not here.
function Clear-ForeignPaths {
    foreach ($k in 'HLE_GAME_DIR', 'HLE_FIDELITYFX_DIR') {
        $v = [Environment]::GetEnvironmentVariable($k)
        if (-not $v) { continue }
        $ok = $(if ($k -eq 'HLE_FIDELITYFX_DIR') {
                Test-Path -LiteralPath (Join-Path $v 'amd_fidelityfx_upscaler_dx12.dll') -PathType Leaf
            } else { Test-Path -LiteralPath $v -PathType Container })
        if (-not $ok) { Remove-Item "Env:$k" -ErrorAction SilentlyContinue }
    }
    foreach ($k in 'HLE_CACHE_DIR', 'HLE_DATA_DIR') {
        $v = [Environment]::GetEnvironmentVariable($k)
        if (-not $v) { continue }
        $root = ''
        try { $root = [IO.Path]::GetPathRoot($v) } catch { }
        if ($root -and -not (Test-Path -LiteralPath $root)) { Remove-Item "Env:$k" -ErrorAction SilentlyContinue }
    }
}

# The cache folder the program uses: HLE_CACHE_DIR (when its drive is here), cache_dir in hle.toml
# (a relative one from the repository's folder, where starts run), else %LOCALAPPDATA%\hle\cache,
# as crates\hle-core\src\config.rs.
function Get-CacheDir($S) {
    $dir = $env:HLE_CACHE_DIR
    if ($dir) {
        $root = ''
        try { $root = [IO.Path]::GetPathRoot($dir) } catch { }
        if ($root -and -not (Test-Path -LiteralPath $root)) { $dir = '' }
    }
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
    $dir = Split-Path $Path -Parent
    if ($dir) { New-Item -ItemType Directory -Force $dir | Out-Null }
    $lines = @("# The start window's choices (hle-launcher.exe, scripts\launcher.ps1), one NAME=value a line; an empty path is found by itself.")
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
    # The Engine tab: each switch named only away from the program's own default.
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
    if (-not $Path) { return New-Check 'bad' "Not found: pick your own copy's executable (Files)." }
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
    if ($GameDir -and (Test-Path -LiteralPath $GameDir -PathType Container) -and -not (Test-Inside $Path $GameDir)) { return New-Check 'warn' "$text; but it is not in game_dir of hle.toml ($GameDir)." }
    New-Check 'ok' "$text."
}

# hle.toml: a [paths] table, no path inside the repository (the program refuses those), and the
# folders it names that this PC has. A game_dir of another PC's (a copied hle.toml) only warns: the
# copy is picked or found by itself, and the start names it.
function Test-Config([string]$Path) {
    if (-not $Path) { return New-Check 'warn' 'None: the program keeps its caches and saves in %LOCALAPPDATA%\hle, and your copy is found by itself.' }
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return New-Check 'bad' "No file $Path." }
    if ([IO.File]::ReadAllText($Path) -notmatch '(?m)^\s*\[paths\]\s*$') { return New-Check 'bad' 'No [paths] table in it: not an hle.toml (hle.example.toml shows one).' }
    $game = Get-ConfigValue $Path 'game_dir'
    foreach ($k in 'cache_dir', 'data_dir') {
        $v = Get-ConfigValue $Path $k
        if ($v) {
            $root = ''
            try { $root = [IO.Path]::GetPathRoot($v) } catch { }
            if ($root -and -not (Test-Path -LiteralPath $root)) { return New-Check 'bad' "Its $k is on $root, which this PC has not." }
        }
    }
    if (-not $game) { return New-Check 'warn' 'No game_dir in it (the folder of your own copy): the copy is picked or found by itself.' }
    if (-not (Test-Path -LiteralPath $game -PathType Container)) { return New-Check 'warn' "Its game_dir $game is not here (another PC's?): the copy is picked or found instead." }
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
    if (-not $Path) { return New-Check 'warn' "Not found: only FSR and frame generation need them. Get AMD's DLLs (Files) fetches them from AMD, or pick their folder." }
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
        return @{ Hint = "Start waits for AMD's DLLs (Files)."; Wait = "AMD's DLLs, which the smaller console model needs (Files)" }
    }
    $check = Test-FidelityFX $ffx
    if ($check.Level -eq 'bad') {
        return @{ Hint = "AMD's DLLs refused: see Files."; Wait = "AMD's DLLs, which the smaller console model needs ($($check.Text))" }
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
    $copy = Resolve-Exe $S
    $exe = Test-TitleExe $copy.Path (Get-ConfigValue $config 'game_dir')
    if ($exe.Level -ne 'ok') { $w += "Your copy: $($exe.Text)" }
    if ($S.Exe -and $S.Exe -ne $copy.Path -and $copy.Path) { $w += "Your copy: the path picked ($($S.Exe)) is not here: using $($copy.Path)." }
    $settings = Test-Config $config
    if ($settings.Level -eq 'bad') { $w += "Settings file: $($settings.Text)" }
    if ($S.Config -and $S.Config -ne $config) {
        $w += "Settings file: the file picked ($($S.Config)) is not here: $(if ($config) { "using $config." } else { 'none, so the program keeps its caches and saves in %LOCALAPPDATA%\hle.' })"
    }
    if ($env:HLE_CONFIG -and $env:HLE_CONFIG -ne $config -and $env:HLE_CONFIG -ne $S.Config) {
        $w += "Settings file: HLE_CONFIG names $($env:HLE_CONFIG), which is not here: $(if ($config) { "using $config." } else { 'none, so the program keeps its caches and saves in %LOCALAPPDATA%\hle.' })"
    }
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
        if ($S.FidelityFX -and $S.FidelityFX -ne $ffxPath -and $ffxPath) { $w += "AMD's DLLs: the folder picked ($($S.FidelityFX)) is not here: using $ffxPath." }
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
    $w
}

# The start itself, in this console: play.ps1 with the choices, its output here and, with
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
    # The choices may come from another PC: only a settings file that is here is handed over, and the
    # paths another PC left in the environment are cleared (Clear-ForeignPaths).
    $configPath = Get-ConfigPath $S
    if ($configPath) { $env:HLE_CONFIG = $configPath } else { Remove-Item Env:HLE_CONFIG -ErrorAction SilentlyContinue }
    Clear-ForeignPaths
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
# The page file (the window's Memory tab). What the title commits on this PC at its peak is estimated
# before any start from the card's memory (41-44 GB measured with a 24 GB card, 1.33-1.44 GB more for
# each GB of the card it fills, 6 GB less on the smaller console model at the peak); with what the PC
# commits without it and 6 GB kept free (the layer's memory pressure starts at 4 GB left and cuts
# textures from 1.5 GB: crates\hle-gpu\src\residency.rs), less the RAM, that is the page file it
# wants. Each start of the window that runs the title is measured too: hle-launcher.exe reads the PC's
# commit every second while the title runs (-MemoryRun keeps it), with the layer's own lines in the
# start's output; the most a start needed holds over the estimate when it is larger. Kept in
# %LOCALAPPDATA%\hle\memory.ini. Setting it is scripts\pagefile.ps1 -Set with these sizes (Windows asks
# for administrator rights).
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

# A file of NAME=value lines as a table: memory.ini, and what hle-launcher.exe measured of a start.
function Read-KeyFile([string]$Path) {
    $k = @{}
    if (Test-Path -LiteralPath $Path -PathType Leaf) {
        foreach ($line in [IO.File]::ReadAllLines($Path)) { if ($line -match '^\s*([A-Za-z]+)\s*=(.*)$') { $k[$Matches[1]] = $Matches[2].Trim() } }
    }
    $k
}

function Read-MemoryKept { Read-KeyFile $memoryFile }

function Save-MemoryKept($K) {
    New-Item -ItemType Directory -Force $kept | Out-Null
    $lines = @("# What the start window found of the memory its starts took (hle-launcher.exe, Memory tab).")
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

# A time as the window says it: m:ss, or h:mm:ss from an hour on.
function Format-Seconds([double]$Seconds) {
    $t = [TimeSpan]::FromSeconds([math]::Max(0.0, [math]::Floor($Seconds)))
    if ($t.TotalHours -ge 1) { '{0}:{1:mm\:ss}' -f [int][math]::Floor($t.TotalHours), $t } else { '{0:m\:ss}' -f $t }
}

# What a start of the window found, kept (-MemoryRun <file>, from hle-launcher.exe, which reads the
# PC's commit every second while the title runs): in that file When and Minutes, PeakUsed,
# LimitAtPeak, LeastLeft and PeakGame in bytes, Samples (the seconds hle.exe had 4 GB or more of its
# own: the caches made ahead are hle.exe too, much smaller) and Out, the start's output, where the
# layer's words are read. Kept: its peak, the least left, the page file it needed. A start with less
# than a minute of the title running says nothing.
function Save-MemoryRun([string]$File) {
    $r = Read-KeyFile $File
    if ((Get-KeptNumber $r 'Samples') -lt 60) { return }
    $now = Get-Commit
    $ramGB = $(if ($now) { $now.Ram / 1GB } else { [double](Get-PcInfo).RamGB })
    $peakGB = (Get-KeptNumber $r 'PeakUsed') / 1GB
    $leftGB = (Get-KeptNumber $r 'LeastLeft') / 1GB
    $needGB = [int][math]::Max(0, [math]::Ceiling($peakGB + $memoryMargin - $ramGB))
    $pressure = 0
    $critical = -1
    $ranOut = $false
    $read = $false
    $out = [string]$r.Out
    if ($out -and (Test-Path -LiteralPath $out -PathType Leaf) -and (Get-Item -LiteralPath $out).Length -lt 400MB) {
        try {
            $read = $true
            foreach ($m in @(Select-String -LiteralPath $out -SimpleMatch -Pattern 'host memory pressure: limiting', 'passes cut by a host-RAM cap', '0x8007000E')) {
                $line = $m.Line -replace "$([char]27)\[[0-9;]*m", ''
                if ($line -like '*host memory pressure: limiting*') { $pressure++ }
                elseif ($line -match 'passes cut by a host-RAM cap (\d+) critical') { $critical = [int]$Matches[1] }
                elseif ($line -notlike 'page file:*') { $ranOut = $true }
            }
        } catch { $read = $false }
    }
    $saved = Read-MemoryKept
    $saved.LastWhen = [string]$r.When
    $saved.LastMinutes = [string][int](Get-KeptNumber $r 'Minutes')
    $saved.LastPeakGB = [string]::Format($en, '{0:0.0}', $peakGB)
    $saved.LastLimitGB = [string]::Format($en, '{0:0.0}', (Get-KeptNumber $r 'LimitAtPeak') / 1GB)
    $saved.LastLeftGB = [string]::Format($en, '{0:0.0}', $leftGB)
    $saved.LastGameGB = [string]::Format($en, '{0:0.0}', (Get-KeptNumber $r 'PeakGame') / 1GB)
    $saved.LastPressure = $(if ($read) { [string]$pressure } else { '' })
    $saved.LastCritical = $(if ($read) { [string]$critical } else { '' })
    $saved.LastOutOfMemory = $(if ($ranOut) { 'yes' } else { 'no' })
    $saved.LastNeedGB = [string]$needGB
    $saved.NeedGB = [string][int][math]::Max($needGB, (Get-KeptNumber $saved 'NeedGB'))
    $saved.Runs = [string]([int](Get-KeptNumber $saved 'Runs') + 1)
    Save-MemoryKept $saved
}

# The Memory tab as things stand (-Memory): this PC, its page files, the page file it wants and why,
# what the last start measured, and the line Home shows before a start when the page file falls
# short (Short, '' if not). With the title not running, what this PC commits without it is kept too.
function Get-MemoryFacts($S) {
    $need = Get-PageNeed $S
    $pageState = $null
    $files = @()
    try { $pageState = Get-PageState; $files = @(Get-PageFiles $pageState) } catch { $pageState = $null }
    $saved = Read-MemoryKept
    $running = [bool](Get-Process -Name hle -ErrorAction SilentlyContinue)
    if (-not $running) {
        $saved.BaseGB = [string]::Format($en, '{0:0.0}', $need.BaseGB)
        try { Save-MemoryKept $saved } catch { }
    }
    $now = Get-Commit
    $card = Get-CardMemoryGB
    $f1 = { param($v) [string]::Format($en, '{0:0.0}', $v) }
    $m = [ordered]@{
        ram = [string]::Format($en, '{0:0} GB', $need.RamGB)
        card = $(if ($card) { "$card GB" } else { 'not known: taken as 16 GB' })
        files = $(if ($pageState) { Format-PageFiles $files } else { 'not known' })
        limit = $(if ($now) { "$(& $f1 ($now.Limit / 1GB)) GB: the RAM and the page files" } else { 'not known' })
        used = $(if ($now) { "$(& $f1 ($now.Used / 1GB)) GB$(if ($running) { ', hle.exe running' } else { ', the title not running' })" } else { 'not known' })
        pageGB = [int]$need.PageGB
        maxGB = [int]$need.MaxGB
        margin = $memoryMargin
        ask = 'None needed'
        why = $(if ($need.From -eq 'measured') { "Measured: a start made here needed $($need.MeasuredGB) GB (estimated: $($need.EstimateGB) GB)." }
            else { "Estimated: the title commits about $(& $f1 $need.TitleGB) GB at its peak with a $(if ($card) { $card } else { 16 }) GB card, this PC $(& $f1 $need.BaseGB) GB without it, and $memoryMargin GB are kept free; less the $([math]::Round($need.RamGB)) GB of RAM. A start made here measures it." })
        now = 'The RAM holds it all: the page file can stay as it is.'
        nowLevel = 'ok'
        short = ''
        canSet = $false
        last = $null
        verdict = 'No start measured yet: Start one from Home, with at least a minute in the game.'
        verdictLevel = ''
        runs = ''
    }
    if ($need.PageGB -gt 0) {
        $m.ask = "$($need.PageGB) GB, up to $($need.MaxGB) GB"
        $verdict = $(if ($pageState) { Get-PageVerdict $pageState @([double]($need.PageGB * 1024), [double]($need.MaxGB * 1024)) } else { '' })
        $reach = [double](($files | Measure-Object ReachMB -Sum).Sum) / 1024
        switch ($verdict) {
            'ok' { $m.now = 'Now: as recommended.' }
            'grows' {
                $m.now = "Now: Windows can grow it that far, but only from 90 % of the limit on, and a start's bursts (7 GB in 40 s) can outrun that: Set it makes it that size from the start."
                $m.nowLevel = 'warn'
                $m.short = "Page file: it reaches the $($need.PageGB) GB this PC wants only by growing during the game, and it can grow too late: Set it on the Memory tab makes it that size now."
            }
            'short' {
                $m.now = [string]::Format($en, 'Now: short. The page files reach {0:0} GB of the {1} GB: the title can slow down (memory held back) or end with 0x8007000E.', $reach, $need.PageGB)
                $m.nowLevel = 'bad'
                $m.short = [string]::Format($en, 'Page file: short for this PC, {0:0} GB of the {1} GB it wants (Memory tab).', $reach, $need.PageGB)
            }
            default { $m.now = 'Now: the page files could not be read.'; $m.nowLevel = 'warn' }
        }
        $m.canSet = $verdict -ne 'ok'
    }
    if ($saved.LastWhen) {
        $left = Get-KeptNumber $saved 'LastLeftGB'
        $level = $(if ($saved.LastOutOfMemory -eq 'yes' -or $left -lt 1.5) { 'bad' } elseif ($left -lt 5) { 'warn' } else { 'ok' })
        $words = @()
        if ($saved.LastPressure -eq '') { $words += 'not read (no output kept)' }
        else {
            if ([int]$saved.LastPressure -gt 0) { $words += "memory held back $($saved.LastPressure) times" }
            if ([int]$saved.LastCritical -gt 0) { $words += "textures cut $($saved.LastCritical) times" }
        }
        if ($saved.LastOutOfMemory -eq 'yes') { $words += 'it ran out (0x8007000E)' }
        if (-not $words.Count) { $words += 'no memory pressure' }
        $m.last = [ordered]@{
            when = "$($saved.LastWhen), $($saved.LastMinutes) min of the title"
            peak = "$($saved.LastPeakGB) GB in use of $($saved.LastLimitGB) GB"
            left = "$($saved.LastLeftGB) GB at the worst moment"
            leftLevel = $level
            game = "$($saved.LastGameGB) GB of its own at its peak"
            layer = ($words -join ', ')
            layerLevel = $(if ($words.Count -eq 1 -and $words[0] -eq 'no memory pressure') { 'ok' } else { '' })
        }
        $m.verdict = $(switch ($level) {
                'ok' { "Enough: at least $($saved.LastLeftGB) GB were left at the worst moment." }
                'warn' { "Tight: only $($saved.LastLeftGB) GB left at the worst moment; that start wanted a page file of $($saved.LastNeedGB) GB." }
                default { "Short: $($saved.LastLeftGB) GB left at the worst moment; that start wanted a page file of $($saved.LastNeedGB) GB." }
            })
        $m.verdictLevel = $level
    }
    if ($saved.Runs) { $m.runs = "Starts measured: $($saved.Runs); the most one wanted: $($saved.NeedGB) GB of page file." }
    $m
}

# The caches as the Engine tab shows them (-Caches): the folder, the shaders' translations, the
# pipeline library, the title's list (kept when they are emptied), and how many parts emptying
# them would remove.
function Get-CacheFacts($S) {
    $dir = Get-CacheDir $S
    $parts = @(Get-CacheParts $dir)
    $sum = @{ translations = @{ Bytes = 0L; Files = 0; More = $false }; library = @{ Bytes = 0L; Files = 0; More = $false } }
    foreach ($part in $parts) {
        $m = Measure-Bytes $part.Path
        $sum[$part.What].Bytes += $m.Bytes; $sum[$part.What].Files += $m.Files; $sum[$part.What].More = $sum[$part.What].More -or $m.More
    }
    $say = { param($x) if ($x.Files) { [string]::Format($en, '{0}, {1:N0}{2} files', (Format-Bytes $x.Bytes), $x.Files, $(if ($x.More) { '+' } else { '' })) } else { 'none' } }
    $book = @('known-pipelines.bin', 'known-shaders.bin' | ForEach-Object { Join-Path $dir "pipelines\$_" } | Where-Object { Test-Path -LiteralPath $_ })
    $bookBytes = 0L
    foreach ($b in $book) { $bookBytes += (Get-Item -LiteralPath $b).Length }
    [ordered]@{
        dir = $dir
        there = [bool](Test-Path -LiteralPath $dir)
        shaders = (& $say $sum.translations)
        pipes = (& $say $sum.library)
        book = $(if ($book.Count) { "$(Format-Bytes $bookBytes): kept when the caches are emptied" } else { 'none yet: written as the title plays' })
        parts = $parts.Count
    }
}

# Empties the caches that are made again by themselves (Get-CacheParts; -EmptyCaches, after the
# window asked): not while hle.exe runs. How it went: @{ text; level }.
function Clear-Caches($S) {
    if (Get-Process -Name hle -ErrorAction SilentlyContinue) {
        return [ordered]@{ text = 'Not emptied: hle.exe is running (a start, or the count of what is missing).'; level = 'warn' }
    }
    $parts = @(Get-CacheParts (Get-CacheDir $S))
    if (-not $parts.Count) { return [ordered]@{ text = 'Nothing to empty.'; level = '' } }
    $failed = @()
    foreach ($part in $parts) {
        try { Remove-Item -LiteralPath $part.Path -Recurse -Force -ErrorAction Stop } catch { $failed += (Split-Path $part.Path -Leaf) }
    }
    if ($failed.Count) { return [ordered]@{ text = "Not all emptied (in use?): $($failed -join ', ')."; level = 'warn' } }
    [ordered]@{ text = 'Emptied: the next start makes them again.'; level = 'ok' }
}

# A switch's answer as JSON: in the -Log file (UTF-8, no byte-order mark), else printed.
function Write-Json($Value) {
    $json = $Value | ConvertTo-Json -Depth 6 -Compress
    if ($Log) { [IO.File]::WriteAllText($Log, $json, (New-Object Text.UTF8Encoding $false)) } else { $json }
}

# The resolutions this screen allows (a kept one it does not is left at the default).
$options.Output = @(Get-OutputOptions)
$s = Read-Choices $Settings
# What scripts\setup.ps1 was given wins over what was kept (and is kept from then on: -Keep, or the
# window opened with it).
$handed = $false
if ($Preset -and @($options.Preset | ForEach-Object { $_[0] }) -contains $Preset) { $s.Preset = $Preset; $handed = $true }
if ($Build -and @($options.Build | ForEach-Object { $_[0] }) -contains $Build) { $s.Build = $Build; $handed = $true }
if ($Keep) {
    if ($handed) { Save-Choices $s $Settings }
    exit 0
}
if ($PrintArgs) {
    Format-PlayArgs (Get-PlayArgs $s $WarmOnly.IsPresent)
    exit 0
}
# -Facts: what the window shows of this PC and these choices, as JSON for hle-launcher.exe: each path
# found or picked with its check, what keeps Start back (as Update-View has it), the warnings, the
# play.ps1 line, this screen's resolutions and what the preset in use has for each Tuning switch.
if ($Facts) {
    $exe = Resolve-Exe $s
    $config = Get-ConfigPath $s
    $exeCheck = Test-TitleExe $exe.Path (Get-ConfigValue $config 'game_dir')
    if ($s.Exe -and $s.Exe -ne $exe.Path -and $exe.Path) {
        $exeCheck = New-Check $exeCheck.Level "$($exeCheck.Text) The path picked ($($s.Exe)) is not here: using $($exe.Path)."
    }
    $configPath = $config
    $configCheck = Test-Config $configPath
    if ($s.Config -and $s.Config -ne $config) {
        $configCheck = New-Check 'warn' "The file picked ($($s.Config)) is not here: $(if ($config) { "using $config." } else { 'none, so the program keeps its caches and saves in %LOCALAPPDATA%\hle.' })"
    }
    $ffx = Find-FidelityFX $s
    $ffxCheck = Test-FidelityFX $ffx.Path
    if ($s.FidelityFX -and $s.FidelityFX -ne $ffx.Path -and $ffx.Path) {
        $ffxCheck = New-Check $ffxCheck.Level "$($ffxCheck.Text) The folder picked ($($s.FidelityFX)) is not here: using $($ffx.Path)."
    }
    $build = Resolve-Build $s
    $preset = Resolve-Preset $s
    $built = Join-Path $repo "target\$build\hle.exe"
    $stop = Get-SmallerStop $s
    $blocked = $(if ($exeCheck.Level -eq 'bad') { "your copy ($($exeCheck.Text))" }
        elseif (-not (Test-Path $built)) { "target\$build\hle.exe, to be built" }
        elseif ($configCheck.Level -eq 'bad') { "the settings file ($($configCheck.Text))" }
        elseif ($stop) { $stop.Wait }
        else { '' })
    $shown = [ordered]@{}
    foreach ($k in $tuning.Keys) { $shown[$k] = Get-TuneShown $k $preset }
    $pc = Get-PcInfo
    $json = [ordered]@{
        pc = [ordered]@{ cards = @($pc.Cards); cpu = $pc.Cpu; threads = $pc.Threads; ramGB = $pc.RamGB; screen = $pc.Screen; preset = $pc.Preset }
        exe = [ordered]@{ path = $exe.Path; from = $exe.From; level = $exeCheck.Level; text = $exeCheck.Text }
        config = [ordered]@{ path = $configPath; level = $configCheck.Level; text = $configCheck.Text }
        ffx = [ordered]@{ path = $ffx.Path; from = $ffx.From; level = $ffxCheck.Level; text = $ffxCheck.Text }
        build = $build; built = [bool](Test-Path $built); preset = $preset; blocked = $blocked
        warnings = @(Get-Warnings $s); play = (Format-PlayArgs (Get-PlayArgs $s $false)); output = $options.Output
        tuneShown = $shown; logs = $logs; settings = $Settings; ffxHome = $ffxHome; ffxMB = $ffxMB
    } | ConvertTo-Json -Depth 6 -Compress
    if ($Log) { [IO.File]::WriteAllText($Log, $json, (New-Object Text.UTF8Encoding $false)) } else { $json }
    exit 0
}
if ($ListSettings) {
    $a = Get-PlayArgs $s $false
    $a.List = $true
    $lines = @(& $play @a *>&1 | ForEach-Object { "$_" })
    if ($Log) { [IO.File]::WriteAllLines($Log, [string[]]$lines, (New-Object Text.UTF8Encoding $false)) } else { $lines }
    exit 0
}
if ($Plan) {
    # The count of what is missing (play.ps1 -WarmPlan, when this play.ps1 has it): nothing is made,
    # the title does not start. As the window says it: a short line, a longer one, its level.
    $f = @{ Short = ''; Long = ''; Level = '' }
    if ([IO.File]::ReadAllText($play) -match '\[switch\]\$WarmPlan') {
        $a = Get-PlayArgs $s $false
        $a.WarmPlan = $true
        $a.NoAheadWindow = $true
        $lines = @(& $play @a *>&1 | ForEach-Object { "$_" })
        $f = Format-Plan (ConvertFrom-Plan $lines)
        if (-not $f.Short) { $f = @{ Short = 'What is missing could not be counted.'; Long = (@($lines | Select-Object -Last 12) -join "`n"); Level = 'warn' } }
    }
    Write-Json ([ordered]@{ short = $f.Short; long = $f.Long; level = $f.Level })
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
if ($Memory) {
    # The page file's own functions (Get-PageState, Get-PageFiles, Get-PageVerdict, Format-PageFiles).
    . $pagefileScript
    Write-Json (Get-MemoryFacts $s)
    exit 0
}
if ($MemoryRun) {
    Save-MemoryRun $MemoryRun
    exit 0
}
if ($Caches) {
    Write-Json (Get-CacheFacts $s)
    exit 0
}
if ($EmptyCaches) {
    $done = Clear-Caches $s
    Write-Json ([ordered]@{ done = $done; caches = (Get-CacheFacts $s) })
    exit 0
}

# None of the switches: the window, hle-launcher.exe, opened on these choices (with what -Preset and
# -Build say kept in them first); built first when it is not there yet.
if ($handed) { Save-Choices $s $Settings }
$window = @('release', 'diag', 'debug' | ForEach-Object { Join-Path $repo "target\$_\hle-launcher.exe" } | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf }) | Select-Object -First 1
if (-not $window) {
    Write-Host 'The start window, target\release\hle-launcher.exe, is not built yet: building it now, once'
    Write-Host '(cargo build --locked --release -p hle-launcher; a minute or two the first time).'
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if ((Test-Path $cargoBin) -and ($env:Path -notlike "*$cargoBin*")) { $env:Path = "$cargoBin;$env:Path" }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Host 'cargo is not on this PC: start.cmd installs what is missing (Rust, the build tools) and builds it.' -ForegroundColor Yellow
        exit 1
    }
    Push-Location $repo
    try { & cargo build --locked --release -p hle-launcher } finally { Pop-Location }
    $window = Join-Path $repo 'target\release\hle-launcher.exe'
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $window -PathType Leaf)) {
        Write-Host 'Not built: its output is above. start.cmd builds it with what it needs.' -ForegroundColor Yellow
        exit 1
    }
}
Start-Process -FilePath $window -ArgumentList @('-Settings', "`"$Settings`"") -WorkingDirectory $repo
exit 0
