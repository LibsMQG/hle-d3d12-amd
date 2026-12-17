# hle-d3d12-amd launcher: the start of the title with the choices of the start
# window (scripts\launcher.ps1). Each switch is one of the engine's settings (docs/environment-variables.md);
# what is not named is the engine's own default, and the engine's generic preset (HLE_PRESET) picks by
# this PC's card, RAM and processors where nothing else does.
#   scripts\play.ps1 -Exe <path of your own copy's executable>
# -Build        release (the default) or diag: target\<build>\hle.exe
# -Console      auto (the default: the preset's pick by the card's memory, Series X from 14 GiB),
#               series-x or series-s (--console)
# -Window       window (the default) or borderless; HLE_DISPLAY_MODE. Alt+Enter switches it in game.
# -Resolution   title (the title's own 3840x2160, the default), screen, or 2560x1440, 1920x1080,
#               1664x936, 1280x720, or the native ultrawide 3440x1440, 5120x1440; HLE_RESOLUTION
# -Upscaler     auto (the default: the engine's pick, DLSS where NVIDIA's is ready, else FSR where
#               AMD's loader is found, else the title's own), dlss, fsr, or off (the title's own);
#               HLE_UPSCALER
# -Scale        with an upscaler: native, ultra quality, quality, balanced, performance (the
#               engine's default), ultra performance; HLE_UPSCALER_SCALE
# -FrameGen     off (the default), 2x .. 6x; HLE_FRAME_GENERATION (needs an upscaler)
# -FidelityFX   the folder with AMD's amd_fidelityfx_loader_dx12.dll; HLE_FSR_PATH
# -FrameRate    title (its own 30, the default), 40, 60, 120, 240 or unlimited (1000, the engine's top); HLE_FRAME_RATE
# -SkipMovies   once (logos and intros) or all (the menu backgrounds too); HLE_SKIP_BINK
# -Cores        fast (the default), ccd, title or free: where the title's threads run; HLE_CORES
# -PipelineThreads  auto (the default: by processors and RAM) or a number; HLE_PRELOAD_THREADS
# -StreamBudget auto (the default: the engine's own, by the card's memory) or MB: what the title may
#               stream into the card (--stream-budget)
# -EmptyLists   skip (the default) or send: lists with nothing for the card; HLE_SKIP_EMPTY_LISTS
# -Counter      off (the default), small or medium: the performance panel; HLE_PERF_OVERLAY
# -Preset       auto (the default) or off: the engine's generic preset; HLE_PRESET
# -List         only print the settings this start would have, and stop
# -More         other settings, "NAME=value;NAME=value" (or a hashtable), over the ones above
# Where your copy, the caches and the saves are: [paths] of the settings file (HLE_CONFIG, else
# hle.toml in the repository folder): game_dir, cache_dir, data_dir; none, the engine keeps its
# caches and saves in %LOCALAPPDATA%\hle.
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
param(
    [Parameter(Mandatory)][string]$Exe,
    [ValidateSet('release', 'diag')][string]$Build = 'release',
    [ValidateSet('auto', 'series-x', 'series-s')][string]$Console = 'auto',
    [ValidateSet('window', 'borderless')][string]$Window = 'window',
    [string]$Resolution = 'title',
    [ValidateSet('auto', 'dlss', 'fsr', 'off')][string]$Upscaler = 'auto',
    [string]$Scale = '',
    [ValidateSet('off', '2x', '3x', '4x', '5x', '6x')][string]$FrameGen = 'off',
    [string]$FidelityFX = '',
    [ValidateSet('title', '40', '60', '120', '240', 'unlimited')][string]$FrameRate = 'title',
    [ValidateSet('', 'once', 'all')][string]$SkipMovies = '',
    [ValidateSet('fast', 'ccd', 'title', 'free')][string]$Cores = 'fast',
    [string]$PipelineThreads = 'auto',
    [ValidatePattern('^(auto|[1-9][0-9]{2,5})$')][string]$StreamBudget = 'auto',
    [ValidateSet('skip', 'send')][string]$EmptyLists = 'skip',
    [ValidateSet('off', 'small', 'medium')][string]$Counter = 'off',
    [ValidateSet('auto', 'off')][string]$Preset = 'auto',
    [switch]$List,
    [object]$More = @{}
)
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
# -More as a string ("K=V;K=V", or the text of a hashtable): `powershell -File` hands every argument
# over as text.
if ($More -is [string]) {
    $text = $More.Trim(); $More = @{}
    if ($text.StartsWith('@{') -and $text.EndsWith('}')) { $text = $text.Substring(2, $text.Length - 3) }
    foreach ($pair in ($text -split ';' | Where-Object { $_.Trim() })) {
        $k, $v = $pair -split '=', 2
        if ($null -eq $v -or -not $k.Trim()) { Write-Host "play.ps1: -More takes settings as K=V;K=V, not '$pair'"; return }
        $More[$k.Trim()] = $v.Trim().Trim("'", '"')
    }
} elseif ($More -isnot [hashtable]) {
    Write-Host "play.ps1: -More takes @{K='V'} or ""K=V;K=V"", not a $($More.GetType().Name)"; return
}

# [paths] of the settings file: game_dir, cache_dir, data_dir ('' when not there).
function Get-ConfigPaths {
    $config = $(if ($env:HLE_CONFIG) { $env:HLE_CONFIG } else { Join-Path $repo 'hle.toml' })
    if (-not [IO.Path]::IsPathRooted($config)) { $config = Join-Path $repo $config }
    $paths = @{ File = ''; game_dir = ''; cache_dir = ''; data_dir = '' }
    if (-not (Test-Path -LiteralPath $config -PathType Leaf)) { return $paths }
    $paths.File = $config
    foreach ($key in 'game_dir', 'cache_dir', 'data_dir') {
        $entry = Select-String -LiteralPath $config -Pattern "^\s*$key\s*=\s*([""'])(?<dir>.*?)\1" | Select-Object -First 1
        if (-not $entry) { continue }
        $dir = $entry.Matches[0].Groups['dir'].Value
        if ($entry.Matches[0].Groups[1].Value -eq '"') { $dir = $dir -replace '\\\\', '\' }
        if (-not [IO.Path]::IsPathRooted($dir)) { $dir = Join-Path (Split-Path $config -Parent) $dir }
        $paths[$key] = $dir
    }
    $paths
}

# The screen's size, as Windows has it now (for -Resolution screen): the main screen, the one the title
# opens on, as launcher.ps1 -ScreenCheck reads it (in real pixels); the card's own size if that fails.
function Get-ScreenSize {
    try {
        $check = & (Join-Path $PSScriptRoot 'launcher.ps1') -ScreenCheck | ConvertFrom-Json
        if ($check.screen -match '^\d+x\d+$') { return $check.screen }
    } catch { }
    try {
        $v = Get-CimInstance Win32_VideoController -ErrorAction Stop | Where-Object { $_.CurrentHorizontalResolution -gt 0 } | Select-Object -First 1
        if ($v) { return '{0}x{1}' -f $v.CurrentHorizontalResolution, $v.CurrentVerticalResolution }
    } catch { }
    ''
}

$settings = [ordered]@{}
$config = Get-ConfigPaths
if ($config.game_dir) { $settings.HLE_GAME_DIR = $config.game_dir }
if ($config.cache_dir) { $settings.HLE_CACHE_DIR = $config.cache_dir }
if ($config.data_dir) { $settings.HLE_DATA_DIR = $config.data_dir }
# The replacement shaders the build compiled (apps\hle\build.rs), beside the target folder.
$replace = Join-Path $repo 'target\shader-replace'
if (Test-Path -LiteralPath $replace -PathType Container) { $settings.HLE_SHADER_REPLACE = $replace }
$settings.HLE_DISPLAY_MODE = $(if ($Window -eq 'borderless') { 'borderless' } else { 'windowed' })
switch ($Resolution) {
    'title' { }
    'screen' { $size = Get-ScreenSize; if ($size) { $settings.HLE_RESOLUTION = $size } }
    default { $settings.HLE_RESOLUTION = $Resolution }
}
if ($Upscaler -ne 'auto') { $settings.HLE_UPSCALER = $Upscaler }
if ($Scale) { $settings.HLE_UPSCALER_SCALE = $Scale }
if ($FrameGen -ne 'off') { $settings.HLE_FRAME_GENERATION = $FrameGen }
if ($FidelityFX) { $settings.HLE_FSR_PATH = $FidelityFX }
# unlimited: the engine's top cap, 1000 (a frame clock of 1 ms); presents never wait for the screen (sync 0).
if ($FrameRate -eq 'unlimited') { $settings.HLE_FRAME_RATE = '1000' }
elseif ($FrameRate -ne 'title') { $settings.HLE_FRAME_RATE = $FrameRate }
if ($SkipMovies) { $settings.HLE_SKIP_BINK = $(if ($SkipMovies -eq 'all') { 'all' } else { '1' }) }
if ($Cores -ne 'fast') { $settings.HLE_CORES = $Cores }
if ($PipelineThreads -ne 'auto') { $settings.HLE_PRELOAD_THREADS = $PipelineThreads }
if ($EmptyLists -eq 'send') { $settings.HLE_SKIP_EMPTY_LISTS = '0' }
if ($Counter -ne 'off') { $settings.HLE_PERF_OVERLAY = $(if ($Counter -eq 'small') { 'mini' } else { 'medium' }) }
if ($Preset -eq 'off') { $settings.HLE_PRESET = 'off' }
foreach ($k in $More.Keys) { $settings[$k] = [string]$More[$k] }

# What this start runs with, one line, so that a log shows it.
$line = ($settings.Keys | Sort-Object | ForEach-Object { "$($_ -replace '^HLE_', '')=$($settings[$_])" }) -join ' '
$model = $(if ($Console -eq 'auto') { 'console by the preset' } else { "console $Console" })
if ($StreamBudget -ne 'auto') { $model += ", stream budget $StreamBudget MB" }
Write-Host "play.ps1 [$Build, $model] $($settings.Count) settings: $line"
if ($List) { return }

$hle = Join-Path $repo "target\$Build\hle.exe"
if (-not (Test-Path -LiteralPath $hle -PathType Leaf)) { Write-Host "play.ps1: no $hle. Build it first (README.md)."; return }
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { Write-Host "play.ps1: no $Exe."; return }
if (-not (Test-Path -LiteralPath (Join-Path (Split-Path $hle -Parent) 'D3D12\D3D12Core.dll') -PathType Leaf)) {
    Write-Host "play.ps1: no D3D12\D3D12Core.dll beside $hle (the Agility SDK, README.md): the engine falls back to Windows' own Direct3D 12."
}
# The settings of other starts and older lines go from this window (HLE_* but the
# paths), then this start's are put in.
Get-ChildItem Env: | Where-Object { $_.Name -match '^HLE_' -and $_.Name -ne 'HLE_CONFIG' } | ForEach-Object { Remove-Item -LiteralPath "Env:$($_.Name)" }
foreach ($k in $settings.Keys) { Set-Item -LiteralPath "Env:$k" -Value $settings[$k] }
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$run = @('run', $Exe)
if ($Console -ne 'auto') { $run += @('--console', $Console) }
if ($StreamBudget -ne 'auto') { $run += @('--stream-budget', $StreamBudget) }
$run += '--execute'
Push-Location (Split-Path $hle -Parent)
try {
    & $hle @run
} finally { Pop-Location }
