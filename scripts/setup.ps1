# hle-d3d12-amd setup: everything a player needs before the first start, in one go.
#   scripts\setup.ps1                 asks what it needs and says what it does
#   scripts\setup.ps1 -Check          only looks: this PC, the tools, hle.toml; changes nothing
#   scripts\setup.ps1 -Play           the same, then opens the start window (hle-launcher.exe),
#                                     whose Start starts the title, and ends with code 10 (handed
#                                     over); -Play -NoLauncher starts the title at once
#   start.cmd                         the same as -Play -NoShortcut, by double-click
# It goes through, in order:
#   1. this PC: Windows x64, AVX2, the graphics card and its driver, RAM and the page file
#      (with 32 GB of RAM the page file must be raised, docs/requirements.md)
#   2. the build tools: Rust (rustup; the toolchain itself is pinned in rust-toolchain.toml)
#      and the MSVC build tools; what is missing it offers to install with winget
#   3. hle.toml: where your own copy of the title is, and where caches and saves go
#      (outside this folder); an existing one is kept
#   4. the build: target\release\hle.exe (or -Build diag, the measurement build), and the start
#      window, target\release\hle-launcher.exe
#   5. a desktop shortcut that opens the start window (-NoLauncher: one that starts
#      scripts\play.ps1 with the chosen preset), and with -Play the window itself (-NoLauncher:
#      the start itself, scripts\play.ps1 with that preset and this build). A -Preset or -Build
#      given here is kept in the window's choices: it starts with them.
# Nothing of the title is downloaded or copied: you need your own copy of the software.
# Run it from a normal window, not as administrator (the winget installers ask for it
# themselves): the driver keeps its shader cache elsewhere for administrators.
param(
    [string]$Exe = '',
    [string]$DataDir = '',
    [ValidateSet('Tuned', 'RX7900XTX', 'Safe')][string]$Preset = '',
    [ValidateSet('release', 'diag')][string]$Build = 'release',
    [switch]$Check,
    [switch]$NoBuild,
    [switch]$NoShortcut,
    [switch]$Play,
    [switch]$NoLauncher,
    [switch]$Yes
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$problems = New-Object System.Collections.Generic.List[string]
$warnings = New-Object System.Collections.Generic.List[string]

function Write-Step([string]$text) { Write-Host ''; Write-Host "== $text" -ForegroundColor Cyan }
function Write-Ok([string]$text) { Write-Host "  ok    $text" -ForegroundColor Green }
function Write-Warn([string]$text) { Write-Host "  warn  $text" -ForegroundColor Yellow; $warnings.Add($text) }
function Write-Bad([string]$text) { Write-Host "  FAIL  $text" -ForegroundColor Red; $problems.Add($text) }
function Confirm-Choice([string]$question, [bool]$default = $true) {
    if ($Yes) { return $default }
    $hint = $(if ($default) { '[Y/n]' } else { '[y/N]' })
    $a = Read-Host "  $question $hint"
    if ([string]::IsNullOrWhiteSpace($a)) { return $default }
    return $a.Trim().ToLower().StartsWith('y')
}
function Get-SourceList([string]$root) {
    # What the executable is made of: every source file with the hash of its contents.
    # Contents, not dates, because files put back by hand can carry an OLD date (an archive
    # unpacked over this folder, a file copied with its own date kept), and cargo, which goes
    # by dates, would then keep the executable it already has. 253 files here, under a second.
    $files = @()
    foreach ($d in 'apps', 'crates') {
        $p = Join-Path $root $d
        if (Test-Path $p) {
            $files += @(Get-ChildItem $p -Recurse -File -ErrorAction SilentlyContinue |
                Where-Object { $_.Extension -in '.rs', '.toml', '.hlsl' })
        }
    }
    foreach ($f in 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml') {
        $p = Join-Path $root $f
        if (Test-Path $p) { $files += @(Get-Item $p) }
    }
    $out = New-Object System.Collections.Generic.List[string]
    foreach ($i in $files) {
        try { $h = (Get-FileHash -LiteralPath $i.FullName -Algorithm SHA256).Hash } catch { $h = 'unread' }
        $out.Add("$($i.FullName.Substring($root.Length).TrimStart('\'))|$h")
    }
    return @($out | Sort-Object)
}
function Read-Line([string]$prompt) {
    # Read-Host throws where there is no console to ask on (a pipe, a scheduled run): the
    # callers take an empty answer as "nobody answered" and say what to pass instead.
    try { return (Read-Host $prompt).Trim('"', ' ') } catch { return '' }
}
function Test-Inside([string]$path, [string]$folder) {
    $p = [IO.Path]::GetFullPath($path).TrimEnd('\') + '\'
    $f = [IO.Path]::GetFullPath($folder).TrimEnd('\') + '\'
    return $p.StartsWith($f, [StringComparison]::OrdinalIgnoreCase)
}
function Update-SessionPath {
    $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if ((Test-Path $cargoBin) -and ($env:Path -notlike "*$cargoBin*")) { $env:Path = "$cargoBin;$env:Path" }
}

Write-Host "hle-d3d12-amd setup ($repo)$(if ($Check) { ', -Check: nothing is changed' })"

# ---------------------------------------------------------------------------
Write-Step '1. This PC'
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ($isAdmin) { Write-Warn 'this window runs as administrator: start the title from a normal window (the driver keeps its shader cache elsewhere for administrators)' }

$os = Get-CimInstance Win32_OperatingSystem
if (-not [Environment]::Is64BitOperatingSystem) { Write-Bad "Windows is not 64-bit ($($os.Caption))" }
elseif ([int]$os.BuildNumber -lt 19041) { Write-Bad "$($os.Caption) build $($os.BuildNumber): Windows 10 2004 (19041) or newer is needed" }
else { Write-Ok "$($os.Caption) build $($os.BuildNumber), 64-bit" }

Add-Type -Namespace HleSetup -Name Cpu -MemberDefinition '[DllImport("kernel32.dll")] public static extern bool IsProcessorFeaturePresent(uint feature);'
$cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1)
$logical = [Environment]::ProcessorCount
if ([HleSetup.Cpu]::IsProcessorFeaturePresent(40)) { Write-Ok "$($cpu.Name.Trim()), $logical logical processors, AVX2" }
else { Write-Bad "$($cpu.Name.Trim()) has no AVX2: the runtime needs it" }

# The card's VRAM from the driver's registry key (Win32_VideoController stops at 4 GB).
$cards = @()
$classKey = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
Get-ChildItem $classKey -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -match '^\d{4}$' } | ForEach-Object {
    $p = Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue
    if ($p.DriverDesc -and $p.'HardwareInformation.qwMemorySize') {
        $cards += [pscustomobject]@{ Name = $p.DriverDesc; Driver = $p.DriverVersion; VramGB = [math]::Round([double]$p.'HardwareInformation.qwMemorySize' / 1GB) }
    }
}
if (-not $cards) {
    $cards = Get-CimInstance Win32_VideoController | ForEach-Object { [pscustomobject]@{ Name = $_.Name; Driver = $_.DriverVersion; VramGB = 0 } }
}
$card = $cards | Sort-Object VramGB -Descending | Select-Object -First 1
$vramGB = 0
if (-not $card) { Write-Bad 'no graphics card found' }
else {
    $vramGB = $card.VramGB
    $vramText = $(if ($vramGB) { "$vramGB GB" } else { 'VRAM unknown' })
    if ($card.Name -match 'Radeon RX 7[89]00') { Write-Ok "$($card.Name), $vramText, driver $($card.Driver) (the card family this project is measured on)" }
    elseif ($card.Name -match 'Radeon|AMD') { Write-Ok "$($card.Name), $vramText, driver $($card.Driver) (AMD, not the measured RX 7900 XTX: start from -Tuned)" }
    else { Write-Warn "$($card.Name), $vramText, driver $($card.Driver): not an AMD card; this project is developed on an RX 7900 XTX and needs shader model 6.6 and mesh shaders" }
    if ($vramGB -and $vramGB -le 12) { Write-Warn "$vramGB GB of VRAM: on the reference PC the title uses about 11 GB; watch Dedicated GPU memory in Task Manager" }
}

$ramGB = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)
if ($ramGB -lt 16) { Write-Warn "$ramGB GB of RAM: under 16 GB is not tested at all" } else { Write-Ok "$ramGB GB of RAM" }

# The process commits more than the RAM: below RAM + page file the title stops with
# "no host list for a state prelude" (0x8007000E). The reference PC (32 GB) runs with a
# page file of 32 GB initial, 88 GB most (docs/requirements.md).
$cs = Get-CimInstance Win32_ComputerSystem
$files = @(Get-CimInstance Win32_PageFileSetting -ErrorAction SilentlyContinue)
$usage = @(Get-CimInstance Win32_PageFileUsage -ErrorAction SilentlyContinue)
# Asked: at most twice the RAM (Windows caps one page file at three times the RAM); with 20 GB
# of RAM or less, three times the RAM from the start (a page file left to grow did not grow in
# time on a 16 GB PC).
$commitGB = [math]::Round($os.TotalVirtualMemorySize * 1KB / 1GB)
$needGB = $(if ($ramGB -le 20) { $ramGB * 3 } else { [math]::Max(32, $ramGB * 2) })
$advice = $(if ($ramGB -le 20) { "$($ramGB * 3) GB initial and most" } else { "at least $([math]::Max(16, $ramGB)) GB initial and $([math]::Min($ramGB * 3, [math]::Max($needGB, 88))) GB most" })
$pageLow = $false
if ($cs.AutomaticManagedPagefile) {
    $pageLow = $true
    Write-Warn "the page file is managed by Windows (now $commitGB GB of commit in all): set it by hand to $advice"
} elseif (-not $files -and -not $usage) {
    $pageLow = $true
    Write-Bad "there is no page file: the title commits more memory than the RAM; set one of $advice"
} else {
    $maxGB = [math]::Round((($files | Measure-Object MaximumSize -Sum).Sum) / 1KB)   # MB -> GB
    if (-not $maxGB) { $maxGB = [math]::Round((($usage | Measure-Object AllocatedBaseSize -Sum).Sum) / 1KB) }
    $where = ($usage | ForEach-Object { $_.Name }) -join ', '
    if ($maxGB -lt $needGB) {
        $pageLow = $true
        Write-Warn "page file at most $maxGB GB ($where): raise it to $advice (long sessions crashed until it was raised)"
    } else { Write-Ok "page file at most $maxGB GB ($where)" }
}
if ($pageLow -and -not $Check) {
    Write-Host '  The page file is set in System > About > Advanced system settings > Performance >'
    Write-Host '  Settings > Advanced > Virtual memory > Change (then restart Windows). This script does not change it;'
    Write-Host '  scripts\pagefile.ps1 -Set does, after asking (Windows then asks for administrator rights).'
    if (Confirm-Choice 'Open that window now?' $false) { Start-Process SystemPropertiesPerformance.exe }
}

# ---------------------------------------------------------------------------
Write-Step '2. Build tools'
Update-SessionPath
$winget = Get-Command winget -ErrorAction SilentlyContinue
function Install-WithWinget([string]$what, [string]$id, [string[]]$extra) {
    if ($Check) { Write-Bad "$what is missing"; return $false }
    if (-not $winget) { Write-Bad "$what is missing and winget is not here: install it by hand (README.md, How to run it)"; return $false }
    if (-not (Confirm-Choice "$what is missing. Install it with winget ($id)?")) { Write-Bad "$what is missing"; return $false }
    & winget install --id $id --exact --source winget --accept-package-agreements @extra
    Update-SessionPath
    return $true
}

$rustup = Get-Command rustup -ErrorAction SilentlyContinue
if (-not $rustup) {
    if (Install-WithWinget 'Rust (rustup)' 'Rustlang.Rustup' @()) { $rustup = Get-Command rustup -ErrorAction SilentlyContinue }
}
if ($rustup) { Write-Ok "rustup ($($rustup.Source)); the toolchain of rust-toolchain.toml is fetched by the first build" }

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
function Find-Msvc {
    if (-not (Test-Path $vswhere)) { return $null }
    $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($vs) { return $vs } else { return $null }
}
$msvc = Find-Msvc
if (-not $msvc) {
    $override = '--add Microsoft.VisualStudio.Workload.VCTools --add Microsoft.VisualStudio.Component.Windows11SDK.22621 --includeRecommended --passive --norestart'
    if (Install-WithWinget 'The MSVC build tools' 'Microsoft.VisualStudio.2022.BuildTools' @('--override', $override)) { $msvc = Find-Msvc }
}
if ($msvc) { Write-Ok "MSVC build tools ($msvc)" } elseif (-not ($problems -like 'The MSVC*')) { Write-Bad 'the MSVC build tools are still not found (a restart of this window may be needed)' }

# ---------------------------------------------------------------------------
Write-Step '3. hle.toml (where your files are)'
$toml = Join-Path $repo 'hle.toml'
# The config file of earlier releases (victory.toml, before 2026-12-02) is renamed, not asked for again.
$oldToml = Join-Path $repo 'victory.toml'
if (-not (Test-Path $toml) -and (Test-Path $oldToml)) {
    if ($Check) { Write-Warn 'victory.toml (the name of earlier releases) is read in place of hle.toml; setup without -Check renames it'; $toml = $oldToml }
    else { Move-Item $oldToml $toml; Write-Ok 'victory.toml (the name of earlier releases) renamed hle.toml' }
}
$gameDir = ''
$haveToml = Test-Path $toml
if ($haveToml) {
    $line = Select-String -Path $toml -Pattern "^\s*game_dir\s*=\s*['""](.+)['""]" | Select-Object -First 1
    if ($line) { $gameDir = $line.Matches[0].Groups[1].Value }
}
# A hle.toml whose game_dir leads nowhere is asked about again instead of only being
# reported: hle.example.toml copied with its example path left in it is the usual way in,
# and the answer then changes that one line and leaves the rest of the file alone.
if ($haveToml -and $gameDir -and (Test-Path $gameDir)) {
    Write-Ok "hle.toml is there and is kept (game_dir = $gameDir)"
} elseif ($Check) {
    if (-not $haveToml) { Write-Bad 'no hle.toml: run scripts\setup.ps1 without -Check, or copy hle.example.toml' }
    elseif ($gameDir) { Write-Bad "hle.toml says game_dir = $gameDir, which does not exist: run scripts\setup.ps1 without -Check and it asks for your copy" }
    else { Write-Bad 'hle.toml has no game_dir: run scripts\setup.ps1 without -Check and it asks for your copy' }
} else {
    if ($haveToml -and $gameDir) { Write-Warn "hle.toml says game_dir = $gameDir, which does not exist (hle.example.toml's own example path, if it was copied as it is)" }
    elseif ($haveToml) { Write-Warn 'hle.toml has no game_dir' }
    $tries = 0
    while (-not $Exe -or -not (Test-Path $Exe -PathType Leaf)) {
        if ($Exe) { Write-Host "  No file $Exe." }
        if ($Yes) { Write-Bad 'no -Exe given'; break }
        if (++$tries -gt 3) { Write-Bad 'no path of your own copy was given: pass -Exe to scripts\setup.ps1'; break }
        $Exe = Read-Line '  Path of the executable of your own copy of the title'
    }
    if ($Exe -and (Test-Path $Exe -PathType Leaf)) {
        $Exe = (Resolve-Path $Exe).Path
        $gameDir = Split-Path $Exe -Parent
        if (-not $DataDir) { $DataDir = "$repo-data" }
        $DataDir = [IO.Path]::GetFullPath($DataDir)
        if (Test-Inside $gameDir $repo) { Write-Bad "your copy is inside this folder ($gameDir): move it outside; the tools refuse paths in the repository" }
        elseif (Test-Inside $DataDir $repo) { Write-Bad "-DataDir $DataDir is inside this folder: pick one outside" }
        elseif ($haveToml) {
            # Only game_dir: cache_dir, data_dir and anything else set by hand stay as they are.
            $kept = [IO.File]::ReadAllText($toml)
            $set = "game_dir = '$gameDir'".Replace('$', '$$')     # $ in a path is not a group
            if ($kept -match '(?m)^\s*game_dir\s*=') { $kept = $kept -replace '(?m)^\s*game_dir\s*=.*$', $set }
            elseif ($kept -match '(?m)^\s*\[paths\]\s*$') { $kept = $kept -replace '(?m)^\s*\[paths\]\s*$', "[paths]`r`n$set" }
            else { $kept = $kept.TrimEnd() + "`r`n`r`n[paths]`r`n$set`r`n" }
            [IO.File]::WriteAllText($toml, $kept, (New-Object Text.UTF8Encoding $false))
            Write-Ok "hle.toml: game_dir is now $gameDir (the rest of the file is as it was)"
        }
        else {
            $cache = Join-Path $DataDir 'cache'; $data = Join-Path $DataDir 'data'
            New-Item -ItemType Directory -Force $cache, $data | Out-Null
            $text = @(
                '# Written by scripts\setup.ps1 (hle.example.toml says what each line is).'
                '[paths]'
                "game_dir = '$gameDir'"
                "cache_dir = '$cache'"
                "data_dir = '$data'"
                'test_titles = []'
            ) -join "`r`n"
            [IO.File]::WriteAllText($toml, $text + "`r`n", (New-Object Text.UTF8Encoding $false))
            Write-Ok "hle.toml written: game $gameDir, caches and saves in $DataDir"
        }
    }
}
if ($gameDir -and -not (Test-Path $gameDir)) { Write-Bad "game_dir $gameDir does not exist" }
if (-not $Exe -and $gameDir -and (Test-Path $gameDir)) {
    # Biggest first: a title's own executable is far larger than the tools shipped beside it,
    # so [1] is the one to offer, and the one to take when nobody can be asked.
    $found = @(Get-ChildItem $gameDir -Filter *.exe -File -ErrorAction SilentlyContinue | Sort-Object Length -Descending)
    if ($found.Count -eq 1) { $Exe = $found[0].FullName }
    elseif ($found.Count -gt 1) {
        if ($Check -or $Yes) {
            $Exe = $found[0].FullName
            Write-Warn "$($found.Count) executables in $gameDir`: taking the biggest, $($found[0].Name) ($([math]::Round($found[0].Length / 1MB)) MB); -Exe picks another"
        } else {
            for ($i = 0; $i -lt $found.Count; $i++) {
                Write-Host "  [$($i + 1)] $($found[$i].Name), $([math]::Round($found[$i].Length / 1MB)) MB$(if ($i -eq 0) { '   <- the biggest, most likely the title' })"
            }
            $n = Read-Line '  Which one is the title [1]'
            if ([string]::IsNullOrWhiteSpace($n)) { $n = '1' }
            if ($n -match '^\d+$' -and [int]$n -ge 1 -and [int]$n -le $found.Count) { $Exe = $found[[int]$n - 1].FullName }
        }
    }
}
if ($Exe -and -not (Test-Path $Exe -PathType Leaf)) { Write-Bad "no file $Exe"; $Exe = '' }
elseif ($Exe) { Write-Ok "the title: $Exe" } elseif (-not $Check) { Write-Warn 'no executable picked: pass -Exe to scripts\setup.ps1 for the shortcut' }

# ---------------------------------------------------------------------------
Write-Step "4. Build ($Build)"
$hle = Join-Path $repo "target\$Build\hle.exe"
# What the last build made here was made of, kept beside the executable it made.
$stamp = Join-Path $repo "target\$Build\hle-sources.txt"
$sources = Get-SourceList $repo
$was = @{}
if (Test-Path $stamp) {
    foreach ($row in (Get-Content -LiteralPath $stamp -ErrorAction SilentlyContinue)) {
        $k, $h = $row -split '\|', 2
        if ($k) { $was[$k] = $h }
    }
}
$changed = @()
$gone = @()
if ($was.Count) {
    $now = @{}
    foreach ($row in $sources) { $k, $h = $row -split '\|', 2; $now[$k] = $h }
    $changed = @($now.Keys | Where-Object { -not $was.ContainsKey($_) -or $was[$_] -ne $now[$_] })
    $gone = @($was.Keys | Where-Object { -not $now.ContainsKey($_) })
}
$replaced = ($changed.Count + $gone.Count) -gt 0

# The start window: a small program of its own, always the release build.
$windowExe = Join-Path $repo 'target\release\hle-launcher.exe'
if ($Check -or $NoBuild) {
    if (Test-Path $hle) { Write-Ok "$hle is there ($((Get-Item $hle).LastWriteTime))" } else { Write-Warn "no $hle yet" }
    if ($replaced) { Write-Warn "$($changed.Count) source file(s) changed and $($gone.Count) gone since the build that made it: it is out of date, a build takes them" }
    elseif ($was.Count) { Write-Ok 'the sources are the ones that executable was built from' }
    if (-not $NoLauncher) {
        if (Test-Path $windowExe) { Write-Ok "the start window, $windowExe, is there" } else { Write-Warn "no $windowExe yet: launcher.cmd builds it when it first opens" }
    }
} elseif ($problems.Count) {
    Write-Bad 'not built: fix what failed above first'
} else {
    # Files replaced by hand with an older date would be ignored by cargo: give those a
    # today's date, so the build takes them and nobody plays with an executable that is
    # not the sources in this folder.
    if ($replaced -and (Test-Path $hle)) {
        Write-Warn "the sources changed since the executable here was built ($($changed.Count) changed, $($gone.Count) gone): building again"
        $exeAt = (Get-Item $hle).LastWriteTimeUtc
        $older = @()
        foreach ($rel in $changed) {
            $f = Join-Path $repo $rel
            if ((Test-Path $f) -and ((Get-Item $f).LastWriteTimeUtc -le $exeAt)) {
                try { (Get-Item $f).LastWriteTime = Get-Date; $older += $rel } catch {}
            }
        }
        if ($older.Count) { Write-Host "  $($older.Count) of them were older than the executable (files put back with their own date): dated today, or the build would have kept the old one" }
    }
    $cargoArgs = @('build', '--locked', '-p', 'hle')
    if ($Build -eq 'release') { $cargoArgs += '--release' } else { $cargoArgs += @('--profile', 'diag', '--features', 'diagnostics') }
    Write-Host "  cargo $($cargoArgs -join ' ')   (the first build takes several minutes)"
    Push-Location $repo
    try { & cargo @cargoArgs; $built = ($LASTEXITCODE -eq 0) } finally { Pop-Location }
    if ($built -and (Test-Path $hle)) {
        Write-Ok "built $hle"
        try { [IO.File]::WriteAllLines($stamp, [string[]](Get-SourceList $repo)) } catch { Write-Warn "could not write $stamp`: the next run cannot tell whether the sources changed" }
    } else {
        Write-Bad 'the build failed (its output is above)'
        if ($replaced) {
            Write-Host '  The files here were replaced since the last build. If the failure names Cargo.lock,'
            Write-Host '  it no longer agrees with Cargo.toml: put both back from the same source (they belong'
            Write-Host '  together), or build once without --locked: cargo build --release -p hle'
        }
    }
    if ($built -and -not $NoLauncher) {
        Write-Host '  cargo build --locked --release -p hle-launcher   (the start window)'
        Push-Location $repo
        try { & cargo build --locked --release -p hle-launcher; $windowBuilt = ($LASTEXITCODE -eq 0) } finally { Pop-Location }
        if ($windowBuilt -and (Test-Path $windowExe)) { Write-Ok "built $windowExe" }
        else { Write-Warn 'the start window was not built (its output is above): launcher.cmd tries again when it opens' }
    }
}
if ((Test-Path $hle) -and (Test-Path $toml)) {
    Push-Location $repo
    try { & $hle config | ForEach-Object { Write-Host "        $_" } } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { Write-Bad 'hle config found a problem in hle.toml (above)' }
}

# ---------------------------------------------------------------------------
Write-Step '5. Preset and shortcut'
if (-not $Preset) {
    $Preset = $(if ($card -and $card.Name -match 'RX 7900 XTX' -and $ramGB -ge 32 -and $logical -ge 24) { 'RX7900XTX' } else { 'Tuned' })
}
$why = @{
    RX7900XTX = 'the measured values (RX 7900 XTX, 12-core Ryzen, 32 GB): every number in README.md is of it'
    Tuned     = 'the measured switches, sized to this PC when it starts; the one to start from'
    Safe      = 'without the newer, faster ways: the first thing to try when something is wrong'
}
Write-Ok "preset -$Preset ($($why[$Preset]))"
$playScript = Join-Path $repo 'scripts\play.ps1'
$playArgs = "-$Preset -Build $Build"
if ($Exe) { $playArgs += " -Exe `"$Exe`"" }
if ($Exe) { Write-Host "  To start it by hand: powershell -ExecutionPolicy Bypass -File `"$playScript`" $playArgs" }
# The start window (hle-launcher.exe; scripts\launcher.ps1 opens it, and builds it when it is not
# there), where the start's choices are made and Start starts the title; a -Preset or -Build given
# here is kept in its choices (launcher.ps1 -Keep), otherwise it keeps its own, found by itself at
# first.
$launcher = Join-Path $repo 'scripts\launcher.ps1'
$window = -not $NoLauncher -and (Test-Path $launcher)
$windowArgs = [ordered]@{}
if ($PSBoundParameters.ContainsKey('Preset')) { $windowArgs.Preset = $Preset }
if ($PSBoundParameters.ContainsKey('Build')) { $windowArgs.Build = $Build }
$windowSwitches = @($windowArgs.Keys | ForEach-Object { "-$_"; $windowArgs[$_] })
if ($window -and -not $Check -and $windowArgs.Count -and -not $problems.Count) {
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $launcher -Keep @windowSwitches
    if ($LASTEXITCODE -eq 0) { Write-Ok "the start window starts with $($windowSwitches -join ' ') (kept in its choices)" }
    else { Write-Warn 'the start window did not keep -Preset / -Build: pick them on its Engine tab' }
}
if (-not $Check -and -not $NoShortcut -and $Exe -and -not $problems.Count) {
    if (Confirm-Choice $(if ($window) { 'Make a desktop shortcut to the start window?' } else { 'Make a desktop shortcut to start it?' })) {
        $lnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'hle-d3d12-amd.lnk'
        $shell = New-Object -ComObject WScript.Shell
        $s = $shell.CreateShortcut($lnk)
        if ($window) {
            # The window itself; not built yet, launcher.cmd, which builds it the first time.
            $s.TargetPath = $(if (Test-Path $windowExe) { $windowExe } else { Join-Path $repo 'launcher.cmd' })
            $s.Description = 'hle-d3d12-amd: the start window (hle-launcher.exe)'
        } else {
            $s.TargetPath = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
            $s.Arguments = "-NoProfile -ExecutionPolicy Bypass -NoExit -File `"$playScript`" $playArgs"
            $s.Description = "scripts\play.ps1 $playArgs"
        }
        $s.WorkingDirectory = $repo
        $s.Save()
        Write-Ok "shortcut $lnk ($(if ($window) { 'the start window' } else { "play.ps1 $playArgs" }))"
    }
}

# ---------------------------------------------------------------------------
Write-Host ''
if ($problems.Count) {
    Write-Host "Not ready: $($problems.Count) thing(s) to fix:" -ForegroundColor Red
    $problems | ForEach-Object { Write-Host "  - $_" }
    exit 1
}
if ($warnings.Count) { Write-Host "Ready, with $($warnings.Count) warning(s) above." -ForegroundColor Yellow } else { Write-Host 'Ready.' -ForegroundColor Green }
Write-Host 'The first start translates the title''s shaders ahead (a few minutes, once) and the first'
Write-Host 'minutes in the world stutter while pipelines are made; later starts are quicker.'

# -Play: the start window, whose Start starts the title; with -NoLauncher (or without the window)
# the start itself here, with the same preset and build the shortcut would have used. The window
# opens on its own (scripts\launcher.ps1 with no switch opens hle-launcher.exe, built above, or
# builds it first), with no console: it shows what the start prints itself. This one then ends with
# code 10, which start.cmd takes as "handed over": it closes without waiting.
if ($Play -and -not $Check -and $window) {
    Write-Step '6. The start window'
    Write-Host '  Its Start starts the title (scripts\play.ps1 with the choices made there); start.cmd -NoLauncher starts it at once.'
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $launcher @windowSwitches
    if ($LASTEXITCODE -ne 0) { Write-Host ''; Write-Host 'The start window did not open: what it said is above.' -ForegroundColor Red; exit 1 }
    exit 10
}
if ($Play -and -not $Check) {
    if (-not $Exe) { Write-Host ''; Write-Host 'Not started: no executable of your own copy was picked.' -ForegroundColor Red; exit 1 }
    if (-not (Test-Path $playScript)) { Write-Host ''; Write-Host "Not started: no $playScript" -ForegroundColor Red; exit 1 }
    Write-Step "6. Starting ($Preset, $Build)"
    $pass = @{ Exe = $Exe; Build = $Build }
    $pass[$Preset] = $true
    Push-Location $repo
    try { & $playScript @pass } finally { Pop-Location }
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
