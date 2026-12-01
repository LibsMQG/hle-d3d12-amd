<#
  verify.ps1 - stage 1 of the field kit: does it run here, and what does it
  cost on this PC?

  ============================================================================
  WHAT THIS DOES
  ============================================================================
   1. Checks the things that have made earlier runs fail on other PCs before
      starting anything - above all the commit limit (memory plus page file),
      which on one PC caused crashes until the page file was raised.
   2. Writes out the exact command it is about to run, so you can read it.
   3. Starts the title through the layer's own launcher with its measured
      settings, and keeps the layer's log in a file on this PC.
   4. While you stand still in the game, samples what the process costs.
   5. Writes ONE small summary file: the numbers, nothing else.

  The log the title writes is long and stays on this PC. It is NOT the file to
  pass on - the summary is. (A separate step will make a thinned, checked
  excerpt of the log when one is needed.)

  Permission is asked once for the whole kit, in consent.ps1. If you have
  already answered on this PC, this step does not ask again.

  ----------------------------------------------------------------------------
  Usage:
    powershell -ExecutionPolicy Bypass -File verify.ps1 -Exe <your copy's exe>
    powershell -ExecutionPolicy Bypass -File verify.ps1 -Exe <...> -DryRun
        checks everything and prints the command, but starts nothing
    -Seconds 120   how long to measure once frames start (default 120)
    -Build release | diag   which build to run (default release)
    -Repo <path>   where the layer's checkout is, if it is not found by itself
  ----------------------------------------------------------------------------
#>

#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$Exe = '',
    # Read a log already taken on this PC instead of starting anything.
    [string]$FromLog = '',
    [string]$Repo = '',
    [ValidateRange(30, 1800)][int]$Seconds = 120,
    [ValidateSet('release', 'diag')][string]$Build = 'release',
    # NOT $PSScriptRoot as a default: PowerShell 5.1 leaves it empty when it
    # binds parameter defaults (it is fine in the body), and the file then
    # could not be written. It is resolved below instead.
    [string]$Out = '',
    [switch]$DryRun,
    [switch]$Yes
)

$ErrorActionPreference = 'Continue'
# Where the result goes, now that $PSScriptRoot really is set.
if (-not $Out) { $Out = $PSScriptRoot }
if (-not $Out) { $Out = (Get-Location).Path }
$lines = New-Object System.Collections.Generic.List[string]
function Add-Line([string]$text = '') { $lines.Add($text); Write-Host $text }
function Add-Head([string]$text) {
    Add-Line ''
    Add-Line "== $text $('=' * [Math]::Max(0, 68 - $text.Length))"
}
function Get-Median([double[]]$values) {
    if (-not $values -or $values.Count -eq 0) { return 0 }
    $s = $values | Sort-Object
    $n = $s.Count
    if ($n % 2 -eq 1) { return $s[[int](($n - 1) / 2)] }
    return ($s[$n / 2 - 1] + $s[$n / 2]) / 2
}
function Get-Pct([double[]]$values, [double]$p) {
    if (-not $values -or $values.Count -eq 0) { return 0 }
    $s = $values | Sort-Object
    $i = [int][Math]::Floor($p * ($s.Count - 1))
    return $s[$i]
}
# Any path that slipped into a kept line becomes a placeholder. The kit never
# means to collect one; this is the belt as well as the braces.
function Hide-Paths([string]$text) {
    $t = $text -replace '[A-Za-z]:\\[^\s"'',;)]*', '<path>'
    $t = $t -replace '\\\\[^\s"'',;)]+', '<path>'
    return $t
}

# Reading a file the game still has open.
function Read-Shared([string]$path) {
    if (-not (Test-Path $path)) { return '' }
    try {
        $fs = New-Object System.IO.FileStream($path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
        try {
            $sr = New-Object System.IO.StreamReader($fs)
            return $sr.ReadToEnd()
        } finally { $fs.Dispose() }
    } catch { return '' }
}

$frameRe = [regex]'([\d.]+) fps, ([\d.]+) ms/frame'
$started = $null
$peakCommitMB = 0; $peakWorkingMB = 0; $minFreeCommitMB = [int]::MaxValue; $samples = 0
$t0 = Get-Date

# ===========================================================================
# Permission: asked once for the whole kit, in consent.ps1.
# ===========================================================================
$gate = Join-Path $PSScriptRoot 'consent.ps1'
if (-not (Test-Path $gate)) {
    Write-Host ''
    Write-Host "  consent.ps1 is missing from $PSScriptRoot. It holds the question this step"
    Write-Host '  must ask before collecting anything, so nothing is collected. Put the whole'
    Write-Host '  kit in one folder and start again.'
    Write-Host ''
    exit 1
}
. $gate
$consent = Confirm-FieldConsent -Dir $PSScriptRoot -Yes:$Yes

Add-Line "Field check, stage 1. Started at $([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')) (UTC)."
Add-Line "Permission: $consent."
Add-Line 'This file holds counter values and this PC''s load, nothing else. No user name, PC'
Add-Line 'name, path, serial number, network address, program list, language or game name is'
Add-Line 'written into it; the title''s own log output is thrown away, only the layer''s kept.'

if (-not $FromLog -and -not $Exe) {
    Write-Host ''
    Write-Host '  Nothing to do: pass -Exe with the path of your own copy to measure a run,'
    Write-Host '  or -FromLog with a log taken earlier on this PC to read that instead.'
    Write-Host ''
    exit 1
}

# Everything down to the end of the sampling only happens when a run is being
# started; with -FromLog there is nothing to start.
if (-not $FromLog) {

# ===========================================================================
# Before starting anything
# ===========================================================================
Add-Head 'CHECKS BEFORE STARTING'
$stop = New-Object System.Collections.Generic.List[string]
$warn = New-Object System.Collections.Generic.List[string]

# Where the layer's checkout is: the launcher is scripts\play.ps1 in it.
$play = ''
$tries = @()
if ($Repo) { $tries += (Join-Path $Repo 'scripts\play.ps1') }
$tries += @(
    (Join-Path $PSScriptRoot '..\play.ps1'),
    (Join-Path $PSScriptRoot '..\..\scripts\play.ps1'),
    (Join-Path $PSScriptRoot '..\scripts\play.ps1'),
    (Join-Path $PSScriptRoot 'scripts\play.ps1')
)
foreach ($t in $tries) { if (-not $play -and (Test-Path $t)) { $play = (Resolve-Path $t).Path } }
if ($play) {
    Add-Line 'launcher      : found'
} else {
    Add-Line 'launcher      : NOT FOUND'
    $stop.Add('The layer''s launcher (scripts\play.ps1) was not found. Pass -Repo with the folder the layer was built in.')
}

$hle = ''
if ($play) {
    $hle = Join-Path (Split-Path (Split-Path $play -Parent) -Parent) "target\$Build\hle.exe"
    if (Test-Path $hle) {
        $h = (Get-FileHash $hle -Algorithm SHA256).Hash
        Add-Line "build         : $Build, SHA-256 $h"
        Add-Line '                (compare it with the one you were given, before trusting it)'
    } else {
        Add-Line "build         : target\$Build\hle.exe is NOT THERE"
        $stop.Add("There is no $Build build. Build it first, or pass -Build with the one you have.")
    }
}

if (Test-Path $Exe) {
    Add-Line 'your copy     : found'
} else {
    Add-Line 'your copy     : NOT FOUND at the path given'
    $stop.Add('The path given with -Exe does not exist.')
}

# The one that has actually bitten: the commit limit. The layer and the title
# together commit about 35-40 GB while playing, with bursts.
$commitGB = 0; $ramGB = 0
try {
    $os = Get-CimInstance -ClassName Win32_OperatingSystem -ErrorAction Stop |
        Select-Object -Property TotalVirtualMemorySize, FreeVirtualMemory, TotalVisibleMemorySize
    $commitGB = [math]::Round($os.TotalVirtualMemorySize / 1MB, 1)
    $ramGB = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1)
    Add-Line "commit limit  : $commitGB GB (memory plus page file), $([math]::Round($os.FreeVirtualMemory / 1MB, 1)) GB free now"
} catch { Add-Line 'commit limit  : (not read)' }
if ($commitGB -gt 0 -and $commitGB -lt 48) {
    $wantMB = 48 * 1024 - [int]($ramGB * 1024)
    if ($wantMB -lt 16384) { $wantMB = 16384 }
    $stop.Add("The commit limit is $commitGB GB. Playing needs about 35-40 GB with bursts above it, so this run would very likely die with 0x8007000E and teach us nothing. Set the page file to about $wantMB MB initial and at least as much maximum (System > About > Advanced system settings > Performance > Advanced > Virtual memory), restart, and start this again.")
} elseif ($commitGB -ge 48 -and $commitGB -lt 56) {
    $warn.Add("The commit limit is $commitGB GB, which should just do. If the run dies with 0x8007000E, raise the page file and try again.")
}

try {
    $drive = (Get-Item $Out).PSDrive
    if ($drive) {
        $freeGB = [math]::Round($drive.Free / 1GB, 1)
        Add-Line "room for logs : $freeGB GB free where the log goes"
        if ($freeGB -lt 2) { $stop.Add("Only $freeGB GB free where the log goes; it can reach a few hundred MB. Pass -Out somewhere with room.") }
    }
} catch { }

$already = @(Get-Process hle -ErrorAction SilentlyContinue)
if ($already.Count -gt 0) {
    Add-Line "running alre. : $($already.Count) copy already running"
    $stop.Add('A copy is already running. Close it first: two at once measure nothing.')
} else {
    Add-Line 'running alre. : nothing running yet'
}

if ($warn.Count -gt 0) {
    Add-Line ''
    foreach ($w in $warn) { Add-Line "  warning: $w" }
}
if ($stop.Count -gt 0) {
    Add-Line ''
    Add-Line 'STOPPED BEFORE STARTING ANYTHING:'
    foreach ($s in $stop) { Add-Line "  ! $s" }
    Write-Host ''
    Write-Host '  Nothing was started. Sort the above out and run this again.'
    Write-Host ''
    exit 1
}

# ===========================================================================
# The exact command, written down before it runs
# ===========================================================================
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
if (-not (Test-Path $Out)) { New-Item -ItemType Directory -Force $Out | Out-Null }
$log = Join-Path $Out "run-$stamp.log"
$outLog = Join-Path $Out "run-$stamp.out"
$runner = Join-Path $Out "run-$stamp.ps1"

# play.ps1 clears every HLE_* left in the environment except the four that
# say where files are, so the counters have to be handed to it with -More, not
# exported. Its log goes to the error stream, which is why that one is the file
# we keep.
$runnerText = @"
# Written by verify.ps1 at $([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')) UTC. This is the whole
# command, and the only thing started. Read it before you let it run.
#   HLE_LOG=info          the layer's own lines at the normal level
#   HLE_CPU_STATS=1       every 5 s: where the frame went, waits included
#   HLE_DISK_STATS=1      the streaming read report
#   HLE_PANEL=1           the numbers on the picture, so you can see it work
# (HLE_MEM_OWNERS is deliberately NOT set: it wants the path of a CSV to
#  write, and this kit puts no paths into the environment and leaves no stray
#  files behind. The memory questions come with a later step.)
& '$play' ``
    -Exe '$((Resolve-Path $Exe).Path)' ``
    -Tuned -Windowed -Build $Build ``
    -More @{ HLE_LOG = 'info'; HLE_CPU_STATS = '1'; HLE_DISK_STATS = '1'; HLE_PANEL = '1' }
"@
$runnerText | Out-File -FilePath $runner -Encoding utf8

Add-Head 'WHAT WILL BE STARTED'
Add-Line "The command is written to run-$stamp.ps1 next to this file. In short:"
Add-Line "  the layer's own launcher, preset -Tuned, $Build build, with three counters on"
Add-Line '  (frame and wait accounting, streaming reads, and the on-screen panel).'
Add-Line "The layer's log goes to run-$stamp.log on this PC and stays here."

if ($DryRun) {
    Write-Host ''
    Write-Host '  -DryRun: nothing was started. The command above is in:'
    Write-Host "    $runner"
    Write-Host ''
    Write-Host $runnerText
    Write-Host ''
    exit 0
}

# ===========================================================================
# The run
# ===========================================================================
Write-Host ''
Write-Host '  ----------------------------------------------------------------------'
Write-Host '  WHAT TO DO, ONCE THE GAME IS UP'
Write-Host ''
Write-Host '   1. Let it start. The first time it can take some minutes before the'
Write-Host '      picture appears: it is translating shaders. That is normal.'
Write-Host '   2. Get into the game world, outdoors, and then STAND STILL: do not'
Write-Host '      walk, drive or move the view. Measuring starts by itself as soon'
Write-Host "      as frames are being counted, and runs for $Seconds seconds."
Write-Host '   3. A line here will tell you when it is done. Then close the game'
Write-Host '      whenever you like.'
Write-Host ''
Write-Host '   Press any key here to stop measuring early. Nothing is sent anywhere.'
Write-Host '  ----------------------------------------------------------------------'
Write-Host ''

$proc = Start-Process -FilePath 'powershell.exe' `
    -ArgumentList @('-ExecutionPolicy', 'Bypass', '-NoProfile', '-File', $runner) `
    -RedirectStandardError $log -RedirectStandardOutput $outLog -PassThru

while ($true) {
    Start-Sleep -Seconds 2
    if ($proc.HasExited) {
        $seen = Read-Shared $log
        if (-not $frameRe.IsMatch($seen)) {
            Add-Head 'THE RUN ENDED BY ITSELF'
            Add-Line 'It stopped before a single frame was counted. The last lines of the layer''s log'
            Add-Line 'are kept below; that is usually enough to say why.'
        }
        break
    }
    $p = @(Get-Process hle -ErrorAction SilentlyContinue) | Sort-Object WorkingSet64 -Descending | Select-Object -First 1
    if ($p) {
        $commitMB = [int]($p.PrivateMemorySize64 / 1MB)
        $wsMB = [int]($p.WorkingSet64 / 1MB)
        if ($commitMB -gt $peakCommitMB) { $peakCommitMB = $commitMB }
        if ($wsMB -gt $peakWorkingMB) { $peakWorkingMB = $wsMB }
        $samples++
        try {
            $free = [int]((Get-CimInstance -ClassName Win32_OperatingSystem -Property FreeVirtualMemory -ErrorAction Stop).FreeVirtualMemory / 1024)
            if ($free -lt $minFreeCommitMB) { $minFreeCommitMB = $free }
        } catch { }
    }
    $text = Read-Shared $log
    $ms = $frameRe.Matches($text)
    if ($ms.Count -gt 0 -and -not $started) {
        $started = Get-Date
        Write-Host "  frames are being counted - measuring for $Seconds s from now"
    }
    $last = ''
    if ($ms.Count -gt 0) { $last = "last frame line: $($ms[$ms.Count - 1].Groups[2].Value) ms" }
    $elapsed = [int]((Get-Date) - $t0).TotalSeconds
    Write-Host ("  {0,4} s  commit {1,6} MB  working set {2,6} MB  {3}" -f $elapsed, $peakCommitMB, $peakWorkingMB, $last)

    if ($started -and ((Get-Date) - $started).TotalSeconds -ge $Seconds) {
        Write-Host ''
        Write-Host '  Done measuring. You can close the game whenever you like.'
        break
    }
    try {
        if ($Host.UI.RawUI.KeyAvailable) {
            [void]$Host.UI.RawUI.ReadKey('NoEcho,IncludeKeyDown')
            Write-Host ''
            Write-Host '  Stopped early, as asked. You can close the game whenever you like.'
            break
        }
    } catch { }
}

} # end of the part that starts and watches a run

if ($FromLog) {
    if (-not (Test-Path $FromLog)) {
        Write-Host ''
        Write-Host '  That log is not there. Nothing was read.'
        Write-Host ''
        exit 1
    }
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $log = (Resolve-Path $FromLog).Path
    if (-not (Test-Path $Out)) { New-Item -ItemType Directory -Force $Out | Out-Null }
    Add-Head 'READING A LOG TAKEN EARLIER'
    Add-Line 'No run was started and no check was made: the numbers below come from a log'
    Add-Line 'already on this PC. Nothing of this PC''s own load was sampled while it ran, so'
    Add-Line 'the "what it cost this PC" lines stay empty.'
}

# ===========================================================================
# What the log says - built from a list of lines we look for, not by
# stripping out the ones we do not want
# ===========================================================================
$text = Read-Shared $log
$ours = [regex]'^(\d{4}-\d\d-\d\dT[\d:.]+Z)\s+(INFO|WARN|ERROR)\s+(hle_gpu[a-z_:0-9]*|hle_core[a-z_:0-9]*|hle_system::runtime|hle_system::modules::xmem[a-z_:0-9]*|hle_system::modules::dstorage|hle_loader::descriptor_sites):\s(.*)$'
# The few lines that say what this PC's card and our own sizing turned out to be.
$wanted = @(
    'card memory the CPU maps', 'host wave lanes', 'shader cache key', 'D3D12.X device',
    'kept on the fast cores', 'HLE_CCD', 'display mode reported', 'the card:', 'of a budget of'
)

$kept = New-Object System.Collections.Generic.List[string]
$problems = New-Object System.Collections.Generic.List[string]
$fps = New-Object System.Collections.Generic.List[double]
$msPer = New-Object System.Collections.Generic.List[double]
$prepMs = New-Object System.Collections.Generic.List[double]
$backMs = New-Object System.Collections.Generic.List[double]
$draws = New-Object System.Collections.Generic.List[double]

foreach ($l in ($text -split "`r?`n")) {
    $m = $ours.Match(($l -replace '\x1b\[[0-9;]*m', ''))
    if (-not $m.Success) { continue }
    $level = $m.Groups[2].Value
    $body = $m.Groups[4].Value
    $stampOf = $m.Groups[1].Value.Substring(11, 8)

    $f = $frameRe.Match($body)
    if ($f.Success) {
        $fps.Add([double]$f.Groups[1].Value)
        $msPer.Add([double]$f.Groups[2].Value)
        # Of the frame line, the two parts that say where the time went:
        # "preparing" is our own submitting thread, which is what sets the
        # frame on the PC this was all measured on, and "copying back" is the
        # card's results being fetched. ("on the GPU" in the same line is one
        # item inside that accounting, not the card's share of the frame, so
        # it is not reported as one.)
        $pr = [regex]::Match($body, '\(([\d.]+) preparing')
        if ($pr.Success) { $prepMs.Add([double]$pr.Groups[1].Value) }
        $bk = [regex]::Match($body, '([\d.]+) copying back')
        if ($bk.Success) { $backMs.Add([double]$bk.Groups[1].Value) }
        $d = [regex]::Match($body, '(\d+) draws/frame')
        if ($d.Success) { $draws.Add([double]$d.Groups[1].Value) }
        continue
    }
    if ($level -ne 'INFO') {
        if ($problems.Count -lt 60) { $problems.Add("$stampOf $level " + (Hide-Paths $body)) }
        continue
    }
    foreach ($w in $wanted) {
        if ($body -like "*$w*") {
            if ($kept.Count -lt 40) { $kept.Add("$stampOf " + (Hide-Paths $body)) }
            break
        }
    }
}

Add-Head 'WHAT THE CARD AND OUR OWN SIZING TURNED OUT TO BE'
if ($kept.Count -eq 0) {
    Add-Line '(nothing of the kind in the log: either it never got that far, or these lines moved)'
} else {
    foreach ($k in $kept) { Add-Line "  $k" }
}

Add-Head 'FRAMES'
if ($msPer.Count -eq 0) {
    Add-Line 'No frame line at all. The run did not reach the world, or it ended first.'
} else {
    Add-Line "blocks counted: $($msPer.Count) (the layer writes one every 5 s)"
    Add-Line "frame time    : median $([math]::Round((Get-Median $msPer.ToArray()), 1)) ms, p90 $([math]::Round((Get-Pct $msPer.ToArray() 0.9), 1)) ms, best $([math]::Round(($msPer | Measure-Object -Minimum).Minimum, 1)), worst $([math]::Round(($msPer | Measure-Object -Maximum).Maximum, 1))"
    Add-Line "              : that is a median of $([math]::Round(1000 / (Get-Median $msPer.ToArray()), 1)) frames a second"
    Add-Line '              : p90 here is the 90th of the 5 s blocks, lower block when between two'
    if ($prepMs.Count -gt 0) {
        $p = Get-Median $prepMs.ToArray()
        $f = Get-Median $msPer.ToArray()
        $share = 0
        if ($f -gt 0) { $share = [math]::Round(100 * $p / $f) }
        Add-Line "preparing     : median $([math]::Round($p, 1)) ms of the frame ($share %) - our own work getting the frame ready"
        Add-Line '              : on the PC all this was measured on, this is what sets the frame'
    }
    if ($backMs.Count -gt 0) {
        Add-Line "copying back  : median $([math]::Round((Get-Median $backMs.ToArray()), 1)) ms - results fetched from the card"
    }
    if ($draws.Count -gt 0) {
        Add-Line "draws a frame : median $([math]::Round((Get-Median $draws.ToArray()), 0)) (how much scene was on screen; two runs only compare at similar draws)"
    }
}

Add-Head 'WHAT IT COST THIS PC'
if ($FromLog) {
    Add-Line 'not sampled: this was a log read back, not a run watched as it happened.'
}
if (-not $FromLog) {
Add-Line "samples       : $samples, one every 2 s"
Add-Line "committed     : peak $peakCommitMB MB by the process"
Add-Line "in memory     : peak $peakWorkingMB MB by the process"
}
if (-not $FromLog -and $minFreeCommitMB -ne [int]::MaxValue) {
    Add-Line "commit left   : as little as $minFreeCommitMB MB free of the whole PC's limit"
    if ($minFreeCommitMB -lt 2048) {
        Add-Line '  ! It came within 2 GB of the limit. Raise the page file before reading anything'
        Add-Line '    into these numbers: this PC was close to the crash the checks warn about.'
    }
}

Add-Head 'WARNINGS AND ERRORS THE LAYER RAISED'
if ($problems.Count -eq 0) {
    Add-Line 'none'
} else {
    Add-Line "$($problems.Count) of them (paths, if any had slipped in, replaced by <path>):"
    foreach ($p in $problems) { Add-Line "  $p" }
}

Add-Head 'SUMMARY LINE'
$sumMs = 0; $sumP90 = 0; $sumPrep = 0; $sumBack = 0; $sumDraws = 0
if ($msPer.Count -gt 0) {
    $sumMs = [math]::Round((Get-Median $msPer.ToArray()), 1)
    $sumP90 = [math]::Round((Get-Pct $msPer.ToArray() 0.9), 1)
}
if ($prepMs.Count -gt 0) { $sumPrep = [math]::Round((Get-Median $prepMs.ToArray()), 1) }
if ($backMs.Count -gt 0) { $sumBack = [math]::Round((Get-Median $backMs.ToArray()), 1) }
if ($draws.Count -gt 0) { $sumDraws = [math]::Round((Get-Median $draws.ToArray()), 0) }
# Nothing sampled is written as -1, never as the sentinel it is held in.
$sumLeft = -1
if (-not $FromLog -and $minFreeCommitMB -ne [int]::MaxValue) { $sumLeft = $minFreeCommitMB }
$sumFrom = 'run'
if ($FromLog) { $sumFrom = 'log' }
Add-Line "VERIFY from=$sumFrom build=$Build blocks=$($msPer.Count) ms_median=$sumMs ms_p90=$sumP90 prep_ms=$sumPrep back_ms=$sumBack draws=$sumDraws commit_peak_mb=$peakCommitMB ws_peak_mb=$peakWorkingMB commit_left_mb=$sumLeft warnings=$($problems.Count)"

$path = Join-Path $Out "verify-$stamp.txt"
$lines -join "`r`n" | Out-File -FilePath $path -Encoding utf8
Write-Host ''
Write-Host '  ----------------------------------------------------------------------'
Write-Host "  The summary is: $path"
Write-Host '  That one file is what to pass on. Open it and read it first.'
Write-Host ''
if (-not $FromLog) {
    Write-Host "  Also on this PC, and NOT to be passed on as it is: run-$stamp.log"
    Write-Host '  (the layer''s full log). It stays here; a later step makes a thinned,'
    Write-Host '  checked excerpt of it if one is ever needed.'
    Write-Host ''
}
Write-Host '  Nothing has been sent anywhere: there is no network code in this kit.'
Write-Host '  ----------------------------------------------------------------------'
Write-Host ''
