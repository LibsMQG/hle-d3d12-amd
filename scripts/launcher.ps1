# hle-d3d12-amd start window's engine: the choices of a start, kept for the next
# time, what is found and checked of this PC, and the start itself. The window is hle-launcher.exe
# (launcher\: a WebView2 page over this script), which runs this script for each of the switches below.
#   launcher.cmd             in the repository folder: double-click for the window
#   scripts\launcher.ps1     with none of the switches below: opens the window, hle-launcher.exe (built
#                            first when it is not there: cargo build --locked --release in launcher\)
#   -Settings <file>         the choices in that file, not %LOCALAPPDATA%\hle\launcher.ini (the window
#                            opens on it too)
#   -Preset, -Build          start with these in place of the kept ones, kept from then on
#   -Keep                    with -Preset or -Build: only keeps them in the choices file, and stops
#   -Run                     starts the title with the kept choices, in this window (the window's Start
#                            runs this hidden, with -State and -Log, and shows the output)
#   -Run -WarmOnly           nothing on this engine: it makes the pipelines at the title's menu
#   -State <file>            with -Run: the window's state file, written done at once (nothing is made
#                            before the title on this engine)
#   -Log <file>              with -Run: the start's output in that file; with the switches below, what
#                            they found, in that file (UTF-8)
#   -PrintArgs               prints the scripts\play.ps1 line the kept choices make, and stops
#   -ListSettings            every setting play.ps1 would start with (play.ps1 -List)
#   -Plan                    the pipelines the cache holds for the next start, counted, as JSON
#                            (with -State <file>: how far the count is, every 200 ms)
#   -Get agility -From <url> -Bytes <n> -Sha512 <base64> -Signer <name>
#                            gets the D3D12 Agility SDK package hle-launcher.exe names, checks its size and
#                            SHA-512 and its DLLs' signature, and puts D3D12Core.dll and d3d12SDKLayers.dll
#                            in target\<build>\D3D12 of every build there is (0 when got)
#   -Get vcruntime -From <url> -Signer <name>
#                            gets the Visual C++ runtime's installer, checks its signature and runs it
#                            (Windows asks for administrator rights itself; 0 when installed)
#   -GetFidelityFX           gets AMD's FidelityFX DLLs for PC from AMD's own SDK repository into
#                            %LOCALAPPDATA%\hle\fidelityfx, each checked against the bytes AMD published
#                            and AMD's signature, each step said as it happens (the window's Get AMD's
#                            DLLs; it asks first); the ones already there are checked first and, when they
#                            are AMD's bytes and signed by AMD, kept: nothing is downloaded again
#   -CheckFidelityFX         only checks the DLLs already in %LOCALAPPDATA%\hle\fidelityfx the same way,
#                            downloading nothing (0 when they are all AMD's, else 1)
#   -GetDlss                 gets NVIDIA's DLSS (nvngx_dlss.dll and NVIDIA's license) from NVIDIA's own DLSS
#                            SDK repository into %LOCALAPPDATA%\hle\dlss, checked against the bytes NVIDIA
#                            published and NVIDIA's signature, each step said as it happens (the window's
#                            Get NVIDIA's DLSS, on an NVIDIA card; it asks first); the ones already there are
#                            checked first and, right, kept: nothing is downloaded again
#   -CheckDlss               only checks the files already in %LOCALAPPDATA%\hle\dlss the same way,
#                            downloading nothing (0 when they are NVIDIA's, else 1)
#   -Spec                   the choices and their words as JSON (hle-launcher.exe carries them:
#                            launcher\src\ui\spec.json)
#   -Facts                   what the window shows of this PC and these choices as JSON: what is found
#                            and checked, what keeps Start back, the warnings, the play.ps1 line
#   -Memory                  the page file this PC wants (estimated, and measured in the window's starts)
#                            and what it has, as JSON (the window's Memory tab)
#   -MemoryRun <file>        keeps what the window measured of a start that ran the title (its numbers in
#                            that file) in %LOCALAPPDATA%\hle\memory.ini
#   -Caches                  the cache folder and what emptying it removes, as JSON (the Engine tab)
#   -EmptyCaches             empties them (not while hle.exe runs) and says how it went, as JSON
#   -UpdateCheck -Built <c>  the public repository's newest commit against <c> (the commit the window was
#                            built from) and what an update needs on this PC, as JSON (the Updates tab)
#   -Update -State <f> -Log <f>  moves this repository to that commit and builds the engine and the window,
#                            its progress in the -State file and its lines in the -Log file; everything put
#                            back when a step fails (the window's Update now, after the user said yes)
#   -Update -EngineOnly ...  only builds target\release\hle.exe from the files here, no download (the window
#                            does it by itself when hle.exe is missing); a ready-made copy is put back whole
#   -ScreenCheck [-Screens <json>]  the screen the title opens on and what Match this screen picks, as JSON;
#                            -Screens gives made-up screens in place of this PC's (the launcher's tests):
#                            [{"W":2560,"H":1440,"X":0,"Y":0,"Primary":true}, ...]
# Every choice is a switch of scripts\play.ps1, one of the engine's settings (docs/environment-variables.md):
# the window only keeps them and starts play.ps1 with them. What is not chosen here is the engine's own,
# or the in-game menu's (F10), which keeps its choices in the saves folder. Nothing is downloaded but AMD's
# DLLs and, on an NVIDIA card, NVIDIA's DLSS, and only when asked (Get AMD's DLLs, Get NVIDIA's DLSS).
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
# CmdletBinding: a word not known (a path cut at a space, unquoted) is an error, not dropped.
[CmdletBinding(PositionalBinding = $false)]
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
    [switch]$CheckFidelityFX,
    [switch]$GetDlss,
    [switch]$CheckDlss,
    [string]$Get = '',
    [string]$From = '',
    [long]$Bytes = 0,
    [string]$Sha512 = '',
    [string]$Signer = '',
    [switch]$Spec,
    [switch]$Facts,
    [switch]$Memory,
    [string]$MemoryRun = '',
    [switch]$Caches,
    [switch]$EmptyCaches,
    [switch]$UpdateCheck,
    [switch]$Update,
    [switch]$EngineOnly,
    [string]$Built = '',
    [switch]$ScreenCheck,
    [string]$Screens = ''
)
$ErrorActionPreference = 'Stop'
# Numbers and times in English, whatever the PC's language.
$en = [Globalization.CultureInfo]::InvariantCulture
$self = $PSCommandPath
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$play = Join-Path $PSScriptRoot 'play.ps1'
$kept = Join-Path $env:LOCALAPPDATA 'hle'
$keptChoices = Join-Path $kept 'launcher.ini'
if (-not $Settings) { $Settings = $keptChoices }
# A choices file given must be there: its choices are never replaced by the defaults without a word.
# Only the kept launcher.ini may be missing (before the first change the defaults are the choices).
if ($Settings -ne $keptChoices -and -not (Test-Path -LiteralPath $Settings -PathType Leaf)) {
    throw "The choices file given with -Settings is not there: $Settings. Nothing was started with the default choices in its place. Check the path; one with spaces must be in quotes (-Settings `"D:\My folder\run.ini`")."
}
$logs = Join-Path $kept 'logs'
$pcInfo = $null
$exeFound = $null
$ffxFound = $null

# The choices: the value kept in the file, then what the window shows. The first one is the default,
# which the start then does not name (the engine's own, or its generic preset's, or F10's).
$options = [ordered]@{
    Build           = @(@('auto', 'Automatic'), @('release', 'Release'), @('diag', 'Diagnostic'))
    Preset          = @(@('auto', 'On (fits this PC)'), @('off', 'Off'))
    Console         = @(@('auto', 'Automatic (High from 14 GB)'), @('series-x', 'High (Series X)'), @('series-s', 'Lower (Series S)'))
    # (Made for this screen once its size is known: Get-OutputOptions.)
    Output          = @(@('title', '3840x2160 (game default)'), @('screen', 'Match this screen'), @('5120x1440', '5120x1440 (32:9 ultrawide)'),
        @('3440x1440', '3440x1440 (21:9 ultrawide)'), @('2560x1440', '2560x1440'), @('1920x1080', '1920x1080'), @('1664x936', '1664x936'), @('1280x720', '1280x720'))
    Window          = @(@('pc', 'Automatic'), @('borderless', 'Borderless fullscreen'), @('window', 'Windowed'))
    FrameRate       = @(@('title', '30 fps (game default)'), @('40', '40 fps'), @('60', '60 fps'), @('120', '120 fps'), @('240', '240 fps'),
        @('unlimited', 'Unlimited'))
    Hdr             = @(@('off', 'Off'), @('on', 'On'))
    Counter         = @(@('off', 'Off (F9 in game)'), @('small', 'Small'), @('medium', 'Detailed'))
    Fsr             = @(@('auto', 'Automatic'), @('off', "Off (game's upscaler)"),
        @('native', 'Native AA (100 %)'), @('quality', 'Quality (67 %)'), @('balanced', 'Balanced (58 %)'),
        @('performance', 'Performance (50 %)'))
    FrameGen        = @(@('off', 'Off'), @('2x', '2x'), @('3x', '3x'), @('4x', '4x'))
    AntiLag         = @(@('off', 'Off'), @('on', 'On'))
    SkipMovies      = @(@('off', 'Play them'), @('once', 'Skip the intro videos'), @('all', 'Skip all videos'))
    Controls        = @(@('auto', 'Automatic (follows what you use)'), @('pad', 'Controller'), @('mnk', 'Mouse and keyboard'))
    Prompts         = @(@('auto', 'Automatic (follows what you use)'), @('xbox', 'Xbox'), @('playstation', 'PlayStation'), @('keys', 'Keyboard'))
    Language        = @(@('auto', 'Same as Windows'), @('it', 'Italiano'), @('en', 'English'))
    GameLanguage    = @(@('auto', 'Same as Windows'), @('it', 'Italiano'), @('en', 'English'))
    Mods            = @(@('on', 'On'), @('off', 'Off'))
    PipelineThreads = @(@('auto', 'Automatic'), @('4', '4'), @('8', '8'), @('12', '12'), @('16', '16'),
        @('max', 'Max: as many as this PC takes at the menu'))
    # What the title may stream into the card: --stream-budget, MB (the title's own pool is 3977 MB).
    StreamBudget    = @(@('auto', 'Automatic'), @('2048', '2048 MB'), @('2500', '2500 MB'), @('3072', '3072 MB'), @('4000', "The game's own (about 4000 MB)"))
    Cores           = @(@('fast', 'Fastest cores'), @('ccd', 'One CCD'), @('title', "Game's own placement"), @('free', 'Any core (Windows)'))
    EmptyLists      = @(@('skip', 'Skip them'), @('send', 'Send them'))
    FrameTimes      = @(@('off', 'Off'), @('on', 'On'))
    LogFile         = @(@('off', 'Off'), @('on', 'On'))
    # Engine settings that were only in More, now choices of their own (docs/environment-variables.md).
    Stretch         = @(@('off', 'Keep the shape (black bars)'), @('on', 'Fill the window'))
    NoTearing       = @(@('off', 'Allowed (lowest latency)'), @('on', 'No tearing'))
    HdrMaxNits      = @(@('auto', 'From the screen'), @('400', '400 nits'), @('600', '600 nits'), @('800', '800 nits'), @('1000', '1000 nits'),
        @('1500', '1500 nits'), @('2000', '2000 nits'), @('4000', '4000 nits'))
    HdrPaperWhite   = @(@('auto', '150 nits'), @('100', '100 nits'), @('200', '200 nits'), @('250', '250 nits'), @('300', '300 nits'), @('400', '400 nits'))
    FsrVersion      = @(@('auto', 'Automatic (newest for this card)'), @('4', 'FSR 4'), @('3.1', 'FSR 3.1'))
    # NVIDIA cards only: NVIDIA's DLSS does the upscaling where its file is here (Get NVIDIA's DLSS).
    Dlss            = @(@('auto', 'On with an NVIDIA card'), @('off', 'Off (AMD FSR)'))
    Sharpening      = @(@('off', 'Off'), @('0.25', 'Light'), @('0.5', 'Medium'), @('0.75', 'Strong'), @('1', 'Strongest'))
    TextureDetail   = @(@('full', 'Full'), @('1', 'One level lower'), @('2', 'Two levels lower'))
    Exposure        = @(@('0', 'Normal (0)'), @('-1', 'Darker (-1)'), @('-0.5', 'A little darker (-0.5)'), @('0.5', 'A little brighter (+0.5)'), @('1', 'Brighter (+1)'))
    HudScale        = @(@('100%', '100 %'), @('50%', '50 %'), @('75%', '75 %'), @('125%', '125 %'), @('150%', '150 %'))
    HudPlacement    = @(@('centered', 'Centered'), @('edges', 'At the screen edges'))
    MouseSens       = @(@('1.0', '1.0'), @('0.5', '0.5'), @('0.75', '0.75'), @('1.25', '1.25'), @('1.5', '1.5'), @('2.0', '2.0'))
    MouseInvertY    = @(@('off', 'Off'), @('on', 'Inverted'))
    DsTriggers      = @(@('auto', 'On with a PlayStation pad'), @('on', 'On'), @('off', 'Off'))
    DsHaptics       = @(@('auto', 'On with a PlayStation pad'), @('on', 'On'), @('off', 'Off'))
    # Rows that left the F10 menu (they take effect at the start).
    VehicleCamera   = @(@('auto', 'Automatic (controls.ini)'), @('on', 'Always back behind'), @('pc', 'After a short pause'), @('off', 'Stays where you turn it'))
    KeyboardDriving = @(@('auto', 'Automatic (controls.ini)'), @('on', 'On'), @('off', 'Off'))
    # The window's own (its Settings tab): its language (Same as Windows: Windows' display language),
    # a backup of the saves before each start (how many automatic ones are kept), a Windows notification
    # when a long wait ends, when to look for a new version, and how many starts' log files are kept.
    LauncherLanguage = @(@('auto', 'Same as Windows'), @('en', 'English'), @('it', 'Italiano'))
    AutoBackup      = @(@('5', 'On, keeps the last 5'), @('3', 'On, keeps the last 3'), @('10', 'On, keeps the last 10'),
        @('20', 'On, keeps the last 20'), @('off', 'Off'))
    Notify          = @(@('on', 'On'), @('off', 'Off'))
    CheckUpdates    = @(@('auto', 'By itself'), @('manual', 'Only when I press Check'))
    KeepLogs        = @(@('all', 'All'), @('50', 'The last 50 starts'), @('20', 'The last 20 starts'), @('10', 'The last 10 starts'))
    # Read by the window while it waits on Home: the graphics driver's shader cache for hle.exe.
    DriverCache     = @(@('part', 'Partial'), @('warm', 'Full'), @('cold', 'Off'))
    # A graphics card with no DirectX ray tracing: the engine stops there (exit code 78) unless told to go on.
    NoRayTracing    = @(@('auto', 'Start with ray tracing off'), @('stop', 'Do not start'))
}
# This engine has no Tuning switches of ours nor shader-math keys: its own settings are the choices above,
# the in-game menu (F10) and More.
$tuneGroups = [ordered]@{}
$tuning = [ordered]@{}
$translationKeys = @()
# What is made before you play: on this engine, every pipeline the title asks for at its menu, while
# the title waits there (the panel at the top of the picture counts them); the next starts load them
# from the cache. One way, kept as the window's one "preset".
$warmPresets = [ordered]@{
    menu = @{ Name = 'At the menu'; Minutes = 0; Near = 0; Time = 'about 14 min the first time, then seconds'; Mark = 'recommended'
        Text = 'The game prepares every shader while it waits at its menu, so nothing stutters in game.'
        Help = "The first time (and after a new graphics driver) the game waits at its menu until every shader pipeline it asked for is prepared, with a panel at the top of the picture: percentage, done of all, pace and time left. Measured on an RX 7900 XTX with a Ryzen 9 5900X: 60,619 pipelines in about 14 minutes. Later starts load them from the cache in seconds, and nothing is prepared during play."
    }
}
# The earlier engine's preload names, read as this one.
$renamedPresets = @{ played = 'menu'; likely = 'menu'; most = 'menu'; all = 'menu'; base = 'menu'; near5 = 'menu'; near20 = 'menu'; around = 'menu'; complete = 'menu'; none = 'menu'; off = 'menu' }
# Kept as text: a path, or nothing for the one found by itself.
$texts = @('Exe', 'Config', 'FidelityFX', 'More', 'DataDir', 'LabEngine')
# What each choice does, shown under its name: the first sentence says what changes in the game, the next
# ones what is recommended and the details (docs/environment-variables.md has every setting).
$help = @{
    Exe             = "The game's .exe from your copy of the game. Empty: found by itself (hle.toml, the last one found, then a search of this PC). Browse picks it by hand and is remembered."
    Config          = "The engine's settings file, hle.toml: where the game, the caches and the saves are. Empty: HLE_CONFIG or hle.toml in the repository; without one, %LOCALAPPDATA%\hle."
    FidelityFX      = "The folder with AMD's FidelityFX DLLs, for AMD FSR and frame generation (HLE_FSR_PATH). Empty: found by itself (an fsr folder beside hle.exe, or the one Get AMD's DLLs fills)."
    Build           = 'Which copy of the engine starts: target\release or target\diag (same code, kept apart). Automatic takes Release when it is built.'
    Preset          = "Picks settings for this PC's card, RAM and processor at each start (HLE_PRESET). It sets World detail by graphics memory and keeps shaders in RAM from 60 GB. The log says what it picked."
    Console         = "How detailed the game's world is (--console). High is the full detail; Lower draws less, with smaller memory budgets, for 8-12 GB cards. Automatic: High from 14 GB of graphics memory."
    Output          = "The resolution the game draws at (HLE_RESOLUTION). 3440x1440 and 5120x1440 are native ultrawide: more to the sides, no black bars. Match this screen takes Windows' main screen (its native ultrawide size, else the largest 16:9 that fits). Lower: more fps, softer picture."
    Window          = "Fullscreen without borders, or a window (HLE_DISPLAY_MODE); Alt+Enter switches in game. Automatic: borderless, unless this PC sets HLE_DISPLAY_MODE or HLE_FULLSCREEN=0."
    FrameRate       = "The most frames per second the game runs at (HLE_FRAME_RATE). Unlimited: up to 1000, without waiting for the screen (tearing where Windows allows it). Frame generation adds its frames on top."
    Hdr             = 'HDR10 output: brighter highlights, deeper colour (HLE_HDR). Needs an HDR screen with HDR on in Windows display settings.'
    Counter         = 'The performance overlay from the first frame: fps, frame time and the engine''s counters (HLE_PERF_OVERLAY). F9 shows and hides it in game.'
    Fsr             = "AMD FSR draws at a lower resolution and upscales: more fps, a little less sharp (HLE_UPSCALER). Automatic: Performance (50 %) when AMD's DLLs are found, else the game's upscaler. Native AA: full resolution, FSR as anti-aliasing only."
    FrameGen        = "Adds generated frames between the game's own (HLE_FRAME_GENERATION): smoother, slightly more input delay. Needs AMD FSR on; not with AFMF in AMD Software. Best from 50 fps up."
    AntiLag         = 'AMD Anti-Lag 2 lowers input delay by reading your input as late as possible (HLE_ANTILAG2). Not active while frame generation runs.'
    SkipMovies      = 'Skips the logo and intro videos (HLE_SKIP_BINK). Recommended: Skip the intro videos. Skip all videos also stops the menu backgrounds, which then stay dark.'
    Controls        = "What you play with; Automatic starts on mouse and keyboard, then follows a controller (HLE_CONTROLS). The F10 menu's choice, when it has one, comes first. Controller: the mouse is left free. Mouse and keyboard: keys in controls.ini."
    Prompts         = "Which button icons the game shows; Automatic shows those of what you touched last (HLE_PROMPTS). The F10 menu's choice, when it has one, comes first; icons change at the next screen that shows them (HLE_PROMPTS_LIVE=0 in More: chosen once at the start)."
    Language        = "The language of the F10 menu, the panels and the messages (HLE_LANGUAGE)."
    GameLanguage    = "The language of the game's text, menus and subtitles; voices stay in English (HLE_GAME_LANGUAGE)."
    Mods            = 'Loads the .dll and .asi files from the mods folder beside hle.exe (HLE_NO_MODS). Turn off to rule mods out when something goes wrong.'
    PipelineThreads = "Processor threads that prepare the game's shaders at its menu (HLE_PRELOAD_THREADS). More finish sooner but use more RAM. Automatic: by processor and RAM, at most 24 at the menu; 8 in play on AMD cards. Max: as many as the free RAM lets, up to 32; past 24 not tested, the driver's compiler may crash."
    Cores           = "Which processor cores run the game's threads (HLE_CORES). Fastest cores: the large-cache CCD of an X3D, the performance cores of a hybrid; nothing bound when all cores are alike. One CCD also binds a regular Ryzen's."
    EmptyLists      = 'Leaves out GPU command lists with no work: +6.5 % average fps measured on an RX 7900 XTX (HLE_SKIP_EMPTY_LISTS). About 190 a frame; off with HLE_D3D12_DRED.'
    FrameTimes      = 'Writes every frame time to a file beside the log (HLE_FRAMETIMES): for measuring 1 % lows and pacing.'
    LogFile         = "Keeps each start's output in $logs, one file per start. Turn it on before a start you want to report."
    Stretch         = 'How the picture fills a window that is not 16:9: black bars, or stretched (HLE_STRETCH).'
    NoTearing       = 'No torn band across the picture, a little more latency (HLE_NO_TEARING). Leave it allowed on a FreeSync screen.'
    HdrMaxNits      = "The brightest the screen shows, told to the game in HDR (HLE_HDR_MAX_NITS). Set it by hand when highlights look flat or clipped."
    HdrPaperWhite   = 'How bright menus and HUD are in HDR (HLE_HDR_PAPER_WHITE).'
    Dlss            = "NVIDIA cards only: NVIDIA's DLSS does the upscaling in place of AMD FSR, at the size Upscaling picks (HLE_UPSCALER=dlss). A sharper, steadier picture than FSR at the same size, so a lower size (Performance) still looks good and gives more fps. It needs NVIDIA's file: Get NVIDIA's DLSS. With frame generation on, AMD FSR stays. Nothing changes on other cards."
    FsrVersion      = "Which AMD FSR runs: FSR 4 or FSR 3.1 (HLE_FSR_VERSION). On cards before RDNA 4, FSR 3.1 can show less blocky ghosting in motion. HLE_FSR_VERSION in Windows or More wins over this."
    Sharpening      = "FSR's sharpening of the upscaled picture; nothing with the game's upscaler (HLE_SHARPENING)."
    TextureDetail   = 'Textures one or two levels coarser everywhere, for a card whose memory fills up (HLE_TEXTURE_DETAIL).'
    Exposure        = 'How bright the picture is (HLE_EXPOSURE).'
    HudScale        = 'Experimental, ultrawide only: the radar size, anchored bottom left (HLE_HUD_SCALE).'
    HudPlacement    = 'Experimental, ultrawide only: the radar in the centre 16:9 area or at the screen edges (HLE_HUD_PLACEMENT).'
    MouseSens       = 'How fast the camera turns with the mouse (HLE_MOUSE_SENS; controls.ini can set it too).'
    MouseInvertY    = 'Moving the mouse up looks down (HLE_MOUSE_INVERT_Y).'
    DsTriggers      = "A PlayStation pad's adaptive triggers, as on PS5: resistance, the throttle notch (HLE_DS_TRIGGERS)."
    DsHaptics       = "A PlayStation pad's HD vibration over USB, from the game's vibration sounds (HLE_DS_HAPTICS)."
    VehicleCamera   = "In a car, whether the camera turns back behind it after you move it (HLE_VEHICLE_AUTO_CENTER). Automatic: controls.ini's value, else Always."
    KeyboardDriving = "W and S for throttle and brake in cars, boats and bikes (HLE_KEYBOARD_DRIVING). Automatic: controls.ini's value, else by its key profile (on with Classic)."
    LauncherLanguage = "The language of this window and of its messages. Same as Windows: Italian on an Italian Windows, else English. The game's and the F10 menu's are on the Game tab."
    AutoBackup      = "Before each Start, copies the saves in use to the backups, unless they are the same as the newest one; the oldest automatic ones past the number chosen are removed. They are in %LOCALAPPDATA%\hle\save-backups, names ending in -auto; Back up now copies and the ones made before a restore are never removed."
    Notify          = "A Windows notification when a long wait is over while you are in another window: the game ready at its menu after more than a minute of shader preparation, an update or an engine build done."
    CheckUpdates    = "When the launcher looks for a new version: by itself when it opens and after each game, or only when you press Check on the Update tab. Either way nothing is downloaded until you press Update now."
    KeepLogs        = "How many starts' files the logs folder keeps: run logs, their reports and frame times. Older ones go to the Recycle Bin; the newest is always kept. All: nothing is removed."
    DriverCache     = "Reads AMD's shader cache into memory while you wait on Home: a faster start after a long pause. Without it the driver reads it from the disk in game, about a minute. Partial: a part, the rest in game. Full: as much as the free RAM takes. Start stops it at once; it only reads. HLE_DRIVER_CACHE_WARM=0 in More is Off."
    StreamBudget    = "Graphics memory the game may fill with streamed textures and models (--stream-budget). Automatic: the game's own on cards from 10 GB; on smaller cards a third of the card's memory, never under 2048 MB. Too little and the loading screen never ends, or textures stay blurry or missing; too much and the card's memory overflows into the PC's RAM and the frame rate collapses. On a 4-8 GB card try the next size up when things stay missing. It wins over the Streaming budget of the game's F10 menu."
    NoRayTracing    = 'What a start does on a graphics card with no DirectX ray tracing (GTX 10 and 16 series, RX 5000, many integrated ones). Start with ray tracing off: the game starts and its ray-traced lighting is left out (HLE_ALLOW_NO_RT); not tested, the picture can look wrong and the game can stall or stop in 3D scenes. Do not start: the engine stops at once and says why. A card that has ray tracing is not changed.'
    DataDir         = "Where the game keeps its saves and settings (HLE_DATA_DIR). Empty: found by itself (%LOCALAPPDATA%\hle\data, or data_dir of hle.toml). The Saves tab picks it."
    More            = 'Any other engine setting, as NAME=value;NAME=value, over the ones above. docs/environment-variables.md lists them all.'
    LabEngine       = "The Lab's engine tests, as NAME=value;NAME=value. Passed at the start before More, which wins for the same name; empty: every one as in the release."
}
# The time of this start, for the files it names (frame times).
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'

# Every screen on the desktop as Windows has it now: @{ W; H; X; Y; Primary }, in real pixels (a display
# mode is never scaled by the PC's text size, 125 % or 150 %, as the sizes told to a program that is not
# DPI-aware are). -Screens (JSON) gives made-up ones in place of this PC's. None when they cannot be read.
function Get-Screens {
    if ($Screens) {
        # A variable first: Windows PowerShell's ConvertFrom-Json passes an array on as one object.
        $given = ConvertFrom-Json $Screens
        return @(foreach ($s in $given) { @{ W = [int]$s.W; H = [int]$s.H; X = [int]$s.X; Y = [int]$s.Y; Primary = [bool]$s.Primary } })
    }
    try {
        if (-not ('HleScreens.Displays' -as [type])) {
            Add-Type -Namespace HleScreens -Name Displays -MemberDefinition @'
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct Device {
    public int cb;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Name;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Text;
    public int Flags;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Id;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Key;
}
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct Mode {
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string DeviceName;
    public short SpecVersion, DriverVersion, Size, DriverExtra;
    public int Fields, X, Y, Orientation, FixedOutput;
    public short Color, Duplex, YResolution, TTOption, Collate;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string FormName;
    public short LogPixels;
    public int BitsPerPel, Width, Height, DisplayFlags, Frequency, IcmMethod, IcmIntent, MediaType, DitherType, Reserved1, Reserved2, PanningWidth, PanningHeight;
}
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
static extern bool EnumDisplayDevicesW(string device, int index, ref Device dd, int flags);
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
static extern bool EnumDisplaySettingsW(string device, int mode, ref Mode dm);
// Each screen on the desktop: width, height, x, y, 1 if it is the main one.
public static System.Collections.Generic.List<int[]> All() {
    var list = new System.Collections.Generic.List<int[]>();
    for (int i = 0; i < 64; i++) {
        var d = new Device(); d.cb = Marshal.SizeOf(typeof(Device));
        if (!EnumDisplayDevicesW(null, i, ref d, 0)) break;
        if ((d.Flags & 1) == 0) continue; // DISPLAY_DEVICE_ATTACHED_TO_DESKTOP
        var m = new Mode(); m.Size = (short)Marshal.SizeOf(typeof(Mode));
        if (!EnumDisplaySettingsW(d.Name, -1, ref m)) continue; // ENUM_CURRENT_SETTINGS
        list.Add(new int[] { m.Width, m.Height, m.X, m.Y, (d.Flags & 4) != 0 ? 1 : 0 }); // DISPLAY_DEVICE_PRIMARY_DEVICE
    }
    return list;
}
'@
        }
        @([HleScreens.Displays]::All() | ForEach-Object { @{ W = $_[0]; H = $_[1]; X = $_[2]; Y = $_[3]; Primary = ($_[4] -eq 1) } })
    } catch { @() }
}

# The screen the title opens on, of these: Windows' main one, as the engine places its window on the
# main screen's work area (crates\hle-system\src\modules\lifecycle.rs, fit). Windows puts the main one at
# 0,0, the next way to know it; else the first. $null when there are none.
function Select-GameScreen($List) {
    $all = @($List | Where-Object { $_ -and $_.W -gt 0 -and $_.H -gt 0 })
    if (-not $all.Count) { return $null }
    $main = @($all | Where-Object { $_.Primary })
    if ($main.Count) { return $main[0] }
    $origin = @($all | Where-Object { $_.X -eq 0 -and $_.Y -eq 0 })
    if ($origin.Count) { return $origin[0] }
    $all[0]
}

# What this PC is, asked once: the cards, the processor, the RAM and the screen's size (the preset is the
# engine's generic one, which reads them itself at each start).
function Get-PcInfo {
    if ($script:pcInfo) { return $script:pcInfo }
    $info = @{ Cards = @(); Cpu = ''; Threads = [Environment]::ProcessorCount; RamGB = 0; Screen = ''; Screens = 0; Preset = 'auto' }
    # The screen the title opens on: Windows' main one (below). The card's own size is the fallback only:
    # a card with two screens says one of them, not always the main one.
    $all = @(Get-Screens)
    $main = Select-GameScreen $all
    if ($main) { $info.Screen = '{0}x{1}' -f $main.W, $main.H; $info.Screens = $all.Count }
    try {
        $video = @(Get-CimInstance Win32_VideoController -ErrorAction Stop)
        $info.Cards = @($video | ForEach-Object { $_.Name } | Where-Object { $_ })
        $shown = @($video | Where-Object { $_.CurrentHorizontalResolution -gt 0 })
        if ($shown.Count -and -not $info.Screen -and -not $Screens) { $info.Screen = '{0}x{1}' -f $shown[0].CurrentHorizontalResolution, $shown[0].CurrentVerticalResolution }
        $info.Cpu = ((Get-CimInstance Win32_Processor -ErrorAction Stop | Select-Object -First 1).Name -replace '\s+', ' ').Trim()
        $info.RamGB = [int][math]::Round((Get-CimInstance Win32_ComputerSystem -ErrorAction Stop).TotalPhysicalMemory / 1GB)
    } catch { }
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

# The title's own sizes (crates\hle-loader\src\resolution.rs, MODES), all 16:9.
$wideSizes = @('3840x2160', '2560x1440', '1920x1080', '1664x936', '1280x720')
# The native ultrawide outputs the engine makes on the retail build (apps\hle\src\run.rs, before
# hooks::ultrawide_output): a wider picture, not a 16:9 one between black bars. With their labels.
$nativeWide = [ordered]@{ '5120x1440' = '5120x1440 (32:9 ultrawide)'; '3440x1440' = '3440x1440 (21:9 ultrawide)' }

# -Spec: the tables above as JSON for hle-launcher.exe, which carries them (launcher/src/ui/spec.json,
# checked against this by its tests). The Output choices are the fixed ones (-Facts says this screen's).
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
    $exact = "$($screen.W)x$($screen.H)"
    if ($nativeWide.Contains($exact)) { return $exact }
    foreach ($m in $wideSizes) {
        $size = $m -split 'x'
        if ([int]$size[0] -le $screen.W -and [int]$size[1] -le $screen.H) { return $m }
    }
    '1280x720'
}

# The resolutions the window offers: the title's own, the screen's, and its other sizes.
function Get-OutputOptions {
    $mode = Get-ScreenMode
    $list = @(@('title', '3840x2160 (game default)'),
        @('screen', $(if ($mode -ne 'title') { "Match this screen ($mode)" } else { 'Match this screen' })))
    # The native ultrawide sizes only where they fit: an ultrawide screen at least that large.
    $screen = Get-Screen
    foreach ($m in $nativeWide.Keys) {
        $size = $m -split 'x'
        if ($screen -and $screen.W -ge [int]$size[0] -and $screen.H -ge [int]$size[1] -and $screen.W / $screen.H -ge 2.2) {
            $list += , @($m, $nativeWide[$m])
        }
    }
    foreach ($m in $wideSizes) { if ($m -ne '3840x2160') { $list += , @($m, $m) } }
    $list
}

# -ScreenCheck: the screen picked and what Match this screen makes of it (-Screens for made-up ones).
if ($ScreenCheck) {
    $pc = Get-PcInfo
    $json = [ordered]@{ screen = $pc.Screen; screens = $pc.Screens; mode = (Get-ScreenMode)
        outputs = @(Get-OutputOptions | ForEach-Object { $_[0] })
    } | ConvertTo-Json -Compress
    if ($Log) { [IO.File]::WriteAllText($Log, $json, (New-Object Text.UTF8Encoding $false)) } else { $json }
    exit 0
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

# Where a copy of the game is kept on this PC, when no path is picked and hle.toml names none that is
# here (a new PC, or choices from another PC). Looked for in the places games are put, a few folders
# deep, with a cap on the folders and the time:
#   - the folder this one was found in last time (%LOCALAPPDATA%\hle\game-found.txt), checked again;
#   - beside the repository, the Desktop, Documents and Downloads as Windows names them (moved to
#     OneDrive or another drive too: [Environment]::GetFolderPath and the shell's own folders);
#   - on every fixed and USB drive: the Xbox app's games folder, read from the hidden .GamingRoot file
#     the app writes at the drive's root (its folder may have any name: XboxGames by default, where a
#     game is <folder>\<game>\Content), and the usual games folders (Games, XboxGames, Epic Games, ...);
#   - Steam's libraries (steamapps\libraryfolders.vdf);
#   - each drive's own root, two folders down.
# A folder is a copy when it holds MicrosoftGame.config. Preferred: the same executable's name
# ($ExeName), then the same folder name ($FolderName), then one beside this repository. Where it looked
# goes to $searchLog and to %LOCALAPPDATA%\hle\logs\game-search.log. '' if none.
$foundFile = Join-Path $kept 'game-found.txt'
$searchLogFile = Join-Path $logs 'game-search.log'
$searchLog = New-Object Collections.Generic.List[string]
$searchSeconds = 0.0
# At most this many folders looked into, and this long, for a whole search.
$searchFolders = 25000
$searchTime = 12
# Folders never gone into: Windows' own, other programs' data, build folders.
$searchSkip = @('Windows', '$Recycle.Bin', 'System Volume Information', '$WINDOWS.~BT', '$WinREAgent', 'Recovery', 'ProgramData',
    'AppData', 'WindowsApps', 'node_modules', '.git', 'target', 'Config.Msi', 'MSOCache', 'PerfLogs', 'Intel', 'AMD', 'NVIDIA',
    'Windows Kits', 'WindowsPowerShell', 'Common Files', 'Reference Assemblies', 'dotnet', 'Python', 'cache', 'Caches')

# A shell folder as Windows names it now (moved ones too), '' if not known: one .NET knows by its name,
# else one the shell knows (shell:Downloads).
function Get-ShellFolder([string]$Name, [string]$Shell) {
    if ($Name) {
        try {
            $p = [Environment]::GetFolderPath($Name)
            if ($p) { return $p }
        } catch { }
    }
    if ($Shell) {
        try {
            $p = (New-Object -ComObject Shell.Application).NameSpace("shell:$Shell").Self.Path
            if ($p -and (Test-Path -LiteralPath $p -PathType Container)) { return $p }
        } catch { }
    }
    ''
}

# The games folders the Xbox app keeps on a drive, from the .GamingRoot file at its root: "RGBX", a
# count, then the folders as UTF-16 text, each ended by a zero (relative to the drive's root).
function Read-GamingRoot([string]$Drive) {
    $f = Join-Path $Drive '.GamingRoot'
    if (-not (Test-Path -LiteralPath $f -PathType Leaf)) { return @() }
    try { $b = [IO.File]::ReadAllBytes($f) } catch { return @() }
    if ($b.Length -lt 6 -or $b.Length -gt 65536) { return @() }
    $at = $(if ([Text.Encoding]::ASCII.GetString($b, 0, 4) -eq 'RGBX') { 8 } else { 0 })
    if ($b.Length -le $at) { return @() }
    $n = ($b.Length - $at) - (($b.Length - $at) % 2)
    $text = [Text.Encoding]::Unicode.GetString($b, $at, $n)
    @($text -split [char]0 | ForEach-Object { $_.Trim() } | Where-Object { $_ -and $_ -notmatch '[\x00-\x1f<>|"?*]' } | ForEach-Object {
            if ($_ -match '^[A-Za-z]:') { $_ } else { Join-Path $Drive $_.TrimStart('\') }
        })
}

# Steam's library folders (their steamapps\common), from libraryfolders.vdf.
function Get-SteamLibraries {
    $steam = @()
    try { $steam += (Get-ItemProperty -LiteralPath 'HKCU:\Software\Valve\Steam' -Name SteamPath -ErrorAction Stop).SteamPath } catch { }
    if (${env:ProgramFiles(x86)}) { $steam += (Join-Path ${env:ProgramFiles(x86)} 'Steam') }
    $libs = @()
    foreach ($s in @($steam | Where-Object { $_ })) {
        $s = $s -replace '/', '\'
        $libs += (Join-Path $s 'steamapps\common')
        $vdf = Join-Path $s 'steamapps\libraryfolders.vdf'
        if (Test-Path -LiteralPath $vdf -PathType Leaf) {
            try {
                foreach ($m in [regex]::Matches([IO.File]::ReadAllText($vdf), '"path"\s+"([^"]+)"')) {
                    $libs += (Join-Path ($m.Groups[1].Value -replace '\\\\', '\') 'steamapps\common')
                }
            } catch { }
        }
    }
    @($libs | Select-Object -Unique)
}

# The places looked in, in order: @(@{ Path; Depth; Why }).
function Get-SearchPlaces {
    $places = New-Object Collections.Generic.List[object]
    $add = { param($p, [int]$depth, [string]$why) if ($p) { $places.Add(@{ Path = [string]$p; Depth = $depth; Why = $why }) } }
    & $add (Split-Path $repo -Parent) 2 'beside the repository'
    & $add (Get-ShellFolder 'Desktop' '') 3 'Desktop'
    & $add (Get-ShellFolder 'MyDocuments' '') 3 'Documents'
    & $add (Get-ShellFolder '' 'Downloads') 3 'Downloads'
    if ($env:USERPROFILE) { & $add (Join-Path $env:USERPROFILE 'Downloads') 3 'Downloads' }
    if ($env:OneDrive) { & $add $env:OneDrive 3 'OneDrive' }
    $drives = @()
    try { $drives = @([IO.DriveInfo]::GetDrives() | Where-Object { ($_.DriveType -eq 'Fixed' -or $_.DriveType -eq 'Removable') -and $_.IsReady }) } catch { }
    foreach ($d in $drives) {
        $root = $d.RootDirectory.FullName
        foreach ($g in @(Read-GamingRoot $root)) { & $add $g 2 "Xbox app games folder on $root (.GamingRoot)" }
        foreach ($sub in @('XboxGames', 'Games', 'Game', 'Giochi', 'Epic Games', 'GOG Games', 'SteamLibrary\steamapps\common',
                'Program Files\ModifiableWindowsApps', 'Program Files\Epic Games', 'Program Files (x86)\Steam\steamapps\common')) {
            & $add (Join-Path $root $sub) 2 "games folder on $root"
        }
    }
    foreach ($lib in @(Get-SteamLibraries)) { & $add $lib 2 'Steam library' }
    foreach ($d in $drives) { & $add $d.RootDirectory.FullName 2 "$($d.DriveType.ToString().Replace('Removable', 'USB').ToLower()) drive $($d.RootDirectory.FullName)" }
    # Each folder once (the first, the deepest look wins as it comes first or the same).
    $seen = @{}
    @($places | Where-Object {
            $k = $_.Path.TrimEnd('\').ToLowerInvariant()
            if ($seen.ContainsKey($k)) { $false } else { $seen[$k] = $true; $true }
        })
}

function Add-SearchNote([string]$Text) { $script:searchLog.Add($Text) }

function Search-GameDir([string]$ExeName, [string]$FolderName) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $script:searchLog.Clear()
    $beside = (Split-Path $repo -Parent)
    $found = New-Object Collections.Generic.List[string]
    $budget = $searchFolders
    $hint = [bool]($ExeName -or $FolderName)
    $pick = {
        if ($ExeName) { foreach ($c in $found) { if (@(Get-ManifestExeNames $c) -contains $ExeName) { return $c } } }
        if ($FolderName) { foreach ($c in $found) { if ((Split-Path $c -Leaf) -ieq $FolderName) { return $c } } }
        foreach ($c in $found) { if (Test-Inside $c $beside) { return $c } }
        if ($found.Count) { return $found[0] }
        ''
    }
    $skip = @{}
    foreach ($n in $searchSkip) { $skip[$n.ToLowerInvariant()] = $true }
    $done = @{}
    foreach ($place in @(Get-SearchPlaces)) {
        if (-not (Test-Path -LiteralPath $place.Path -PathType Container)) { continue }
        if ($clock.Elapsed.TotalSeconds -gt $searchTime -or $budget -le 0) {
            Add-SearchNote "stopped: the search's cap ($searchFolders folders, $searchTime s) was reached before $($place.Path)"
            break
        }
        $looked = 0
        $hits = 0
        $other = 0
        $queue = New-Object Collections.Generic.Queue[object]
        $queue.Enqueue(@($place.Path, 0))
        while ($queue.Count -and $budget -gt 0 -and $clock.Elapsed.TotalSeconds -le $searchTime) {
            $item = $queue.Dequeue()
            $dir = [string]$item[0]
            $key = $dir.TrimEnd('\').ToLowerInvariant()
            if ($done.ContainsKey($key)) { continue }
            $done[$key] = $true
            $looked++
            $budget--
            if (Test-Path -LiteralPath (Join-Path $dir 'MicrosoftGame.config') -PathType Leaf) {
                # Other games of the Xbox app (PC ones) have a manifest too: only a console title's counts.
                if (Test-ConsoleManifest $dir) { $found.Add($dir); $hits++ } else { $other++ }
                continue
            }
            if ($item[1] -ge $place.Depth) { continue }
            try {
                foreach ($sub in [IO.Directory]::EnumerateDirectories($dir)) {
                    $leaf = [IO.Path]::GetFileName($sub)
                    if ($skip.ContainsKey($leaf.ToLowerInvariant()) -or $leaf.StartsWith('.')) { continue }
                    $queue.Enqueue(@($sub, ($item[1] + 1)))
                }
            } catch { }
        }
        Add-SearchNote ("looked in {0} ({1}, {2} folders deep): {3} folders{4}{5}" -f $place.Path, $place.Why, $place.Depth, $looked,
            $(if ($hits) { ", found $hits" } else { '' }), $(if ($other) { ", $other other game(s) skipped (not an Xbox Series title)" } else { '' }))
        # A copy found and nothing to prefer among several, or the one preferred: no need to look further.
        if ($found.Count -and -not $hint) { break }
        $same = @($found | Where-Object { ($ExeName -and @(Get-ManifestExeNames $_) -contains $ExeName) -or ($FolderName -and (Split-Path $_ -Leaf) -ieq $FolderName) })
        if ($same.Count) { break }
    }
    $script:searchSeconds = $clock.Elapsed.TotalSeconds
    $result = & $pick
    Add-SearchNote ([string]::Format($en, '{0} in {1:0.0} s: {2}', $(if ($result) { 'found' } else { 'not found' }), $script:searchSeconds,
            $(if ($result) { $result } else { 'no folder with MicrosoftGame.config in the places above' })))
    foreach ($c in $found) { if ($c -ne $result) { Add-SearchNote "also a copy: $c" } }
    try {
        New-Item -ItemType Directory -Force $logs | Out-Null
        $head = "Game search $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss') (hle launcher)"
        [IO.File]::WriteAllLines($searchLogFile, [string[]](@($head) + $script:searchLog), (New-Object Text.UTF8Encoding $false))
    } catch { }
    $result
}

# Whether a folder with a MicrosoftGame.config holds a console title, as the games this engine runs are:
# an executable its manifest names, there, 64-bit, importing DLLs this PC has not (the console's own, which
# the engine serves). A PC game of the Xbox app has a manifest too, and imports only this PC's DLLs.
function Test-ConsoleManifest([string]$Dir) {
    foreach ($n in @(Get-ManifestExeNames $Dir)) {
        $exe = Join-Path $Dir $n
        if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { continue }
        $pe = Read-PeImports $exe
        if ($pe -and $pe.Machine -eq 0x8664 -and @(Get-ForeignImports $exe $pe.Dlls).Count) { return $true }
    }
    $false
}

# The folder the game was found in last time, when it still holds the game ('' if not).
function Get-FoundBefore {
    if (-not (Test-Path -LiteralPath $foundFile -PathType Leaf)) { return '' }
    try { $d = ([IO.File]::ReadAllText($foundFile)).Trim() } catch { return '' }
    if ($d -and (Test-Path -LiteralPath (Join-Path $d 'MicrosoftGame.config') -PathType Leaf)) { $d } else { '' }
}

function Save-FoundBefore([string]$Dir) {
    try {
        New-Item -ItemType Directory -Force $kept | Out-Null
        [IO.File]::WriteAllText($foundFile, $Dir, (New-Object Text.UTF8Encoding $false))
    } catch { }
}

# Your copy's executable: the one picked, when it is still there (the choices may come from another
# PC); else that in HLE_GAME_DIR or in the game folder of hle.toml; else the one found last time; else a
# copy found on this PC. @{ Path; From }.
function Resolve-Exe($S) {
    if ($S.Exe -and (Test-Path -LiteralPath $S.Exe -PathType Leaf)) { return @{ Path = $S.Exe; From = 'picked with Browse' } }
    $dir = $env:HLE_GAME_DIR
    $from = 'HLE_GAME_DIR'
    if (-not $dir) { $dir = Get-ConfigValue (Get-ConfigPath $S) 'game_dir'; $from = 'game_dir of hle.toml' }
    $why = $(if ($S.Exe) { ' (the path picked is not on this PC)' } else { '' })
    $found = Find-TitleExe $dir
    if ($found) { return @{ Path = $found; From = "$from$why" } }
    $before = Get-FoundBefore
    if ($before -and ($found = Find-TitleExe $before)) { return @{ Path = $found; From = "found on this PC earlier$why" } }
    if ($null -eq $script:exeFound) {
        $exeName = $(if ($S.Exe) { Split-Path $S.Exe -Leaf } else { '' })
        $folderName = $(if ($dir) { Split-Path $dir -Leaf } else { '' })
        $script:exeFound = Search-GameDir $exeName $folderName
        if ($script:exeFound) { Save-FoundBefore $script:exeFound }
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
# The DLL the engine looks for in that folder (HLE_FSR_PATH).
$ffxLoader = 'amd_fidelityfx_loader_dx12.dll'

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
            if ((Test-Path -LiteralPath (Join-Path $d $ffxLoader) -PathType Leaf) -and -not (Get-RepoAbove $d)) { return $d }
        }
    }
    ''
}

# AMD's DLLs: the folder picked (when it is still there: the choices may come from another PC), or
# HLE_FSR_PATH of this PC's, the fsr folder beside hle.exe (where the engine looks by itself), or one
# found on this PC. @{ Path; From }.
function Find-FidelityFX($S) {
    $hasDll = { param($d) $d -and (Test-Path -LiteralPath (Join-Path $d $ffxLoader) -PathType Leaf) }
    $why = $(if ($S.FidelityFX) { ' (the picked folder is not here)' } else { '' })
    if (& $hasDll $S.FidelityFX) { return @{ Path = $S.FidelityFX; From = 'picked' } }
    if (& $hasDll $env:HLE_FSR_PATH) { return @{ Path = $env:HLE_FSR_PATH; From = 'HLE_FSR_PATH' } }
    # The engine's own place: an fsr folder beside hle.exe.
    $beside = Join-Path $repo "target\$(Resolve-Build $S)\fsr"
    if (& $hasDll $beside) { return @{ Path = $beside; From = 'beside hle.exe' } }
    if ($null -eq $script:ffxFound) {
        $gameExe = (Resolve-Exe $S).Path
        $gameDir = $(if ($gameExe) { Split-Path $gameExe -Parent } else { '' })
        $script:ffxFound = Search-FidelityFX $gameDir
    }
    if (-not $script:ffxFound) { return @{ Path = ''; From = '' } }
    $where = $(if ($script:ffxFound -eq $ffxHome) { 'where Get AMD''s DLLs puts them' } else { 'on this PC' })
    @{ Path = $script:ffxFound; From = "found $where$why" }
}

# One file got from AMD, checked as Get AMD's DLLs checks it: its size, its SHA-256 against $ffxFiles
# and, for a DLL, AMD's signature. '' when right, else what is wrong.
function Test-FidelityFXFile([string]$Path, $F) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return "$($F.Name) is not there" }
    $len = (Get-Item -LiteralPath $Path).Length
    if ($len -ne $F.Bytes) { return "$($F.Name) has $len bytes, not AMD's $($F.Bytes)" }
    $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash
    if ($sha -ne $F.Sha) { return "$($F.Name) is not the file AMD published (its SHA-256 is $sha)" }
    if ($F.Name -like '*.dll') {
        $sig = Get-AuthenticodeSignature -LiteralPath $Path
        if ($sig.Status -ne 'Valid' -or -not $sig.SignerCertificate -or $sig.SignerCertificate.Subject -notmatch 'Advanced Micro Devices') {
            return "$($F.Name) does not carry AMD's signature (Windows says $($sig.Status))"
        }
    }
    ''
}

# The DLLs Get AMD's DLLs left in $Into, each checked again against AMD's bytes and signature: they stay
# right across the window's updates (they live in %LOCALAPPDATA%\hle, which no update touches), so they
# are kept rather than downloaded again. @() when all are right, else what is wrong with each.
function Test-FidelityFXKept([string]$Into) {
    if (-not (Test-Path -LiteralPath $Into -PathType Container)) { return @("$Into is not there") }
    @($ffxFiles | ForEach-Object { Test-FidelityFXFile (Join-Path $Into $_.Name) $_ } | Where-Object { $_ })
}

# Gets AMD's DLLs from AMD's repository into $Into, saying each step with $Say: those already there
# are checked first and, all right, kept (nothing downloaded); else into a folder of their own first,
# each file checked (its size, its SHA-256 against $ffxFiles, a DLL's signature by AMD), and only all
# of them checked take the place of what $Into held. 0 if got or kept, else 1.
function Get-FidelityFXFromAmd([string]$Into, [scriptblock]$Say) {
    if (Test-Path -LiteralPath $Into -PathType Container) {
        & $Say "Checking the DLLs already in $Into against the bytes AMD published and AMD's signature..."
        $wrong = @(Test-FidelityFXKept $Into)
        if (-not $wrong.Count) {
            & $Say "Already here: $($ffxFiles.Count) files in $Into, the same bytes AMD published, the DLLs signed by AMD. Nothing downloaded."
            return 0
        }
        & $Say "Not all right ($($wrong -join '; ')): getting them again from AMD."
    }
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
            $wrong = Test-FidelityFXFile $to $f
            if ($wrong) { throw "$wrong, as downloaded" }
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

# Where the window gets NVIDIA's DLSS into (Get NVIDIA's DLSS), kept across updates as AMD's folder is.
$dlssHome = Join-Path $kept 'dlss'
# NVIDIA's DLSS as NVIDIA publishes it in its own DLSS SDK repository (NVIDIA/DLSS, tag v310.9.16, the
# release DLL for 64-bit Windows, and NVIDIA's license beside it): each file got here must be these bytes
# (SHA-256), and the DLL signed by NVIDIA as well. NVIDIA's license allows it on NVIDIA cards only: the
# window offers it only on a card whose maker is NVIDIA (0x10de).
$dlssVersion = '310.9.16'
$dlssSource = "https://github.com/NVIDIA/DLSS/raw/v$dlssVersion"
$dlssFiles = @(
    @{ From = 'lib/Windows_x86_64/rel/nvngx_dlss.dll'; Name = 'nvngx_dlss.dll'; Bytes = 58956912
        Sha = 'D00B5B0AB29C3CA101B70C3A5ECB3A01B7EF33766A3383A28A18623083E6123E' }
    @{ From = 'LICENSE.txt'; Name = 'NVIDIA-DLSS-SDK-license.txt'; Bytes = 26620
        Sha = 'D4216E39EBEF5F9B50A6712EBB37BEEB5379862A67733A9999C651F21592AAF0' }
)
$dlssMB = [int][math]::Round((($dlssFiles | ForEach-Object { $_.Bytes } | Measure-Object -Sum).Sum) / 1MB)
# The DLL NGX looks for in the model folder (HLE_DLSS_PATH).
$dlssDll = 'nvngx_dlss.dll'

# The maker of the graphics card the engine starts on, as DXGI names it (0x10de NVIDIA, 0x1002 AMD,
# 0x8086 Intel; 0 when not known): what the window read from DXGI itself (HLE_LAUNCHER_VENDOR), else
# Windows' own list of DXGI adapters (HKLM\SOFTWARE\Microsoft\DirectX, each with its VendorId and its own
# memory), the one with the most memory of its own, as the engine's high-performance pick takes the
# discrete card; else the first video controller Windows lists. A card taken out of the PC stays on that
# list, last seen before the list itself was: it does not count.
$cardVendor = $null
$cardName = ''
function Get-CardVendor {
    if ($null -ne $script:cardVendor) { return $script:cardVendor }
    # The window names the maker of the card it found (and whether it is an RTX card, HLE_LAUNCHER_RTX);
    # the launcher's tests stand in another's.
    if ($env:HLE_LAUNCHER_VENDOR -match '^0x([0-9a-fA-F]{1,4})$') { $script:cardVendor = [Convert]::ToInt32($Matches[1], 16); return $script:cardVendor }
    $vendor = 0
    $name = ''
    try {
        $best = -1
        $list = 'HKLM:\SOFTWARE\Microsoft\DirectX'
        $seen = (Get-ItemProperty -LiteralPath $list -ErrorAction Stop).LastSeen
        foreach ($k in @(Get-ChildItem -LiteralPath $list -ErrorAction Stop)) {
            $p = Get-ItemProperty -LiteralPath $k.PSPath -ErrorAction SilentlyContinue
            if (-not $p -or $null -eq $p.VendorId -or [uint32]$p.VendorId -eq 0x1414) { continue }
            # Last seen over a minute before the list (in 100 ns): a card no longer in this PC.
            if ($seen -and $p.LastSeen -and ([double]$seen - [double]$p.LastSeen) -gt 6e8) { continue }
            $mem = $(if ($null -ne $p.DedicatedVideoMemory) { [double]$p.DedicatedVideoMemory } else { 0 })
            if ($mem -gt $best) { $best = $mem; $vendor = [int][uint32]$p.VendorId; $name = "$($p.Description)" }
        }
    } catch { }
    if (-not $vendor) {
        try {
            $vc = @(Get-CimInstance Win32_VideoController -ErrorAction Stop | Where-Object { $_.PNPDeviceID -match 'VEN_([0-9A-F]{4})' }) | Select-Object -First 1
            if ($vc -and $vc.PNPDeviceID -match 'VEN_([0-9A-F]{4})') { $vendor = [Convert]::ToInt32($Matches[1], 16); $name = "$($vc.Name)" }
        } catch { }
    }
    $script:cardName = $name
    $script:cardVendor = $vendor
    $vendor
}
function Test-NvidiaCard { (Get-CardVendor) -eq 0x10de }
# A card NVIDIA's DLSS runs on: an NVIDIA RTX (GTX, MX and older have no DLSS). The window tells
# (HLE_LAUNCHER_RTX, from DXGI's name of the card); else the name Windows lists; the launcher's tests,
# which name only a maker, stand in an RTX card.
function Test-DlssCard {
    if (-not (Test-NvidiaCard)) { return $false }
    if ($env:HLE_LAUNCHER_RTX -in @('0', '1')) { return $env:HLE_LAUNCHER_RTX -eq '1' }
    if ($env:HLE_LAUNCHER_VENDOR) { return $true }
    $script:cardName -match '\bRTX\b'
}

# Whether folder $Dir holds file $Name; false (never a stop) for a path this PC cannot have, as a drive
# that is not there.
function Test-FileIn([string]$Dir, [string]$Name) {
    if (-not $Dir) { return $false }
    try { Test-Path -LiteralPath ([IO.Path]::Combine($Dir, $Name)) -PathType Leaf } catch { $false }
}

# A variable the start sets through the extra settings (More, over the Lab's engine tests), '' if none.
function Get-MoreValue($S, [string]$Name) {
    $found = ''
    foreach ($list in @($S.LabEngine, $S.More)) {
        foreach ($pair in ("$list" -split ';' | Where-Object { $_.Trim() })) {
            $k, $v = $pair -split '=', 2
            if ($null -ne $v -and $k.Trim() -eq $Name) { $found = $v.Trim().Trim("'", '"') }
        }
    }
    $found
}

# NVIDIA's DLSS on this PC: HLE_DLSS_PATH of this PC's, the dlss folder beside hle.exe (where the engine
# looks by itself), or the folder Get NVIDIA's DLSS fills. @{ Path; From }.
function Find-Dlss($S) {
    $hasDll = { param($d) Test-FileIn $d $dlssDll }
    # The extra settings' HLE_DLSS_PATH is what the engine gets (it wins over the launcher's own).
    $more = Get-MoreValue $S 'HLE_DLSS_PATH'
    if (& $hasDll $more) { return @{ Path = $more; From = 'HLE_DLSS_PATH in More' } }
    if (& $hasDll $env:HLE_DLSS_PATH) { return @{ Path = $env:HLE_DLSS_PATH; From = 'HLE_DLSS_PATH' } }
    $beside = Join-Path $repo "target\$(Resolve-Build $S)\dlss"
    if (& $hasDll $beside) { return @{ Path = $beside; From = 'beside hle.exe' } }
    if (& $hasDll $dlssHome) { return @{ Path = $dlssHome; From = "where Get NVIDIA's DLSS puts it" } }
    @{ Path = ''; From = '' }
}

# Whether a start with these choices hands the upscaling to NVIDIA's DLSS: an NVIDIA card, its file here,
# DLSS not turned off, upscaling on and no frame generation (which stays AMD FSR's), and no other
# upscaler named in the extra settings (HLE_UPSCALER there wins).
function Test-DlssUsed($S) {
    $named = Get-MoreValue $S 'HLE_UPSCALER'
    $S.Dlss -ne 'off' -and $S.Fsr -ne 'off' -and $S.FrameGen -eq 'off' -and (-not $named -or $named -eq 'dlss') -and (Test-DlssCard) -and [bool](Find-Dlss $S).Path
}

# One file got from NVIDIA, checked as Get NVIDIA's DLSS checks it: its size, its SHA-256 against
# $dlssFiles and, for the DLL, NVIDIA's signature. '' when right, else what is wrong.
function Test-DlssFile([string]$Path, $F) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return "$($F.Name) is not there" }
    $len = (Get-Item -LiteralPath $Path).Length
    if ($len -ne $F.Bytes) { return "$($F.Name) has $len bytes, not NVIDIA's $($F.Bytes)" }
    $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash
    if ($sha -ne $F.Sha) { return "$($F.Name) is not the file NVIDIA published (its SHA-256 is $sha)" }
    if ($F.Name -like '*.dll') {
        $sig = Get-AuthenticodeSignature -LiteralPath $Path
        if ($sig.Status -ne 'Valid' -or -not $sig.SignerCertificate -or $sig.SignerCertificate.Subject -notmatch '(^|, )O=NVIDIA Corporation(,|$)') {
            return "$($F.Name) does not carry NVIDIA's signature (Windows says $($sig.Status))"
        }
    }
    ''
}

# The files Get NVIDIA's DLSS left in $Into, each checked again: @() when all are right, else what is
# wrong with each.
function Test-DlssKept([string]$Into) {
    if (-not (Test-Path -LiteralPath $Into -PathType Container)) { return @("$Into is not there") }
    @($dlssFiles | ForEach-Object { Test-DlssFile (Join-Path $Into $_.Name) $_ } | Where-Object { $_ })
}

# Gets NVIDIA's DLSS from NVIDIA's repository into $Into, as Get AMD's DLLs does AMD's: those already
# there checked first and, all right, kept; else into a folder of their own first, each file checked,
# and only all of them checked take the place of what $Into held. 0 if got or kept, else 1.
function Get-DlssFromNvidia([string]$Into, [scriptblock]$Say) {
    if (Test-Path -LiteralPath $Into -PathType Container) {
        & $Say "Checking the files already in $Into against the bytes NVIDIA published and NVIDIA's signature..."
        $wrong = @(Test-DlssKept $Into)
        if (-not $wrong.Count) {
            & $Say "Already here: NVIDIA's DLSS $dlssVersion in $Into, the same bytes NVIDIA published, signed by NVIDIA. Nothing downloaded."
            return 0
        }
        & $Say "Not all right ($($wrong -join '; ')): getting them again from NVIDIA."
    }
    if (Get-Process -Name hle -ErrorAction SilentlyContinue) { & $Say 'Not now: hle.exe is running, and it may hold the DLL open.'; return 1 }
    $part = "$Into.part"
    $web = $null
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part -Recurse -Force }
        New-Item -ItemType Directory -Force $part | Out-Null
        $web = New-Object Net.WebClient
        $web.Headers['User-Agent'] = 'hle-d3d12-amd start window'
        $i = 0
        foreach ($f in $dlssFiles) {
            $i++
            & $Say ([string]::Format($en, "{0}/{1}: {2} ({3:N1} MB) from NVIDIA's DLSS SDK, v{4}...", $i, $dlssFiles.Count, $f.Name, ($f.Bytes / 1MB), $dlssVersion))
            $to = Join-Path $part $f.Name
            $web.DownloadFile("$dlssSource/$($f.From)", $to)
            $wrong = Test-DlssFile $to $f
            if ($wrong) { throw "$wrong, as downloaded" }
        }
        # The checked files take the place of the old ones one by one (what else the folder holds stays),
        # each move tried again for a few seconds: an antivirus may still hold a file just written.
        New-Item -ItemType Directory -Force $Into | Out-Null
        foreach ($f in $dlssFiles) {
            $from = Join-Path $part $f.Name
            for ($try = 1; ; $try++) {
                try { Move-Item -LiteralPath $from -Destination (Join-Path $Into $f.Name) -Force -ErrorAction Stop; break }
                catch { if ($try -ge 10) { throw "$($f.Name) could not be put in $Into ($($_.Exception.Message))" }; Start-Sleep -Milliseconds 500 }
            }
        }
        Remove-Item -LiteralPath $part -Recurse -Force -ErrorAction SilentlyContinue
        & $Say "Got: NVIDIA's DLSS $dlssVersion in $Into, the same bytes NVIDIA published, signed by NVIDIA. NVIDIA's license is beside it."
        0
    } catch {
        & $Say "Not got: $($_.Exception.Message). Nothing was kept."
        Remove-Item -LiteralPath $part -Recurse -Force -ErrorAction SilentlyContinue
        1
    } finally { if ($web) { $web.Dispose() } }
}

# The Agility SDK's two DLLs, kept once for every copy on this PC (%LOCALAPPDATA%\hle\agility): Get
# leaves them there once checked, with their SHA-256 in sha256.txt; a copy (a new install, an update,
# another folder) that has none in target\<build>\D3D12 gets them from there by itself, each DLL
# checked again (its SHA-256 as kept, and a valid signature) before it is copied.
$agilityNames = @('D3D12Core.dll', 'd3d12SDKLayers.dll')
function Get-AgilityKeptDir { Join-Path $env:LOCALAPPDATA 'hle\agility' }

# The organisation in a file's valid signature (its certificate's O=), '' when not validly signed.
function Get-SignerOrg([string]$Path) {
    $sig = Get-AuthenticodeSignature -LiteralPath $Path
    if ($sig.Status -ne 'Valid' -or -not $sig.SignerCertificate) { return '' }
    if ($sig.SignerCertificate.Subject -match '(?:^|,\s*)O=("[^"]+"|[^,]+)') { $Matches[1].Trim('"') } else { '' }
}

# A DLL signed by the same organisation as Windows' own Direct3D 12 (System32\d3d12.dll): the Agility
# SDK's maker, checked without naming it.
function Test-AgilitySigned([string]$Path) {
    $org = Get-SignerOrg $Path
    $org -and $org -eq (Get-SignerOrg (Join-Path $env:SystemRoot 'System32\d3d12.dll'))
}

function Save-AgilityKept([string]$From) {
    $kd = Get-AgilityKeptDir
    New-Item -ItemType Directory -Force $kd | Out-Null
    $lines = @()
    foreach ($name in $agilityNames) {
        Copy-Item -LiteralPath (Join-Path $From $name) -Destination (Join-Path $kd $name) -Force
        $lines += "$((Get-FileHash -LiteralPath (Join-Path $kd $name) -Algorithm SHA256).Hash)  $name"
    }
    [IO.File]::WriteAllText((Join-Path $kd 'sha256.txt'), ($lines -join "`r`n") + "`r`n", (New-Object Text.UTF8Encoding $false))
}

# Puts the kept DLLs in target\$Build\D3D12 when they are missing there; $true when they are there after.
function Restore-AgilitySdk([string]$Build) {
    $dir = Join-Path $repo "target\$Build\D3D12"
    $kd = Get-AgilityKeptDir
    $sums = Join-Path $kd 'sha256.txt'
    if (Test-Path -LiteralPath (Join-Path $dir 'D3D12Core.dll') -PathType Leaf) {
        # A copy that has them (got before the kept copy existed) leaves them for the others, signed.
        if (-not (Test-Path -LiteralPath $sums -PathType Leaf)) {
            try {
                $signed = @($agilityNames | Where-Object { (Test-Path -LiteralPath (Join-Path $dir $_) -PathType Leaf) -and (Test-AgilitySigned (Join-Path $dir $_)) })
                if ($signed.Count -eq $agilityNames.Count) { Save-AgilityKept $dir }
            } catch { }
        }
        return $true
    }
    if (-not (Test-Path -LiteralPath $sums -PathType Leaf)) { return $false }
    try {
        $want = @{}
        foreach ($line in [IO.File]::ReadAllLines($sums)) { if ($line -match '^([0-9A-Fa-f]{64})\s+(\S+)$') { $want[$Matches[2]] = $Matches[1].ToUpper() } }
        foreach ($name in $agilityNames) {
            $f = Join-Path $kd $name
            if (-not $want[$name] -or -not (Test-Path -LiteralPath $f -PathType Leaf)) { return $false }
            if ((Get-FileHash -LiteralPath $f -Algorithm SHA256).Hash -ne $want[$name]) { return $false }
            if (-not (Test-AgilitySigned $f)) { return $false }
        }
        New-Item -ItemType Directory -Force $dir | Out-Null
        foreach ($name in $agilityNames) { Copy-Item -LiteralPath (Join-Path $kd $name) -Destination (Join-Path $dir $name) -Force }
        $true
    } catch { $false }
}

# Gets the Agility SDK package ($From, which hle-launcher.exe names with its size and SHA-512) and puts
# its two x64 DLLs in the D3D12 folder beside each hle.exe of this folder (the release one when none is
# built yet), saying each step with $Say: the package checked first (its size, its SHA-512), then each
# DLL (its signature, by $Signer), and only both checked take the place of what the folders held.
function Get-AgilitySdk([scriptblock]$Say) {
    if (Get-Process -Name hle -ErrorAction SilentlyContinue) { & $Say 'Not now: hle.exe is running, and it holds the D3D12 files open.'; return 1 }
    if (-not $From -or -not $Sha512 -or -not $Signer -or $Bytes -le 0) { & $Say 'Not got: hle-launcher.exe gave no package to get.'; return 1 }
    $work = Join-Path $env:LOCALAPPDATA 'hle\downloads'
    $pkg = Join-Path $work 'agility.nupkg.part'
    $part = Join-Path $work 'agility.part'
    $web = $null
    $zip = $null
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        New-Item -ItemType Directory -Force $work | Out-Null
        foreach ($x in @($pkg, $part)) { if (Test-Path -LiteralPath $x) { Remove-Item -LiteralPath $x -Recurse -Force } }
        & $Say ([string]::Format($en, 'Downloading the Agility SDK ({0:N0} MB) from NuGet...', ($Bytes / 1MB)))
        $web = New-Object Net.WebClient
        $web.Headers['User-Agent'] = 'hle-d3d12-amd start window'
        $web.DownloadFile($From, $pkg)
        $len = (Get-Item -LiteralPath $pkg).Length
        if ($len -ne $Bytes) { throw "the package came with $len bytes, not the $Bytes NuGet lists" }
        & $Say 'Checking the package against the SHA-512 NuGet publishes...'
        $stream = [IO.File]::OpenRead($pkg)
        try { $hash = [Convert]::ToBase64String([Security.Cryptography.SHA512]::Create().ComputeHash($stream)) } finally { $stream.Dispose() }
        if ($hash -ne $Sha512) { throw 'the package is not the one NuGet publishes (its SHA-512 differs)' }
        & $Say 'Taking out the two DLLs and checking their signature...'
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        New-Item -ItemType Directory -Force $part | Out-Null
        $zip = [IO.Compression.ZipFile]::OpenRead($pkg)
        foreach ($name in @('D3D12Core.dll', 'd3d12SDKLayers.dll')) {
            $entry = $zip.Entries | Where-Object { $_.FullName -ieq "build/native/bin/x64/$name" } | Select-Object -First 1
            if (-not $entry) { throw "the package has no build/native/bin/x64/$name" }
            $to = Join-Path $part $name
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $to, $true)
            $sig = Get-AuthenticodeSignature -LiteralPath $to
            if ($sig.Status -ne 'Valid' -or -not $sig.SignerCertificate -or $sig.SignerCertificate.Subject -notmatch [regex]::Escape($Signer)) {
                throw "$name does not carry its maker's signature (Windows says $($sig.Status))"
            }
        }
        $zip.Dispose(); $zip = $null
        $builds = @('release', 'diag', 'debug' | Where-Object { Test-Path -LiteralPath (Join-Path $repo "target\$_\hle.exe") -PathType Leaf })
        if (-not $builds.Count) { $builds = @('release') }
        $put = @()
        foreach ($b in $builds) {
            $dir = Join-Path $repo "target\$b\D3D12"
            New-Item -ItemType Directory -Force $dir | Out-Null
            foreach ($name in @('D3D12Core.dll', 'd3d12SDKLayers.dll')) { Copy-Item -LiteralPath (Join-Path $part $name) -Destination (Join-Path $dir $name) -Force }
            $put += "target\$b\D3D12"
        }
        $ver = (Get-Item -LiteralPath (Join-Path $part 'D3D12Core.dll')).VersionInfo.FileVersion
        try { Save-AgilityKept $part } catch { }
        & $Say "Got: the Agility SDK $ver, signed by its maker, in $($put -join ', '). The next start uses it, and other copies on this PC get it from here without a download."
        0
    } catch {
        & $Say "Not got: $($_.Exception.Message). Nothing was changed."
        1
    } finally {
        if ($zip) { $zip.Dispose() }
        if ($web) { $web.Dispose() }
        foreach ($x in @($pkg, $part)) { Remove-Item -LiteralPath $x -Recurse -Force -ErrorAction SilentlyContinue }
    }
}

# Whether this PC has the Visual C++ runtime hle.exe needs (its two DLLs in System32).
function Test-VcRuntime {
    $sys = [Environment]::GetFolderPath('System')
    @('vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll' | Where-Object { -not (Test-Path -LiteralPath (Join-Path $sys $_) -PathType Leaf) }).Count -eq 0
}

# Gets the Visual C++ runtime's installer ($From), checks it carries $Signer's valid signature and runs
# it without questions (/install /quiet /norestart; Windows asks for administrator rights itself).
function Get-VcRuntime([scriptblock]$Say) {
    if (-not $From -or -not $Signer) { & $Say 'Not got: hle-launcher.exe gave nothing to get.'; return 1 }
    if (Test-VcRuntime) { & $Say 'Already there: this PC has the Visual C++ runtime.'; return 0 }
    $work = Join-Path $env:LOCALAPPDATA 'hle\downloads'
    $exe = Join-Path $work 'vc_redist.x64.exe'
    $web = $null
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        New-Item -ItemType Directory -Force $work | Out-Null
        if (Test-Path -LiteralPath $exe) { Remove-Item -LiteralPath $exe -Force }
        & $Say 'Downloading the Visual C++ runtime (about 25 MB)...'
        $web = New-Object Net.WebClient
        $web.Headers['User-Agent'] = 'hle-d3d12-amd start window'
        $web.DownloadFile($From, $exe)
        $sig = Get-AuthenticodeSignature -LiteralPath $exe
        if ($sig.Status -ne 'Valid' -or -not $sig.SignerCertificate -or $sig.SignerCertificate.Subject -notmatch [regex]::Escape($Signer)) {
            throw "the installer does not carry its maker's signature (Windows says $($sig.Status))"
        }
        & $Say 'Installing it (Windows asks for administrator rights: say yes)...'
        $p = Start-Process -FilePath $exe -ArgumentList '/install', '/quiet', '/norestart' -PassThru -Wait
        # 1638: a newer one is there already; 3010: installed, Windows wants a restart for files in use.
        if ($p.ExitCode -notin @(0, 1638, 3010)) { throw "the installer ended with code $($p.ExitCode)" }
        if (-not (Test-VcRuntime)) { throw 'the installer ended, but the runtime is still not in System32' }
        & $Say $(if ($p.ExitCode -eq 3010) { 'Got: the Visual C++ runtime is installed. Restart Windows before the first start.' } else { 'Got: the Visual C++ runtime is installed.' })
        0
    } catch {
        & $Say "Not got: $($_.Exception.Message)."
        1
    } finally {
        if ($web) { $web.Dispose() }
        Remove-Item -LiteralPath $exe -Force -ErrorAction SilentlyContinue
    }
}

# Paths in the environment that another PC set (a copied launcher's start, or a moved drive): the
# ones whose folder this PC has not are removed before play.ps1, so that the program reads this PC's
# settings file or its own defaults instead of failing on a path that is not here.
function Clear-ForeignPaths {
    foreach ($k in 'HLE_GAME_DIR', 'HLE_FSR_PATH', 'HLE_DLSS_PATH') {
        $v = [Environment]::GetEnvironmentVariable($k)
        if (-not $v) { continue }
        $ok = $(if ($k -eq 'HLE_FSR_PATH') {
                Test-Path -LiteralPath (Join-Path $v $ffxLoader) -PathType Leaf
            } elseif ($k -eq 'HLE_DLSS_PATH') {
                Test-FileIn $v $dlssDll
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

# What emptying the caches removes, in $Dir: the shaders' translations and the pipeline libraries (made
# again by the next start, at the title's menu: about 14 minutes here). What the title asked for is kept:
# pipelines\created-*.bin and drawn-pipelines.txt, which the next start goes by. @(@{ Path; What }).
function Get-CacheParts([string]$Dir) {
    $list = @(@{ Path = (Join-Path $Dir 'shaders'); What = 'translations' })
    foreach ($b in @(Get-ChildItem -LiteralPath (Join-Path $Dir 'pipelines') -Directory -Filter 'blobs-*' -ErrorAction SilentlyContinue)) {
        $list += @{ Path = $b.FullName; What = 'library' }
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
    if (-not (Test-Path (Join-Path $repo 'target\release\hle.exe')) -and (Test-Path (Join-Path $repo 'target\diag\hle.exe'))) { 'diag' } else { 'release' }
}

function Resolve-Preset($S) {
    $S.Preset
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

# The switches of scripts\play.ps1 for these choices, with what is found by itself filled in; each one
# named only away from its default (the engine's own, its preset's, or F10's). -CachesOnly: nothing more
# on this engine.
# The display mode Automatic comes to: this PC's HLE_DISPLAY_MODE when set, a window when
# HLE_FULLSCREEN is 0, else borderless.
function Get-AutoWindow {
    if ($env:HLE_DISPLAY_MODE) { $(if ($env:HLE_DISPLAY_MODE -match '^window') { 'window' } else { 'borderless' }) }
    elseif ($env:HLE_FULLSCREEN -eq '0') { 'window' }
    else { 'borderless' }
}

function Get-PlayArgs($S, [bool]$CachesOnly) {
    $exe = (Resolve-Exe $S).Path
    $a = [ordered]@{ Exe = $(if ($exe) { $exe } else { '(none)' }); Build = (Resolve-Build $S) }
    if ($S.Console -ne 'auto') { $a.Console = $S.Console }
    $a.Window = $(switch ($S.Window) {
            'window' { 'window' }
            'borderless' { 'borderless' }
            default { Get-AutoWindow }
        })
    $output = $(if ($S.Output -eq 'screen') { Get-ScreenMode } else { $S.Output })
    if ($output -ne 'title' -and $output -ne '3840x2160') { $a.Resolution = $output }
    # NVIDIA's DLSS where it does the upscaling (Test-DlssUsed): the same size, DLSS named. Turned off
    # with its file on this PC: FSR named, as the engine's own pick takes DLSS where it is ready; no
    # upscaler at all when AMD's files are not here either (the engine would drop FSR and take DLSS).
    $dlss = Test-DlssUsed $S
    $dlssOff = (-not $dlss) -and $S.Dlss -eq 'off' -and (Test-DlssCard) -and [bool](Find-Dlss $S).Path
    $ffxHere = $(if ($dlssOff) { [bool](Find-FidelityFX $S).Path } else { $true })
    switch ($S.Fsr) {
        'auto' {
            if ($dlss) { $a.Upscaler = 'dlss' }
            elseif ($dlssOff) { $a.Upscaler = $(if ($ffxHere) { 'fsr' } else { 'off' }) }
        }
        'off' { $a.Upscaler = 'off' }
        default {
            $a.Upscaler = $(if ($dlss) { 'dlss' } elseif ($dlssOff -and -not $ffxHere) { 'off' } else { 'fsr' })
            if ($a.Upscaler -ne 'off') { $a.Scale = $S.Fsr }
        }
    }
    if ($S.FrameGen -ne 'off') { $a.FrameGen = $S.FrameGen }
    if ($S.Fsr -ne 'off') {
        # The engine finds an fsr folder beside hle.exe itself; any other is named (play.ps1 starts
        # with a clean environment, so HLE_FSR_PATH of this PC's is named too).
        $ffx = Find-FidelityFX $S
        if ($ffx.Path -and $ffx.From -ne 'beside hle.exe') { $a.FidelityFX = $ffx.Path }
    }
    if ($S.FrameRate -ne 'title') { $a.FrameRate = $S.FrameRate }
    if ($S.SkipMovies -ne 'off') { $a.SkipMovies = $S.SkipMovies }
    if ($S.Cores -ne 'fast') { $a.Cores = $S.Cores }
    if ($S.PipelineThreads -ne 'auto') { $a.PipelineThreads = $S.PipelineThreads }
    if ($S.StreamBudget -ne 'auto') { $a.StreamBudget = $S.StreamBudget }
    if ($S.EmptyLists -ne 'skip') { $a.EmptyLists = $S.EmptyLists }
    if ($S.Counter -ne 'off') { $a.Counter = $S.Counter }
    if ($S.Preset -ne 'auto') { $a.Preset = $S.Preset }
    $more = @{}
    if ($S.Hdr -eq 'on') { $more.HLE_HDR = '1' }
    # The choices the F10 menu also keeps in the game's settings.ini are passed at their default too:
    # a variable starts the game's value, so the window's choice is what each start begins from
    # (unpassed, settings.ini's value stood in: Sharpening off, upscaler_sharpening 0.9 in game).
    $more.HLE_ANTILAG2 = $(if ($S.AntiLag -eq 'on') { '1' } else { '0' })
    if ($S.FrameGen -eq 'off') { $more.HLE_FRAME_GENERATION = 'off' }
    if ($S.FrameRate -eq 'title') { $more.HLE_FRAME_RATE = '30' }
    if ($S.Controls -ne 'auto') { $more.HLE_CONTROLS = $S.Controls }
    if ($S.Prompts -ne 'auto') { $more.HLE_PROMPTS = $S.Prompts }
    if ($S.Language -ne 'auto') { $more.HLE_LANGUAGE = $S.Language }
    if ($S.GameLanguage -ne 'auto') { $more.HLE_GAME_LANGUAGE = $S.GameLanguage }
    if ($S.Mods -eq 'off') { $more.HLE_NO_MODS = '1' }
    if ($S.FrameTimes -eq 'on') { $more.HLE_FRAMETIMES = Join-Path $logs "frametimes-$stamp.txt" }
    if ($S.Stretch -eq 'on') { $more.HLE_STRETCH = '1' }
    if ($S.NoTearing -eq 'on') { $more.HLE_NO_TEARING = '1' }
    if ($S.Hdr -eq 'on' -and $S.HdrMaxNits -ne 'auto') { $more.HLE_HDR_MAX_NITS = $S.HdrMaxNits }
    if ($S.Hdr -eq 'on' -and $S.HdrPaperWhite -ne 'auto') { $more.HLE_HDR_PAPER_WHITE = $S.HdrPaperWhite }
    $more.HLE_SHARPENING = $S.Sharpening
    # (HLE_FSR_VERSION already in the environment goes first, as in the engine.)
    if ($S.FsrVersion -ne 'auto' -and -not $env:HLE_FSR_VERSION) { $more.HLE_FSR_VERSION = $S.FsrVersion }
    $more.HLE_TEXTURE_DETAIL = $S.TextureDetail
    $more.HLE_EXPOSURE = $S.Exposure
    $more.HLE_HUD_SCALE = $S.HudScale
    $more.HLE_HUD_PLACEMENT = $(if ($S.HudPlacement -eq 'edges') { 'screen edges' } else { 'centered' })
    if ($S.MouseSens -ne '1.0') { $more.HLE_MOUSE_SENS = $S.MouseSens }
    if ($S.MouseInvertY -eq 'on') { $more.HLE_MOUSE_INVERT_Y = '1' }
    if ($S.DsTriggers -ne 'auto') { $more.HLE_DS_TRIGGERS = $(if ($S.DsTriggers -eq 'on') { '1' } else { '0' }) }
    if ($S.DsHaptics -ne 'auto') { $more.HLE_DS_HAPTICS = $(if ($S.DsHaptics -eq 'on') { '1' } else { '0' }) }
    if ($S.VehicleCamera -ne 'auto') { $more.HLE_VEHICLE_AUTO_CENTER = $S.VehicleCamera }
    if ($S.KeyboardDriving -ne 'auto') { $more.HLE_KEYBOARD_DRIVING = $(if ($S.KeyboardDriving -eq 'on') { '1' } else { '0' }) }
    if ($S.DataDir) { $more.HLE_DATA_DIR = $S.DataDir }
    # NVIDIA's DLSS: its folder named for the engine (play.ps1 starts with a clean environment), unless it
    # is the one beside hle.exe, which the engine finds itself.
    if ($dlss) {
        $found = Find-Dlss $S
        if ($found.From -ne 'beside hle.exe') { $more.HLE_DLSS_PATH = $found.Path }
    }
    # A card with no DirectX ray tracing: the engine goes on with host ray tracing off instead of
    # stopping (exit code 78). Nothing changes on a card that has it.
    if ($S.NoRayTracing -ne 'stop') { $more.HLE_ALLOW_NO_RT = '1' }
    # The Lab's engine tests, then the extra settings over them (the same name: More wins).
    foreach ($pair in ($S.LabEngine -split ';' | Where-Object { $_.Trim() })) {
        $k, $v = $pair -split '=', 2
        if ($null -ne $v -and $k.Trim() -match '^HLE_[A-Z0-9_]+$') { $more[$k.Trim()] = $v.Trim().Trim("'", '"') }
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
    if (-not $Path) { return New-Check 'bad' "Not found on this PC. Click Browse on Home and pick the game's .exe (in the folder that holds MicrosoftGame.config)." }
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return New-Check 'bad' "No file $Path." }
    if ((Split-Path $Path -Leaf) -ieq 'hle.exe') { return New-Check 'bad' 'That is the engine itself (hle.exe): pick the game''s own .exe.' }
    $pe = Read-PeImports $Path
    if (-not $pe) { return New-Check 'bad' 'Not a program: pick the game''s .exe.' }
    if ($pe.Machine -ne 0x8664) { return New-Check 'bad' 'Not a 64-bit program: not the game.' }
    $dir = Split-Path $Path -Parent
    $name = Split-Path $Path -Leaf
    $manifest = Join-Path $dir 'MicrosoftGame.config'
    $named = @()
    if (Test-Path -LiteralPath $manifest -PathType Leaf) {
        $named = @([regex]::Matches([IO.File]::ReadAllText($manifest), '<Executable\b[^>]*?\bName="([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
    }
    if ($named.Count) {
        if ($named -notcontains $name) { return New-Check 'bad' "The game's manifest beside it names $($named -join ', '): pick that one." }
        $text = "The game's executable, as its manifest names it"
    } else {
        $foreign = @(Get-ForeignImports $Path $pe.Dlls)
        if (-not $foreign.Count) { return New-Check 'warn' "No MicrosoftGame.config beside it, and it does not look like a console game: is it the game?" }
        $text = "No MicrosoftGame.config beside it, but it looks like a console game ($($foreign.Count) console DLLs, such as $(($foreign | Select-Object -First 2) -join ', '))"
        $length = (Get-Item -LiteralPath $Path).Length
        $bigger = @(Get-ChildItem -LiteralPath $dir -Filter *.exe -File -ErrorAction SilentlyContinue | Where-Object { $_.Length -gt $length })
        if ($bigger.Count) { return New-Check 'warn' "$text; but $($bigger[0].Name) beside it is bigger, and the game's own is usually the biggest." }
    }
    if ($GameDir -and (Test-Path -LiteralPath $GameDir -PathType Container) -and -not (Test-Inside $Path $GameDir)) { return New-Check 'warn' "$text; but it is not in game_dir of hle.toml ($GameDir)." }
    New-Check 'ok' "$text."
}

# hle.toml: a [paths] table, no path inside the repository (the program refuses those), and the
# folders it names that this PC has. A game_dir of another PC's (a copied hle.toml) only warns: the
# copy is picked or found by itself, and the start names it.
function Test-Config([string]$Path) {
    if (-not $Path) { return New-Check 'ok' 'None needed: the engine keeps its caches and saves in %LOCALAPPDATA%\hle, and the game is found by itself.' }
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
    foreach ($k in 'game_dir', 'cache_dir', 'data_dir') {
        $v = Get-ConfigValue $Path $k
        if ($v -and (Test-Inside $v $repo)) { return New-Check 'bad' "Its $k is inside the repository: the program refuses that." }
    }
    $set = @('cache_dir', 'data_dir' | Where-Object { Get-ConfigValue $Path $_ })
    New-Check 'ok' "Valid: game_dir $game$(if ($set.Count -lt 2) { '; caches or saves in %LOCALAPPDATA%\hle' })."
}

# AMD's DLLs: the loader there, and every DLL in the folder signed by AMD; the signatures looked at once
# a folder and its files' times.
$signatures = @{}
function Test-FidelityFX([string]$Path) {
    if (-not $Path) { return New-Check 'warn' "Not found: only AMD FSR and frame generation need them. Get AMD's DLLs (Graphics tab) downloads them from AMD, or pick their folder." }
    if (-not (Test-Path -LiteralPath $Path -PathType Container)) { return New-Check 'bad' "No folder $Path." }
    if (-not (Test-Path -LiteralPath (Join-Path $Path $ffxLoader))) { return New-Check 'bad' "No $ffxLoader in it: not AMD's FidelityFX DLLs for PC." }
    $dlls = @(Get-ChildItem -LiteralPath $Path -Filter *.dll -File -ErrorAction SilentlyContinue)
    $key = $Path + '|' + (($dlls | ForEach-Object { "$($_.Name):$($_.LastWriteTimeUtc.Ticks)" }) -join ',')
    if (-not $script:signatures.ContainsKey($key)) {
        $script:signatures[$key] = @($dlls | Where-Object {
                $sig = Get-AuthenticodeSignature -LiteralPath $_.FullName
                $sig.Status -ne 'Valid' -or -not $sig.SignerCertificate -or $sig.SignerCertificate.Subject -notmatch 'Advanced Micro Devices'
            } | ForEach-Object { $_.Name })
    }
    $unsigned = @($script:signatures[$key])
    if ($unsigned.Count) { return New-Check 'warn' "Not signed by AMD: $($unsigned -join ', ')." }
    $generation = Test-Path -LiteralPath (Join-Path $Path 'amd_fidelityfx_framegeneration_dx12.dll')
    New-Check $(if ($generation) { 'ok' } else { 'warn' }) "$($dlls.Count) DLLs, all signed by AMD$(if (-not $generation) { '; no frame generation one among them' })."
}

# What keeps a console model from starting: nothing on this engine (it starts either with or without
# AMD's DLLs, at any resolution). Kept for the window's facts, which ask.
function Get-SmallerStop($S) {
    $null
}

# What would keep a choice from doing what it says, said before the start.
function Get-Warnings($S) {
    $w = @()
    $config = Get-ConfigPath $S
    $copy = Resolve-Exe $S
    $exe = Test-TitleExe $copy.Path (Get-ConfigValue $config 'game_dir')
    if ($exe.Level -ne 'ok') { $w += "Game: $($exe.Text)" }
    if ($S.Exe -and $S.Exe -ne $copy.Path -and $copy.Path) { $w += "Game: the path picked ($($S.Exe)) is not on this PC; using $($copy.Path)." }
    $settings = Test-Config $config
    if ($settings.Level -eq 'bad') { $w += "Settings file: $($settings.Text)" }
    if ($S.Config -and $S.Config -ne $config) {
        $w += "Settings file: the file picked ($($S.Config)) is not here: $(if ($config) { "using $config." } else { 'none, so the engine keeps its caches and saves in %LOCALAPPDATA%\hle.' })"
    }
    if ($env:HLE_CONFIG -and $env:HLE_CONFIG -ne $config -and $env:HLE_CONFIG -ne $S.Config) {
        $w += "Settings file: HLE_CONFIG names $($env:HLE_CONFIG), which is not here: $(if ($config) { "using $config." } else { 'none, so the engine keeps its caches and saves in %LOCALAPPDATA%\hle.' })"
    }
    $build = Resolve-Build $S
    $dir = Join-Path $repo "target\$build"
    if (-not (Test-Path (Join-Path $dir 'hle.exe'))) {
        $w += $(if (Test-Path -LiteralPath $releaseFile -PathType Leaf) { "Not built: hle.exe is missing from this copy. Repair puts this version back (downloaded and checked)." }
            elseif ($build -ne 'release') { "Not built: target\$build\hle.exe is missing (the $build build). Build it (README.md, Build), or pick the release build on the System tab." }
            else { "Not built: target\release\hle.exe is missing. The launcher builds it by itself with Rust (Build now; the tools are in README.md, Build)." })
    }
    elseif (-not (Restore-AgilitySdk $build)) { $w +="Agility SDK: target\$build\D3D12\D3D12Core.dll is missing, so the engine uses Windows' own Direct3D 12. Get it puts it there." }
    if (-not (Test-VcRuntime)) { $w += "Runtime: the Visual C++ runtime (vcruntime140.dll, msvcp140.dll) is not on this PC, and the engine cannot start without it. Get it installs it." }
    $ffxPath = (Find-FidelityFX $S).Path
    if (($S.Fsr -notin @('off', 'auto') -or $S.FrameGen -ne 'off') -and -not (Test-DlssUsed $S)) {
        $ffx = Test-FidelityFX $ffxPath
        if ($ffx.Level -ne 'ok') { $w += "AMD FSR files: $($ffx.Text)" }
    }
    if ($S.FidelityFX -and $S.FidelityFX -ne $ffxPath -and $ffxPath) { $w += "AMD FSR files: the folder picked ($($S.FidelityFX)) is not on this PC; using $ffxPath." }
    if ($S.Dlss -ne 'off' -and $S.Fsr -ne 'off' -and $S.FrameGen -eq 'off' -and (Test-DlssCard) -and -not (Find-Dlss $S).Path) {
        $w += "NVIDIA DLSS: not installed. On this NVIDIA card it gives a sharper picture than AMD FSR at the same size, so the game can draw at a lower resolution for more fps. Get NVIDIA's DLSS gets it from NVIDIA (about $dlssMB MB)."
    }
    if ($S.FrameGen -ne 'off') {
        if ($S.Fsr -eq 'off') { $w += 'Frame generation needs AMD FSR on: with Upscaling off it stays off.' }
        else { $w += 'Frame generation: turn AFMF off in AMD Software, they do not work together.' }
        if ($S.AntiLag -eq 'on') { $w += 'Frame generation: Anti-Lag 2 is not active while it runs.' }
    }
    if ($S.Console -eq 'series-s' -and $S.Output -notin @('title', '1920x1080', '1664x936', '1280x720')) {
        $w += 'Resolution: with World detail Lower, keep the resolution at 1920x1080 or less (its memory budgets are made for that).'
    }
    if ($S.EmptyLists -eq 'send') { $w += 'Engine: empty GPU work is sent too, about 6 % slower on average.' }
    $cache = Get-CacheDir $S
    $blobs = @(Get-ChildItem -LiteralPath (Join-Path $cache 'pipelines') -Directory -Filter 'blobs-*' -ErrorAction SilentlyContinue)
    if (-not $blobs.Count) { $w += "First start: the game prepares its shaders at its menu once, about 14 minutes (RX 7900 XTX, Ryzen 9 5900X); a panel at the top shows how far. Later starts take seconds." }
    $w
}

# The start itself, in this console: play.ps1 with the choices, its output here and, with
# "Log file" on, in a file too. The exit code: 0, or 1 if nothing was started.
function Invoke-Start($S, [bool]$CachesOnly) {
    # Nothing is made before the title on this engine (it makes the pipelines at the title's menu): the
    # window's state file is done at once, and the window goes on to the title.
    if ($State) { [IO.File]::WriteAllText($State, '{"Done":true}', (New-Object Text.UTF8Encoding $false)) }
    $a = Get-PlayArgs $S $false
    $line = Format-PlayArgs $a
    try { $Host.UI.RawUI.WindowTitle = 'hle-d3d12-amd' } catch { }
    # The output file first (-Log: the one the window shows; else, with "Log file" on, one in
    # the logs folder), so that what keeps a start from being made is in it too.
    $writer = $null
    $file = $(if ($Log) { $Log } elseif ($S.LogFile -eq 'on') { Join-Path $logs "run-$stamp.log" } else { '' })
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
    if ($CachesOnly) {
        & $say 'Preload now: nothing to do on this engine. It makes the pipelines at the title''s menu, with a panel at the top of the picture; Start does it.' 'Yellow'
        if ($writer) { $writer.Close() }
        return 0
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
    if ($a.More -and $a.More.HLE_FRAMETIMES) { New-Item -ItemType Directory -Force (Split-Path $a.More.HLE_FRAMETIMES -Parent) | Out-Null }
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


# The count of -Plan kept for the next one (files, bytes, milliseconds): what the window shows as the
# total to expect while it counts again.
$planLastFile = Join-Path $kept 'plan-last.ini'

# Measure-Bytes for -Plan, saying how far it is while it counts: with -State, every 200 ms that file
# holds {"files","bytes","ms","lastFiles","lastBytes","lastMs"} (the last count's, 0 when none). The
# total is kept in plan-last.ini when it ends.
function Measure-PlanCount([string]$Path) {
    $last = Read-KeyFile $planLastFile
    $lf = [long](Get-KeptNumber $last 'Files'); $lb = [long](Get-KeptNumber $last 'Bytes'); $lm = [long](Get-KeptNumber $last 'Ms')
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $r = @{ Bytes = 0L; Files = 0; More = $false }
    $say = {
        if (-not $State) { return }
        $j = '{"files":' + $r.Files + ',"bytes":' + $r.Bytes + ',"ms":' + $watch.ElapsedMilliseconds + ',"lastFiles":' + $lf + ',"lastBytes":' + $lb + ',"lastMs":' + $lm + '}'
        try { [IO.File]::WriteAllText("$State.new", $j, (New-Object Text.UTF8Encoding $false)); Move-Item -LiteralPath "$State.new" -Destination $State -Force } catch { }
    }
    & $say
    $next = 200
    try {
        foreach ($f in ([IO.DirectoryInfo]::new($Path)).EnumerateFiles('*', [IO.SearchOption]::AllDirectories)) {
            $r.Bytes += $f.Length
            $r.Files++
            if ($r.Files -ge 400000) { $r.More = $true; break }
            if ($watch.ElapsedMilliseconds -ge $next) { & $say; $next = $watch.ElapsedMilliseconds + 200 }
        }
    } catch { }
    & $say
    if (-not $r.More -and $r.Files) {
        try {
            New-Item -ItemType Directory -Force $kept | Out-Null
            [IO.File]::WriteAllText($planLastFile, "Files=$($r.Files)`r`nBytes=$($r.Bytes)`r`nMs=$($watch.ElapsedMilliseconds)`r`n", (New-Object Text.UTF8Encoding $false))
        } catch { }
    }
    $r
}

# The pipelines the cache holds for the next start (-Plan): the library's files counted, as the window
# says it: a short line, a longer one, the colour. Counted up to 400,000 files.
function Get-PipelinePlan($S) {
    $cache = Get-CacheDir $S
    $blobs = @(Get-ChildItem -LiteralPath (Join-Path $cache 'pipelines') -Directory -Filter 'blobs-*' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending)
    if (-not $blobs.Count) {
        return @{ Short = 'None yet: the first start prepares them at the menu (about 14 min).'
            Long = "No pipelines in $cache yet. The first start makes every one the title asks for while it waits at its menu, with a panel at the top of the picture (percentage, made of all, pace, time left): about 14 minutes on an RX 7900 XTX with a Ryzen 9 5900X (60,619 pipelines). The next starts load them."
            Level = 'warn'
        }
    }
    $m = Measure-PlanCount $blobs[0].FullName
    $n =[string]::Format($en, '{0:N0}{1}', $m.Files, $(if ($m.More) { '+' } else { '' }))
    $other = $(if ($blobs.Count -gt 1) { " $($blobs.Count - 1) older librar$(if ($blobs.Count -eq 2) { 'y' } else { 'ies' }) beside it (another driver or build) are not read." } else { '' })
    @{ Short = "$n in the cache ($(Format-Bytes $m.Bytes)): the next start loads them."
        Files = [long]$m.Files; More = [bool]$m.More; Bytes = [long]$m.Bytes; Made = $blobs[0].LastWriteTime.ToString('yyyy-MM-dd HH:mm', $en); Older = $blobs.Count - 1
        Long = "$n pipelines in $($blobs[0].FullName) ($(Format-Bytes $m.Bytes)), made $($blobs[0].LastWriteTime.ToString('yyyy-MM-dd HH:mm', $en)). The title still waits at its menu while they load, and for any it asks for that is not there (a new driver, or a new build of the engine whose shaders changed, makes them again).$other"
        Level = 'ok'
    }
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
    # Starts measured here win: they hold what this PC really had open beside the title, the most of
    # all of them. The estimate takes the PC's commit of this moment (a build, a browser...), so it
    # is only for a PC with no start measured yet.
    $wasMeasured = (Get-KeptNumber $saved 'Runs') -ge 1
    $page = $(if ($wasMeasured) { $measured } else { $estimate })
    $max = $(if ($page -gt 0) { [int][math]::Max($page, [math]::Min([math]::Ceiling($page * 1.5), [math]::Ceiling(3 * $ramGB))) } else { 0 })
    @{ RamGB = $ramGB; BaseGB = $baseGB; TitleGB = $title; EstimateGB = $estimate; MeasuredGB = $measured; PageGB = $page; MaxGB = $max
        From = $(if ($wasMeasured) { 'measured' } else { 'estimated' })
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
                $m.short = "Page file: it reaches the $($need.PageGB) GB this PC wants only by growing during the game, and it can grow too late: Set it on the System tab makes it that size now."
            }
            'short' {
                $m.now = [string]::Format($en, 'Now: short. The page files reach {0:0} GB of the {1} GB: the title can slow down (memory held back) or end with 0x8007000E.', $reach, $need.PageGB)
                $m.nowLevel = 'bad'
                $m.short = [string]::Format($en, 'Page file: short for this PC, {0:0} GB of the {1} GB it wants (System tab).', $reach, $need.PageGB)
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
    $book = @('created-pipelines.bin', 'created-shaders.bin', 'drawn-pipelines.txt' | ForEach-Object { Join-Path $dir "pipelines\$_" } | Where-Object { Test-Path -LiteralPath $_ })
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
        return [ordered]@{ text = 'Not emptied: hle.exe is running.'; level = 'warn' }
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

# ---------------------------------------------------------------------------
# Updates (the window's Updates tab). The public repository, read without an account: git ls-remote and
# git fetch over https (HLE_UPDATE_SOURCE and HLE_UPDATE_BRANCH name another one, for a test). The
# check (-UpdateCheck -Built <commit>) compares the commit hle-launcher.exe was built from with the
# newest one there and lists what is new; nothing in the repository changes but FETCH_HEAD. The update
# (-Update, only after the user said yes in the window, never while hle.exe runs) moves this repository
# forward to it (git merge --ff-only: refused when this copy has changes or commits of its own), builds
# the engine and the window (cargo build --locked --release, with its progress in -State and every line
# in -Log), and on any failure puts back what was there: the commit, hle.exe and hle-launcher.exe. The
# window then starts the new hle-launcher.exe. The choices, the saves and the caches are not in the
# repository and are never touched.
$updateSource = $(if ($env:HLE_UPDATE_SOURCE) { $env:HLE_UPDATE_SOURCE } else { 'https://github.com/LibsMQG/hle-d3d12-amd' })
$updateBranch = $(if ($env:HLE_UPDATE_BRANCH) { $env:HLE_UPDATE_BRANCH } else { 'main' })

# A ready-made copy (scripts\make-release.ps1 made it: release.json beside launcher.cmd) is updated from the
# newest release of the public repository, with no Git and no Rust on this PC: hle-release.json says the
# version, the zip, its size and SHA-256 and what is new; the zip has every file of the copy. HLE_RELEASE_SOURCE
# names another place (an https address or a folder holding the two files), for a test.
$releaseFile = Join-Path $repo 'release.json'
$releaseSource = $(if ($env:HLE_RELEASE_SOURCE) { $env:HLE_RELEASE_SOURCE.TrimEnd('/', '\') } else { 'https://github.com/LibsMQG/hle-d3d12-amd/releases/latest/download' })
$releaseManifest = 'hle-release.json'

# A file of the release source as text: from a folder, or over https.
function Read-ReleaseText([string]$Name) {
    if (Test-Path -LiteralPath $releaseSource -PathType Container) { return [IO.File]::ReadAllText((Join-Path $releaseSource $Name)) }
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $web = New-Object Net.WebClient
    try {
        $web.Headers['User-Agent'] = 'hle-d3d12-amd start window'
        $web.Encoding = [Text.Encoding]::UTF8
        $web.DownloadString("$releaseSource/$Name")
    } finally { $web.Dispose() }
}

# CHANGELOG.md of this copy: its versions' headings.
function Get-LocalChangelogHeads {
    $f = Join-Path $repo 'CHANGELOG.md'
    if (-not (Test-Path -LiteralPath $f -PathType Leaf)) { return @() }
    @([IO.File]::ReadAllLines($f) | Where-Object { $_ -match '^##\s+(.+?)\s*$' } | ForEach-Object { ($_ -replace '^##\s+', '').Trim() })
}

# Whether an hle.exe of this folder runs: it holds the files an update replaces. One of another copy
# does not, and does not stop the update. One whose path Windows does not tell (started as an
# administrator) counts as this folder's.
function Test-OwnEngineRuns {
    $own = $repo.TrimEnd('\') + '\'
    foreach ($p in @(Get-Process -Name hle -ErrorAction SilentlyContinue)) {
        $path = $(try { $p.Path } catch { '' })
        if (-not $path) {
            # No path either when it ended just now: then it holds nothing.
            if (Get-Process -Id $p.Id -ErrorAction SilentlyContinue) { return $true }
            continue
        }
        if ($path.StartsWith($own, [StringComparison]::OrdinalIgnoreCase)) { return $true }
    }
    $false
}

# -UpdateCheck for a ready-made copy: the installed release.json against the newest hle-release.json.
function Get-ReleaseFacts {
    $f = [ordered]@{ mode = 'release'; source = $releaseSource; branch = ''; built = ''; builtShort = ''; head = ''; latest = ''; latestShort = ''
        state = 'unknown'; text = ''; count = 0; commits = @(); changes = @(); dirty = $false; needs = @(); canUpdate = $false; running = $false; bytes = 0
    }
    $f.running = Test-OwnEngineRuns
    try { $mine = [IO.File]::ReadAllText($releaseFile) | ConvertFrom-Json } catch { $f.state = 'norelease'; $f.text = "release.json of this copy could not be read ($($_.Exception.Message))."; return $f }
    $f.head = [string]$mine.version; $f.built = $f.head; $f.builtShort = $f.head
    try { $new = (Read-ReleaseText $releaseManifest) | ConvertFrom-Json }
    catch {
        $f.state = 'offline'
        $f.text = "Could not read the newest release from $releaseSource ($($_.Exception.Message -replace '\s+$', '')). Check the internet connection and try again."
        return $f
    }
    $f.latest = [string]$new.version; $f.latestShort = $f.latest; $f.bytes = [long]$new.bytes
    if ($f.latest -eq $f.head) { $f.state = 'current'; $f.text = "Up to date: version $($f.head) is the newest."; return $f }
    if ([string]$new.built -le [string]$mine.built) { $f.state = 'ahead'; $f.text = "This copy ($($f.head)) is not older than the newest release ($($f.latest)): nothing to update."; return $f }
    $have = @(Get-LocalChangelogHeads)
    $f.changes = @(@($new.changes) | Where-Object { $_ -and $have -notcontains [string]$_.head } | ForEach-Object { [ordered]@{ head = [string]$_.head; items = @($_.items | ForEach-Object { [string]$_ }) } })
    $f.count = [math]::Max(1, $f.changes.Count)
    $f.state = 'available'
    $f.text = "Update available: version $($f.latest) ($([math]::Round($f.bytes / 1MB)) MB, ready to use: nothing is built on this PC)."
    $f.canUpdate = -not $f.running
    $f
}

# -Update for a ready-made copy: the zip downloaded (with its progress), its size and SHA-256 checked, its
# files put in place of this copy's (the old ones kept aside in .update-backup until every new one is in;
# the running window's exe renamed .old, which the new window removes), the files the new version has not
# any more taken away. On a failure everything goes back.
function Invoke-ReleaseUpdate($Say, $SetState, $Progress) {
    $work = Join-Path $env:LOCALAPPDATA 'hle\downloads'
    $zipFile = Join-Path $work 'hle-release.zip'
    $stage = Join-Path $work 'hle-release.part'
    $backup = Join-Path $repo '.update-backup'
    $placed = [Collections.Generic.List[string]]::new()   # new files written where there was none
    $kept = [Collections.Generic.List[string]]::new()     # old files moved into $backup (relative paths)
    $winExe = Join-Path $repo 'target\release\hle-launcher.exe'
    $renamed = $false
    $undo = {
        foreach ($r in $placed) { Remove-Item -LiteralPath (Join-Path $repo $r) -Force -ErrorAction SilentlyContinue }
        foreach ($r in $kept) {
            $to = Join-Path $repo $r
            New-Item -ItemType Directory -Force (Split-Path $to -Parent) | Out-Null
            Move-Item -LiteralPath (Join-Path $backup $r) -Destination $to -Force -ErrorAction SilentlyContinue
        }
        if ($renamed -and (Test-Path -LiteralPath "$winExe.old")) {
            if (Test-Path -LiteralPath $winExe) { Remove-Item -LiteralPath $winExe -Force -ErrorAction SilentlyContinue }
            Move-Item -LiteralPath "$winExe.old" -Destination $winExe -Force -ErrorAction SilentlyContinue
        }
        Remove-Item -LiteralPath $backup -Recurse -Force -ErrorAction SilentlyContinue
    }
    $web = $null
    try {
        & $SetState 1 'Checking what is needed'
        & $Say "Update of the ready-made copy in $repo from $releaseSource"
        if (Test-OwnEngineRuns) { throw 'the game (hle.exe) is running. Close it first.' }
        $mine = [IO.File]::ReadAllText($releaseFile) | ConvertFrom-Json
        $new = (Read-ReleaseText $releaseManifest) | ConvertFrom-Json
        & $Say "Now at version $($mine.version); the newest is $($new.version)."
        if (-not $new.zip -or [string]$new.zip -match '[\\/]' -or -not $new.sha256 -or [long]$new.bytes -le 0) { throw "$releaseManifest names no zip to get." }

        & $SetState 2 'Downloading the new version'
        New-Item -ItemType Directory -Force $work | Out-Null
        foreach ($x in @($zipFile, $stage)) { if (Test-Path -LiteralPath $x) { Remove-Item -LiteralPath $x -Recurse -Force } }
        $Progress.unit = 'MB'
        $Progress.total = [int][math]::Ceiling([long]$new.bytes / 1MB)
        if (Test-Path -LiteralPath $releaseSource -PathType Container) {
            Copy-Item -LiteralPath (Join-Path $releaseSource $new.zip) -Destination $zipFile
            $Progress.done = $Progress.total
        } else {
            [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
            $req = [Net.HttpWebRequest]::Create("$releaseSource/$($new.zip)")
            $req.UserAgent = 'hle-d3d12-amd start window'
            $web = $req.GetResponse()
            $in = $web.GetResponseStream()
            $out = [IO.File]::Create($zipFile)
            try {
                $buf = New-Object byte[] (1MB)
                $got = 0L
                $last = [Diagnostics.Stopwatch]::StartNew()
                while (($n = $in.Read($buf, 0, $buf.Length)) -gt 0) {
                    $out.Write($buf, 0, $n)
                    $got += $n
                    if ($last.ElapsedMilliseconds -ge 300) { $Progress.done = [int]($got / 1MB); $Progress.line = "Downloaded $([int]($got / 1MB)) of $($Progress.total) MB"; & $SetState 0 ''; $last.Restart() }
                }
            } finally { $out.Dispose(); $in.Dispose() }
            $Progress.done = $Progress.total
        }
        $Progress.unit = ''
        & $SetState 3 'Checking the download'
        $len = (Get-Item -LiteralPath $zipFile).Length
        if ($len -ne [long]$new.bytes) { throw "the zip came with $len bytes, not the $($new.bytes) the release lists" }
        $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipFile).Hash
        if ($sha -ne ([string]$new.sha256).ToUpperInvariant()) { throw 'the zip is not the one the release lists (its SHA-256 differs)' }
        & $Say 'The zip is the one the release lists (size and SHA-256).'
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory($zipFile, $stage)
        $newInfo = [IO.File]::ReadAllText((Join-Path $stage 'release.json')) | ConvertFrom-Json
        $newFiles = @($newInfo.files | ForEach-Object { [string]$_ })
        if (-not ($newFiles -contains 'target\release\hle.exe') -or -not ($newFiles -contains 'target\release\hle-launcher.exe')) { throw 'the zip has no hle.exe or hle-launcher.exe' }
        foreach ($r in $newFiles) {
            if ($r -match '(^|\\)\.\.(\\|$)' -or [IO.Path]::IsPathRooted($r)) { throw "the zip names a file outside the copy ($r)" }
            if (-not (Test-Path -LiteralPath (Join-Path $stage $r) -PathType Leaf)) { throw "the zip lacks $r, which its release.json lists" }
        }

        & $SetState 4 'Putting the new files in place'
        if (Test-Path -LiteralPath $backup) { Remove-Item -LiteralPath $backup -Recurse -Force }
        New-Item -ItemType Directory -Force $backup | Out-Null
        if (Test-Path -LiteralPath $winExe) {
            if (Test-Path -LiteralPath "$winExe.old") { Remove-Item -LiteralPath "$winExe.old" -Force -ErrorAction SilentlyContinue }
            Move-Item -LiteralPath $winExe -Destination "$winExe.old" -Force -ErrorAction Stop
            $renamed = $true
        }
        $oldFiles = @($mine.files | ForEach-Object { [string]$_ })
        $all = @($newFiles + $oldFiles | Where-Object { $_ -and $_ -ne 'target\release\hle-launcher.exe' } | Sort-Object -Unique)
        $i = 0
        $Progress.total = $all.Count
        foreach ($r in $all) {
            $i++
            $to = Join-Path $repo $r
            if (Test-Path -LiteralPath $to -PathType Leaf) {
                $aside = Join-Path $backup $r
                New-Item -ItemType Directory -Force (Split-Path $aside -Parent) | Out-Null
                Move-Item -LiteralPath $to -Destination $aside -Force -ErrorAction Stop
                $kept.Add($r)
            }
            if ($newFiles -contains $r) {
                New-Item -ItemType Directory -Force (Split-Path $to -Parent) | Out-Null
                Copy-Item -LiteralPath (Join-Path $stage $r) -Destination $to -Force -ErrorAction Stop
                if (-not $kept.Contains($r)) { $placed.Add($r) }
            }
            $Progress.done = $i
            if ($i % 25 -eq 0) { & $SetState 0 '' }
        }
        Copy-Item -LiteralPath (Join-Path $stage 'target\release\hle-launcher.exe') -Destination $winExe -Force -ErrorAction Stop
        Copy-Item -LiteralPath (Join-Path $stage 'release.json') -Destination $releaseFile -Force -ErrorAction Stop
        Remove-Item -LiteralPath $backup -Recurse -Force -ErrorAction SilentlyContinue
        & $SetState 5 'Done'
        & $Say ''
        & $Say "Updated to version $($newInfo.version). The launcher restarts now."
        0
    } catch {
        & $undo
        & $Say ''
        & $Say "Update failed: $($_.Exception.Message -replace '\s+$', '')"
        & $Say 'Nothing changed: the version you had is still the one that runs.'
        1
    } finally {
        if ($web) { $web.Dispose() }
        foreach ($x in @($zipFile, $stage)) { Remove-Item -LiteralPath $x -Recurse -Force -ErrorAction SilentlyContinue }
    }
}
# How many crates each build had last time (its progress bar's length).
$unitsFile = Join-Path $kept 'update-units.ini'

# A program's full path, with cargo's own folder and Git's usual ones looked in too ('' if none).
function Find-Tool([string]$Name) {
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if ((Test-Path $cargoBin) -and ($env:Path -notlike "*$cargoBin*")) { $env:Path = "$cargoBin;$env:Path" }
    $c = Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($c) { return $c.Source }
    if ($Name -eq 'git') {
        foreach ($p in @("$env:ProgramFiles\Git\cmd\git.exe", "${env:ProgramFiles(x86)}\Git\cmd\git.exe", "$env:LOCALAPPDATA\Programs\Git\cmd\git.exe")) {
            if ($p -and (Test-Path -LiteralPath $p -PathType Leaf)) { $env:Path = "$(Split-Path $p -Parent);$env:Path"; return $p }
        }
    }
    ''
}

# A line a tool wrote, as text: Windows PowerShell wraps the lines a tool writes to its error stream, and an
# empty one reads as the wrapper's type name, which is no line of the tool's.
function ConvertTo-ToolLine($Item) {
    $line = "$Item"
    if ($Item -is [System.Management.Automation.ErrorRecord] -and $line -eq 'System.Management.Automation.RemoteException') { return '' }
    $line
}

# git in the repository folder: its output lines, and $LASTEXITCODE as git left it.
function Invoke-Git {
    $ErrorActionPreference = 'Continue'
    $out = @(& git -C $repo @args 2>&1 | ForEach-Object { ConvertTo-ToolLine $_ })
    $out
}

# The Rust toolchain rust-toolchain.toml asks for ('' if none).
function Get-PinnedToolchain {
    $f = Join-Path $repo 'rust-toolchain.toml'
    if (-not (Test-Path -LiteralPath $f -PathType Leaf)) { return '' }
    $m = [regex]::Match([IO.File]::ReadAllText($f), '(?m)^\s*channel\s*=\s*"([^"]+)"')
    if ($m.Success) { $m.Groups[1].Value } else { '' }
}

# What an update needs on this PC: @(@{ name; ok; text; fix }).
function Get-UpdateNeeds {
    $needs = @()
    $git = Find-Tool 'git'
    $needs += [ordered]@{ name = 'Git'; ok = [bool]$git; text = $(if ($git) { $git } else { 'not found' }); fix = 'Install Git for Windows: https://git-scm.com/download/win' }
    $isRepo = $false
    if ($git) { $isRepo = (@(Invoke-Git rev-parse --is-inside-work-tree) -join '') -eq 'true' }
    $needs += [ordered]@{ name = 'This folder is a Git copy'; ok = $isRepo; text = $(if ($isRepo) { $repo } else { "$repo has no Git history (downloaded as a zip?)" })
        fix = 'Get the launcher with git clone https://github.com/LibsMQG/hle-d3d12-amd, then build it once.' }
    $rustup = Find-Tool 'rustup'
    $cargo = Find-Tool 'cargo'
    $pin = Get-PinnedToolchain
    $haveRust = [bool]($rustup -and $cargo)
    $pinText = ''
    if ($haveRust -and $pin) {
        $list = @(& $rustup toolchain list 2>$null | ForEach-Object { "$_" })
        $pinText = $(if (@($list | Where-Object { $_ -like "$pin*" }).Count) { ", Rust $pin installed" } else { ", Rust $pin will be installed by the update" })
    }
    $needs += [ordered]@{ name = 'Rust (rustup and cargo)'; ok = $haveRust; text = $(if ($haveRust) { "$cargo$pinText" } else { 'not found' })
        fix = 'Install Rust with rustup: https://rustup.rs (it reads the version from rust-toolchain.toml).' }
    # The C++ build tools: an installation vswhere (the Visual Studio Installer's own tool) lists, with the
    # 64-bit linker in it.
    $vc = ''
    $vswhere = @(Resolve-Path -Path (Join-Path ${env:ProgramFiles(x86)} '* Visual Studio\Installer\vswhere.exe') -ErrorAction SilentlyContinue | Select-Object -First 1)
    if ($vswhere.Count) {
        foreach ($i in @(& $vswhere[0].Path -products * -property installationPath 2>$null)) {
            if (@(Resolve-Path -Path (Join-Path $i 'VC\Tools\MSVC\*\bin\Hostx64\x64\link.exe') -ErrorAction SilentlyContinue).Count) { $vc = $i; break }
        }
    }
    $needs += [ordered]@{ name = 'Visual Studio Build Tools (C++)'; ok = [bool]$vc; text = $(if ($vc) { $vc } else { 'not found' })
        fix = 'Install the Build Tools for Visual Studio with "Desktop development with C++": https://aka.ms/vs/17/release/vs_BuildTools.exe' }
    $sdk = ''
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10'
    $lib = @(Get-ChildItem -LiteralPath (Join-Path $kits 'Lib') -Directory -ErrorAction SilentlyContinue |
            Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'um\x64\kernel32.lib') } | Sort-Object Name -Descending | Select-Object -First 1)
    if ($lib) { $sdk = "$kits ($($lib[0].Name))" }
    $needs += [ordered]@{ name = 'Windows SDK'; ok = [bool]$sdk; text = $(if ($sdk) { $sdk } else { 'not found' })
        fix = 'It comes with the Build Tools ("Desktop development with C++" includes a Windows SDK).' }
    $needs
}

# CHANGELOG.md of a commit, as its versions: each '## ' heading (the version: date and name) with the
# '- ' lines under it, the newest first. None when the commit has no CHANGELOG.md.
function Get-Changelog([string]$Rev) {
    $out = @()
    $cur = $null
    foreach ($line in @(Invoke-Git show "${Rev}:CHANGELOG.md")) {
        if ($LASTEXITCODE -ne 0) { break }
        if ($line -match '^##\s+(.+?)\s*$') {
            $cur = [ordered]@{ head = $Matches[1]; items = [Collections.Generic.List[string]]::new() }
            $out += $cur
        } elseif ($cur -and $line -match '^\s*[-*]\s+(.+?)\s*$') {
            $cur.items.Add($Matches[1])
        } elseif ($cur -and $cur.items.Count -and $line -match '^\s+(\S.*?)\s*$') {
            $cur.items[$cur.items.Count - 1] += ' ' + $Matches[1]
        }
    }
    if ($LASTEXITCODE -ne 0) { return @() }
    @($out | ForEach-Object { [ordered]@{ head = $_.head; items = @($_.items) } })
}

function Get-ShortSha([string]$Sha) { if ($Sha.Length -ge 8) { $Sha.Substring(0, 8) } else { $Sha } }

# -UpdateCheck: what the Updates tab and Home say, as JSON.
function Get-UpdateFacts([string]$Built) {
    if (Test-Path -LiteralPath $releaseFile -PathType Leaf) { return Get-ReleaseFacts }
    $f = [ordered]@{ source = $updateSource; branch = $updateBranch; built = $Built; builtShort = (Get-ShortSha $Built); head = ''; latest = ''; latestShort = ''
        state = 'unknown'; text = ''; count = 0; commits = @(); changes = @(); dirty = $false; needs = @(Get-UpdateNeeds); canUpdate = $false; running = $false
    }
    $f.running = Test-OwnEngineRuns
    $git = Find-Tool 'git'
    if (-not $git) { $f.state = 'nogit'; $f.text = 'Updates need Git for Windows (see below).'; return $f }
    if (-not ($f.needs | Where-Object { $_.name -eq 'This folder is a Git copy' -and $_.ok })) {
        $f.state = 'norepo'; $f.text = 'This folder has no Git history, so it cannot be updated in place (see below).'; return $f
    }
    $f.head = (@(Invoke-Git rev-parse HEAD) -join '').Trim()
    if (-not $Built -or $Built -eq 'unknown') { $Built = $f.head; $f.built = $Built; $f.builtShort = Get-ShortSha $Built }
    $remote = @(Invoke-Git ls-remote $updateSource "refs/heads/$updateBranch")
    if ($LASTEXITCODE -ne 0 -or -not $remote.Count -or $remote[0] -notmatch '^([0-9a-f]{40})\s') {
        $f.state = 'offline'
        $f.text = "Could not reach $updateSource ($(($remote | Select-Object -Last 1) -replace '^fatal:\s*', '')). Check the internet connection and try again."
        return $f
    }
    $f.latest = $Matches[1]
    $f.latestShort = Get-ShortSha $f.latest
    $f.dirty = [bool](@(Invoke-Git status --porcelain --untracked-files=no) | Where-Object { $_ }).Count
    if ($f.latest -eq $Built -and $f.latest -eq $f.head) { $f.state = 'current'; $f.text = 'Up to date: this is the newest version.'; return $f }
    # The new commits themselves (a small download into this repository's history; nothing is changed).
    $null = Invoke-Git fetch --quiet --no-tags $updateSource $updateBranch
    if ($LASTEXITCODE -ne 0) { $f.state = 'offline'; $f.text = "Could not download the list of changes from $updateSource."; return $f }
    $null = Invoke-Git merge-base --is-ancestor $f.head FETCH_HEAD
    $forward = $LASTEXITCODE -eq 0
    if ($f.latest -eq $f.head) {
        # The source is already the newest; this window was built from an older one.
        $f.state = 'rebuild'
        $f.text = "The files are already at the newest version ($($f.latestShort)), but this launcher was built from $($f.builtShort): Update builds it again."
    } elseif ($forward) {
        $lines = @(Invoke-Git log --no-merges --format='%H%x09%cs%x09%s' -n 40 "$($f.head)..FETCH_HEAD")
        $f.count = [int]((@(Invoke-Git rev-list --count --no-merges "$($f.head)..FETCH_HEAD") -join '').Trim())
        $f.commits = @($lines | Where-Object { $_ -match "^[0-9a-f]{40}`t" } | ForEach-Object {
                $p = $_ -split "`t", 3
                [ordered]@{ sha = (Get-ShortSha $p[0]); date = $p[1]; title = $p[2] }
            })
        # What is new in broad lines: the versions of the new CHANGELOG.md that this copy's has not.
        $have = @(Get-Changelog $f.head | ForEach-Object { $_.head })
        $f.changes = @(Get-Changelog FETCH_HEAD | Where-Object { $have -notcontains $_.head })
        $f.state = 'available'
        $f.text = "Update available: $($f.count) change$(if ($f.count -ne 1) { 's' }) since this version."
    } else {
        $null = Invoke-Git merge-base --is-ancestor FETCH_HEAD $f.head
        if ($LASTEXITCODE -eq 0) { $f.state = 'ahead'; $f.text = 'This copy is newer than the public version: nothing to update.' }
        else { $f.state = 'diverged'; $f.text = 'This copy has changes of its own that are not in the public version, so it is not updated automatically.' }
    }
    if ($f.dirty -and $f.state -in @('available', 'rebuild')) { $f.text += ' This folder has files changed by hand: Update refuses until they are put back (git status lists them).' }
    $f.canUpdate = $f.state -in @('available', 'rebuild') -and -not $f.dirty -and -not $f.running -and -not @($f.needs | Where-Object { -not $_.ok }).Count
    $f
}

# -Update: the whole update, said step by step; 0 when built, else 1 with everything put back.
function Invoke-Update {
    $ErrorActionPreference = 'Continue'
    $writer = $null
    if ($Log) {
        New-Item -ItemType Directory -Force (Split-Path $Log -Parent) | Out-Null
        $writer = New-Object IO.StreamWriter($Log, $false, (New-Object Text.UTF8Encoding $false))
        $writer.AutoFlush = $true
    }
    $say = { param([string]$Text) Write-Host $Text; if ($writer) { $writer.WriteLine($Text) } }
    $progress = @{ step = 0; steps = 5; title = ''; done = 0; total = 0; line = ''; unit = '' }
    $setState = {
        param([int]$Step, [string]$Title)
        if ($Step -gt 0) { $progress.step = $Step; $progress.title = $Title; $progress.done = 0; $progress.total = 0 }
        if ($State) {
            $j = [ordered]@{ step = $progress.step; steps = $progress.steps; title = $progress.title; done = $progress.done; total = $progress.total; line = $progress.line; unit = $progress.unit } | ConvertTo-Json -Compress
            try { [IO.File]::WriteAllText("$State.new", $j, (New-Object Text.UTF8Encoding $false)); Move-Item -LiteralPath "$State.new" -Destination $State -Force } catch { }
        }
    }
    if (Test-Path -LiteralPath $releaseFile -PathType Leaf) {
        $code = @(Invoke-ReleaseUpdate $say $setState $progress)[-1]
        if ($writer) { $writer.Close() }
        return $code
    }
    $release = Join-Path $repo 'target\release'
    $hleExe = Join-Path $release 'hle.exe'
    $winExe = Join-Path $release 'hle-launcher.exe'
    $oldHead = ''
    $moved = $false
    $savedHle = $false
    $savedWin = $false
    $lockTaken = $false
    $shared = ''
    $fail = {
        param([string]$Why)
        & $say ''
        & $say "Update failed: $Why"
        # Everything put back as it was.
        if ($savedHle -and (Test-Path -LiteralPath "$hleExe.bak")) { Copy-Item -LiteralPath "$hleExe.bak" -Destination $hleExe -Force -ErrorAction SilentlyContinue; Remove-Item -LiteralPath "$hleExe.bak" -Force -ErrorAction SilentlyContinue }
        if ($savedWin -and (Test-Path -LiteralPath "$winExe.old")) {
            if (Test-Path -LiteralPath $winExe) { Remove-Item -LiteralPath $winExe -Force -ErrorAction SilentlyContinue }
            Move-Item -LiteralPath "$winExe.old" -Destination $winExe -Force -ErrorAction SilentlyContinue
        }
        if ($moved -and $oldHead) {
            $null = Invoke-Git reset --keep $oldHead
            & $say "The files are back at $(Get-ShortSha $oldHead)."
        }
        & $say 'Nothing else changed: the previous version is still the one that runs.'
        if ($lockTaken) { Remove-Item -LiteralPath $shared -Recurse -Force -ErrorAction SilentlyContinue }
        if ($writer) { $writer.Close() }
        1
    }

    & $setState 1 'Checking what is needed'
    & $say $(if ($EngineOnly) { "Building the engine (hle.exe) from the files in $repo" } else { "Update from $updateSource ($updateBranch) into $repo" })
    if (Test-OwnEngineRuns) { return (& $fail 'the game (hle.exe) is running. Close it first.') }
    # One build at a time on this PC: a .lock-build folder beside the copy while one builds (taken here
    # too, and given back however the build ends).
    $shared = Join-Path (Split-Path $repo -Parent) '.lock-build'
    # A lock left by a launcher build whose process is gone (closed mid-build) is taken back.
    $owner = Join-Path $shared 'owner'
    if ((Test-Path -LiteralPath $owner) -and ([IO.File]::ReadAllText($owner) -match '^hle-launcher pid=(\d+) ') -and -not (Get-Process -Id ([int]$Matches[1]) -ErrorAction SilentlyContinue)) {
        & $say "A build lock left by a launcher build that ended without giving it back: taken back."
        Remove-Item -LiteralPath $shared -Recurse -Force -ErrorAction SilentlyContinue
    }
    try {
        New-Item -ItemType Directory -Path $shared -ErrorAction Stop | Out-Null
        $lockTaken = $true
        $script:lockToGiveBack = $shared
        [IO.File]::WriteAllText($owner, "hle-launcher pid=$PID build of $repo, $((Get-Date).ToString('yyyy-MM-dd HH:mm:ss'))")
    } catch { return (& $fail "another build is running on this PC ($shared): try again when it ends.") }
    $missing = @(Get-UpdateNeeds | Where-Object { -not $_.ok -and (-not $EngineOnly -or $_.name -notmatch '^(Git|This folder is a Git copy)') })
    foreach ($m in $missing) { & $say "Missing: $($m.name). $($m.fix)" }
    if ($missing.Count) { return (& $fail 'something this PC needs to build is missing (above).') }
    if (-not $EngineOnly -and @(Invoke-Git status --porcelain --untracked-files=no | Where-Object { $_ }).Count) {
        foreach ($l in @(Invoke-Git status --short --untracked-files=no)) { & $say "  $l" }
        return (& $fail 'files in this folder were changed by hand (above): put them back or commit them, then try again.')
    }
    $pin = Get-PinnedToolchain
    if ($pin) {
        $list = @(& rustup toolchain list 2>$null | ForEach-Object { "$_" })
        if (-not @($list | Where-Object { $_ -like "$pin*" }).Count) {
            & $say "Installing Rust $pin (rust-toolchain.toml)..."
            & rustup toolchain install $pin --profile minimal 2>&1 | ForEach-Object { & $say "  $(ConvertTo-ToolLine $_)" }
            if ($LASTEXITCODE -ne 0) { return (& $fail "Rust $pin could not be installed.") }
        }
    }

    if ($EngineOnly) { $progress.steps = 3 }
    else {
    & $setState 2 'Downloading the new version'
    $oldHead = (@(Invoke-Git rev-parse HEAD) -join '').Trim()
    & $say "Now at $(Get-ShortSha $oldHead). Downloading..."
    Invoke-Git fetch --no-tags --progress $updateSource $updateBranch | ForEach-Object { & $say "  $_" }
    if ($LASTEXITCODE -ne 0) { return (& $fail "the download from $updateSource did not work.") }
    $newHead = (@(Invoke-Git rev-parse FETCH_HEAD) -join '').Trim()
    if ($newHead -ne $oldHead) {
        Invoke-Git merge --ff-only FETCH_HEAD | ForEach-Object { & $say "  $_" }
        if ($LASTEXITCODE -ne 0) { return (& $fail 'this copy has commits of its own, so it cannot move forward by itself.') }
        $moved = $true
        & $say "Files moved to $(Get-ShortSha $newHead)."
    } else { & $say 'The files are already the newest; building them.' }
    }

    # The exes as they are, to put back on a failure; the running window's exe is renamed (Windows lets a
    # running program be renamed, not overwritten), and the window removes the .old at its next start.
    if (Test-Path -LiteralPath $hleExe) { Copy-Item -LiteralPath $hleExe -Destination "$hleExe.bak" -Force; $savedHle = $true }
    if (-not $EngineOnly -and (Test-Path -LiteralPath $winExe)) {
        if (Test-Path -LiteralPath "$winExe.old") { Remove-Item -LiteralPath "$winExe.old" -Force -ErrorAction SilentlyContinue }
        try { Move-Item -LiteralPath $winExe -Destination "$winExe.old" -Force -ErrorAction Stop; $savedWin = $true }
        catch { return (& $fail "the launcher's exe could not be set aside ($($_.Exception.Message)).") }
    }
    $units = Read-KeyFile $unitsFile
    $parts = @(@{ Step = 3; Title = 'Building the engine (hle.exe)'; Dir = $repo; Key = 'Engine' },
        @{ Step = 4; Title = 'Building the launcher'; Dir = (Join-Path $repo 'launcher'); Key = 'Launcher' })
    if ($EngineOnly) { $parts = @(@{ Step = 2; Title = 'Building the engine (hle.exe)'; Dir = $repo; Key = 'Engine' }) }
    foreach ($part in $parts) {
        & $setState $part.Step $part.Title
        $lock = Join-Path $part.Dir 'Cargo.lock'
        $guess = [int](@([regex]::Matches([IO.File]::ReadAllText($lock), '(?m)^\[\[package\]\]')).Count * 1.1)
        $progress.total = [int](Get-KeptNumber $units $part.Key)
        if (-not $progress.total) { $progress.total = [math]::Max(1, $guess) }
        & $say ''
        & $say "$($part.Title): cargo build --locked --release in $($part.Dir)"
        $count = 0
        Push-Location $part.Dir
        try {
            & cargo build --locked --release --message-format json-render-diagnostics 2>&1 | ForEach-Object {
                $line = ConvertTo-ToolLine $_
                if ($line.StartsWith('{')) {
                    if ($line.Contains('"reason":"compiler-artifact"')) {
                        $count++
                        $progress.done = $count
                        if ($count -gt $progress.total) { $progress.total = $count + 1 }
                        $m = [regex]::Match($line, '"target":\{[^}]*?"name":"([^"]+)"')
                        if ($m.Success) { $progress.line = "built $($m.Groups[1].Value)" }
                        & $setState 0 ''
                    }
                } elseif ($line.Trim()) {
                    & $say $line
                    $progress.line = $line.Trim()
                    & $setState 0 ''
                }
            }
        } finally { Pop-Location }
        if ($LASTEXITCODE -ne 0) { return (& $fail "$($part.Title.ToLower()) did not work (its errors are above).") }
        $units[$part.Key] = [string]$count
    }
    try {
        New-Item -ItemType Directory -Force $kept | Out-Null
        [IO.File]::WriteAllLines($unitsFile, [string[]]@($units.Keys | Sort-Object | ForEach-Object { "$_=$($units[$_])" }), (New-Object Text.UTF8Encoding $false))
    } catch { }
    & $setState $progress.steps 'Done'
    if ($lockTaken) { Remove-Item -LiteralPath $shared -Recurse -Force -ErrorAction SilentlyContinue }
    if ($savedHle) { Remove-Item -LiteralPath "$hleExe.bak" -Force -ErrorAction SilentlyContinue }
    & $say ''
    & $say $(if ($EngineOnly) { 'The engine is built: target\release\hle.exe.' } else { "Updated to $(Get-ShortSha $newHead) and built. The launcher restarts now." })
    if ($writer) { $writer.Close() }
    0
}

# A switch's answer as JSON: in the -Log file (UTF-8, no byte-order mark), else printed.
function Write-Json($Value) {
    $json = $Value | ConvertTo-Json -Depth 6 -Compress
    if ($Log) { [IO.File]::WriteAllText($Log, $json, (New-Object Text.UTF8Encoding $false)) } else { $json }
}

# Updates first: they need none of the choices.
if ($UpdateCheck) {
    Write-Json (Get-UpdateFacts $Built)
    exit 0
}
if ($Update) {
    # The build lock is given back however the update ends (an error half-way included).
    $script:lockToGiveBack = ''
    $code = 1
    try { $code = @(Invoke-Update)[-1] }
    finally { if ($script:lockToGiveBack -and (Test-Path -LiteralPath $script:lockToGiveBack)) { Remove-Item -LiteralPath $script:lockToGiveBack -Recurse -Force -ErrorAction SilentlyContinue } }
    exit $code
}

# The resolutions this screen allows (a kept one it does not is left at the default).
$options.Output = @(Get-OutputOptions)
$s = Read-Choices $Settings
# What -Preset and -Build were given wins over what was kept (and is kept from then on: -Keep, or the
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
    $dlssFound = Find-Dlss $s
    $build = Resolve-Build $s
    $preset = Resolve-Preset $s
    $built = Join-Path $repo "target\$build\hle.exe"
    $stop = Get-SmallerStop $s
    $blocked = $(if ($exeCheck.Level -eq 'bad') { "the game (not found yet: Browse on Home)" }
        elseif (-not (Test-Path $built)) { "the engine to be built (target\$build\hle.exe)" }
        elseif ($configCheck.Level -eq 'bad') { "the settings file hle.toml ($($configCheck.Text))" }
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
        # What Automatic comes to on this PC, for the window's words: the display mode and the engine's copy.
        autoWindow = (Get-AutoWindow)
        autoBuild = (Resolve-Build @{ Build = 'auto' })
        warnings = @(Get-Warnings $s); play = (Format-PlayArgs (Get-PlayArgs $s $false)); output = $options.Output
        tuneShown = $shown; logs = $logs; settings = $Settings; ffxHome = $ffxHome; ffxMB = $ffxMB
        # Get AMD's DLLs has already put them where it puts them (each of AMD's sizes: the quick look;
        # Get AMD's DLLs checks their bytes and signature again before it downloads anything).
        ffxKept = [bool](-not @($ffxFiles | Where-Object { $p = Join-Path $ffxHome $_.Name; -not ((Test-Path -LiteralPath $p -PathType Leaf) -and (Get-Item -LiteralPath $p).Length -eq $_.Bytes) }).Count)
        # NVIDIA's DLSS (NVIDIA cards only): where it is, whether Get NVIDIA's DLSS has put it in its folder
        # (NVIDIA's sizes: the quick look), and whether a start with these choices uses it.
        dlss = [ordered]@{ nvidia = [bool](Test-DlssCard); path = $dlssFound.Path; from = $dlssFound.From; used = [bool](Test-DlssUsed $s)
            kept = [bool](-not @($dlssFiles | Where-Object { $p = Join-Path $dlssHome $_.Name; -not ((Test-Path -LiteralPath $p -PathType Leaf) -and (Get-Item -LiteralPath $p).Length -eq $_.Bytes) }).Count)
            home = $dlssHome; mb = $dlssMB; version = $dlssVersion }
        search = [ordered]@{ notes = @($searchLog); seconds = [math]::Round($searchSeconds, 1); file = $searchLogFile }
    } | ConvertTo-Json -Depth 6 -Compress
    if ($Log) { [IO.File]::WriteAllText($Log, $json, (New-Object Text.UTF8Encoding $false)) } else { $json }
    exit 0
}
if ($ListSettings) {
    $a = Get-PlayArgs $s $false
    $a.List = $true
    # The settings file the start would hand over (as Invoke-Start does), so that its paths are listed.
    $configPath = Get-ConfigPath $s
    if ($configPath) { $env:HLE_CONFIG = $configPath } else { Remove-Item Env:HLE_CONFIG -ErrorAction SilentlyContinue }
    $lines = @(& $play @a *>&1 | ForEach-Object { "$_" })
    if ($Log) { [IO.File]::WriteAllLines($Log, [string[]]$lines, (New-Object Text.UTF8Encoding $false)) } else { $lines }
    exit 0
}
if ($Plan) {
    # The pipelines the cache holds for the next start, counted (nothing is made, the title does not
    # start). As the window says it: a short line, a longer one, its level.
    $f = Get-PipelinePlan $s
    Write-Json ([ordered]@{ short = $f.Short; long = $f.Long; level = $f.Level; files = [long]$f.Files; more = [bool]$f.More; bytes = [long]$f.Bytes; made = [string]$f.Made; older = [int]$f.Older })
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
if ($GetDlss) {
    $sayStep = {
        param([string]$Text)
        Write-Host $Text
        if ($Log) { [IO.File]::AppendAllText($Log, $Text + "`r`n", (New-Object Text.UTF8Encoding $false)) }
    }
    exit (Get-DlssFromNvidia $dlssHome $sayStep)
}
if ($CheckDlss) {
    $wrong = @(Test-DlssKept $dlssHome)
    if ($wrong.Count) { Write-Output "Not right: $($wrong -join '; ')"; exit 1 }
    Write-Output "Right: NVIDIA's DLSS $dlssVersion in $dlssHome, NVIDIA's bytes, signed by NVIDIA."
    exit 0
}
if ($CheckFidelityFX) {
    $wrong = @(Test-FidelityFXKept $ffxHome)
    if ($wrong.Count) { Write-Output "Not right: $($wrong -join '; ')"; exit 1 }
    Write-Output "Right: $($ffxFiles.Count) files in $ffxHome, AMD's bytes, the DLLs signed by AMD."
    exit 0
}
if ($Get) {
    $sayStep = {
        param([string]$Text)
        Write-Host $Text
        if ($Log) { [IO.File]::AppendAllText($Log, $Text + "`r`n", (New-Object Text.UTF8Encoding $false)) }
    }
    switch ($Get) {
        'agility' { exit (Get-AgilitySdk $sayStep) }
        'vcruntime' { exit (Get-VcRuntime $sayStep) }
        default { & $sayStep "Not known: -Get $Get."; exit 1 }
    }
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
    Write-Host '(cargo build --locked --release in launcher\; a minute or two the first time).'
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if ((Test-Path $cargoBin) -and ($env:Path -notlike "*$cargoBin*")) { $env:Path = "$cargoBin;$env:Path" }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Host 'cargo is not on this PC: README.md, Build, says what it needs.' -ForegroundColor Yellow
        exit 1
    }
    # Its own workspace, its target folder the repository's (launcher\.cargo\config.toml).
    Push-Location (Join-Path $repo 'launcher')
    try { & cargo build --locked --release } finally { Pop-Location }
    $window = Join-Path $repo 'target\release\hle-launcher.exe'
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $window -PathType Leaf)) {
        Write-Host 'Not built: its output is above (README.md, Build).' -ForegroundColor Yellow
        exit 1
    }
}
Start-Process -FilePath $window -ArgumentList @('-Settings', "`"$Settings`"") -WorkingDirectory $repo
exit 0
