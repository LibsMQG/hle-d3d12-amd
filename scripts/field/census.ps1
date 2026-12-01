<#
  census.ps1 - stage 0 of the field kit for the D3D12 layer (AMD cards).

  ============================================================================
  WHAT THIS SCRIPT IS
  ============================================================================
  It writes down what this PC is made of, so that a performance measurement
  taken on it can be read later. It reads hardware and Windows settings only.
  It does NOT start the title, it does NOT install anything, it does NOT need
  administrator rights, and it changes nothing on this PC.

  ============================================================================
  WHAT IT READS  (all of it is printed on screen and saved in one text file)
  ============================================================================
    * graphics card   : model, PCI vendor/device/revision/subsystem ids,
                        memory size, driver version and date
    * processor       : model, cores, logical processors, clock, cache sizes,
                        how many last-level caches and how many processors
                        share each one, whether there are two kinds of core
    * memory          : total, free, module count, module sizes, module speed
                        and the speed they actually run at, how many channels
    * commit          : the commit limit (RAM + page file), what is left, the
                        page file's size and whether Windows manages it
    * Windows         : edition name, build number, GPU scheduling (HAGS),
                        virtualization-based security, power plan, whether
                        this account may lock pages in memory

  ============================================================================
  WHAT IT NEVER READS  (by design, and it is worth checking: see below)
  ============================================================================
    * no user name, no PC name, no domain, no e-mail, no account of any kind
    * no file paths (not even shortened ones) and no folder contents
    * no serial numbers of anything: card, disk, motherboard, memory modules,
      SMBIOS/UUID, MachineGuid, monitor. Every query below names the fields it
      wants one by one - there is no "give me everything" anywhere in here
    * no MAC address, no IP address, no network name, no Wi-Fi name
    * no list of running programs, no list of installed programs
    * no title, game, console or save-game name
    * no time zone and no language settings
    * no memory dump of anything

  ============================================================================
  WHERE THE RESULT GOES
  ============================================================================
  Into one text file next to this script (or into -Out). NOTHING LEAVES THIS
  PC BY ITSELF: this script has no network code in it at all. The file is
  plain text - open it, read it, and only then decide whether to send it.

  It asks for permission before it reads anything, once for the whole kit: the
  question and the full list of what the kit collects are in consent.ps1, and
  the answer is kept in consent-given.txt next to these scripts (delete that
  file to take the permission back).

  You are encouraged to read this script before running it. Every query is in
  plain sight.

  ----------------------------------------------------------------------------
  Usage:   powershell -ExecutionPolicy Bypass -File census.ps1
           powershell -ExecutionPolicy Bypass -File census.ps1 -Out C:\somewhere
  ----------------------------------------------------------------------------
#>

#Requires -Version 5.1
[CmdletBinding()]
param(
    # NOT $PSScriptRoot as a default: PowerShell 5.1 leaves it empty when it
    # binds parameter defaults (it is fine in the body), and the file then
    # could not be written. It is resolved below instead.
    [string]$Out = '',
    # Print to screen only, write no file.
    [switch]$NoFile,
    # "I have read the list below and agree to it." Use this when you are the
    # person who read it; without it the script asks, and the answer must be
    # yes or it collects nothing at all.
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
# A value we could not read is said to be unread, never guessed.
function Or-Unread($value, [string]$unit = '') {
    if ($null -eq $value -or "$value" -eq '') { return '(not read)' }
    if ($unit) { return "$value $unit" }
    return "$value"
}

# ===========================================================================
# Asking first. Nothing above this point has read anything about this PC, and
# nothing below it runs unless the answer is yes. The question itself, and the
# list of what the whole kit collects, live in consent.ps1: it is asked once
# and the answer covers the later steps too.
# ===========================================================================
$gate = Join-Path $PSScriptRoot 'consent.ps1'
if (-not (Test-Path $gate)) {
    Write-Host ''
    Write-Host "  consent.ps1 is missing from $PSScriptRoot. It holds the question this script"
    Write-Host '  must ask before reading anything, so nothing is read. Put the whole kit in one'
    Write-Host '  folder and start again.'
    Write-Host ''
    exit 1
}
. $gate
$consent = Confirm-FieldConsent -Dir $PSScriptRoot -Yes:$Yes

Add-Line "Field census, stage 0. Taken at $([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')) (UTC)."
Add-Line "Permission: $consent."
Add-Line 'Hardware and Windows settings only. No user name, PC name, path, serial number,'
Add-Line 'network address, program list, language, or game name is read or written by the script.'

# ===========================================================================
# Graphics card
# ===========================================================================
Add-Head 'GRAPHICS CARD'
$gpuRows = @()
try {
    $gpus = Get-CimInstance -ClassName Win32_VideoController -ErrorAction Stop |
        Select-Object -Property Name, DriverVersion, DriverDate, AdapterCompatibility, VideoProcessor, PNPDeviceID
} catch { $gpus = @() }

if (-not $gpus) { Add-Line 'card: (not read)' }
foreach ($g in $gpus) {
    # Of the device path we keep only the PCI ids. The tail of PNPDeviceID is
    # this machine's own instance path, so it is cut off here and never shown.
    $ids = '(not read)'
    $m = [regex]::Match("$($g.PNPDeviceID)", 'VEN_([0-9A-Fa-f]{4})&DEV_([0-9A-Fa-f]{4})(?:&SUBSYS_([0-9A-Fa-f]{8}))?(?:&REV_([0-9A-Fa-f]{2}))?')
    if ($m.Success) {
        $ids = "vendor $($m.Groups[1].Value), device $($m.Groups[2].Value)"
        if ($m.Groups[3].Success) { $ids += ", subsystem $($m.Groups[3].Value)" }
        if ($m.Groups[4].Success) { $ids += ", revision $($m.Groups[4].Value)" }
    }
    # Card memory: AdapterRAM tops out at 4 GB, so the driver's own value is
    # read from the display-class key instead (size only, nothing else).
    $vramBytes = $null
    # (Some subkeys of this class refuse to be listed; that must not stop the
    # scan, so errors are ignored one key at a time.)
    $class = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
    foreach ($k in (Get-ChildItem $class -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -match '^\d{4}$' })) {
        $p = Get-ItemProperty $k.PSPath -ErrorAction SilentlyContinue
        if ($p -and $p.DriverDesc -and $p.DriverDesc -eq $g.Name -and $p.'HardwareInformation.qwMemorySize') {
            $vramBytes = [uint64]$p.'HardwareInformation.qwMemorySize'
        }
    }
    $vram = '(not read)'
    if ($vramBytes) { $vram = "$([math]::Round($vramBytes / 1GB, 1)) GB" }

    $date = '(not read)'
    if ($g.DriverDate) { $date = (Get-Date $g.DriverDate -Format 'yyyy-MM-dd') }

    Add-Line "card          : $(Or-Unread $g.Name)"
    Add-Line "  memory      : $vram"
    Add-Line "  pci ids     : $ids"
    Add-Line "  driver      : $(Or-Unread $g.DriverVersion) of $date, by $(Or-Unread $g.AdapterCompatibility)"
    $gpuRows += [pscustomobject]@{ Name = $g.Name; VramGB = $(if ($vramBytes) { [math]::Round($vramBytes / 1GB, 1) } else { 0 }) }
}
Add-Line '  (resizable BAR, the real memory budget and the card generation are read by the'
Add-Line '   layer itself at stage 1: Windows does not report them here.)'

# ===========================================================================
# Processor
# ===========================================================================
Add-Head 'PROCESSOR'
try {
    $cpu = Get-CimInstance -ClassName Win32_Processor -ErrorAction Stop |
        Select-Object -Property Name, NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed, L2CacheSize, L3CacheSize
} catch { $cpu = $null }
$logical = [Environment]::ProcessorCount
if ($cpu) {
    $cpu1 = @($cpu)[0]
    Add-Line "processor     : $(Or-Unread "$($cpu1.Name)".Trim())"
    Add-Line "  sockets     : $(@($cpu).Count)"
    Add-Line "  cores       : $(Or-Unread $cpu1.NumberOfCores) physical, $logical logical"
    Add-Line "  clock       : $(Or-Unread $cpu1.MaxClockSpeed 'MHz') (as reported)"
    Add-Line "  cache       : L2 $(Or-Unread $cpu1.L2CacheSize 'KB'), L3 $(Or-Unread $cpu1.L3CacheSize 'KB') (per socket, as reported)"
} else {
    Add-Line "processor     : (not read); $logical logical processors"
}

# How many last-level caches there are and how many processors share each one.
# This is what decides whether HLE_CCD can do anything on this PC, and
# Windows only tells it through GetLogicalProcessorInformationEx.
$llcCount = 0; $llcShare = @(); $llcSizeMB = 0; $effClasses = @()
try {
    if (-not ('Hle.Native' -as [type])) {
        Add-Type -Namespace Hle -Name Native -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("kernel32.dll", SetLastError = true)]
public static extern bool GetLogicalProcessorInformationEx(int RelationshipType, System.IntPtr Buffer, ref int ReturnedLength);
'@ -ErrorAction Stop
    }
    $len = 0
    [void][Hle.Native]::GetLogicalProcessorInformationEx(0xffff, [IntPtr]::Zero, [ref]$len)
    if ($len -gt 0) {
        $buf = [System.Runtime.InteropServices.Marshal]::AllocHGlobal($len)
        try {
            if ([Hle.Native]::GetLogicalProcessorInformationEx(0xffff, $buf, [ref]$len)) {
                $bytes = New-Object byte[] $len
                [System.Runtime.InteropServices.Marshal]::Copy($buf, $bytes, 0, $len)
                # Record layout (x64): Relationship at 0, Size at 4, union at 8.
                #   RelationProcessorCore = 0: EfficiencyClass at 9.
                #   RelationCache         = 2: Level at 8, CacheSize at 12, mask at 40.
                $off = 0
                $caches = @{}
                while ($off + 8 -le $len) {
                    $rel = [BitConverter]::ToUInt32($bytes, $off)
                    $size = [BitConverter]::ToUInt32($bytes, $off + 4)
                    if ($size -le 0) { break }
                    if ($rel -eq 0) {
                        $effClasses += $bytes[$off + 9]
                    } elseif ($rel -eq 2) {
                        $level = $bytes[$off + 8]
                        $cacheSize = [BitConverter]::ToUInt32($bytes, $off + 12)
                        $mask = [BitConverter]::ToUInt64($bytes, $off + 40)
                        if (-not $caches.ContainsKey($level)) { $caches[$level] = @() }
                        $n = 0; $mm = $mask
                        while ($mm -ne 0) { if ($mm -band 1) { $n++ }; $mm = $mm -shr 1 }
                        $caches[$level] += [pscustomobject]@{ Procs = $n; Bytes = $cacheSize }
                    }
                    $off += [int]$size
                }
                $top = ($caches.Keys | Sort-Object -Descending | Select-Object -First 1)
                if ($top) {
                    $llcCount = @($caches[$top]).Count
                    $llcShare = @($caches[$top] | ForEach-Object { $_.Procs }) | Sort-Object -Unique
                    $llcSizeMB = [math]::Round((@($caches[$top])[0].Bytes) / 1MB, 1)
                    Add-Line "  last-level  : L$top, $llcCount of them, $llcSizeMB MB each, shared by $($llcShare -join '/') logical processors"
                }
            }
        } finally { [System.Runtime.InteropServices.Marshal]::FreeHGlobal($buf) }
    }
} catch {
    Add-Line '  last-level  : (not read)'
}
$kinds = (@($effClasses) | Sort-Object -Unique).Count
if ($kinds -gt 1) {
    Add-Line "  core kinds  : $kinds (two kinds of core, as on Intel hybrid parts)"
} elseif ($kinds -eq 1) {
    Add-Line '  core kinds  : 1 (all cores alike)'
}

# ===========================================================================
# Memory
# ===========================================================================
Add-Head 'MEMORY'
try {
    $os = Get-CimInstance -ClassName Win32_OperatingSystem -ErrorAction Stop |
        Select-Object -Property Caption, BuildNumber, Version, TotalVisibleMemorySize, FreePhysicalMemory, TotalVirtualMemorySize, FreeVirtualMemory
} catch { $os = $null }
try {
    $cs = Get-CimInstance -ClassName Win32_ComputerSystem -ErrorAction Stop |
        Select-Object -Property TotalPhysicalMemory, AutomaticManagedPagefile, HypervisorPresent
} catch { $cs = $null }

$ramGB = 0
if ($cs -and $cs.TotalPhysicalMemory) { $ramGB = [math]::Round($cs.TotalPhysicalMemory / 1GB, 1) }
Add-Line "installed     : $(Or-Unread $ramGB 'GB')"
if ($os) {
    Add-Line "  free now    : $([math]::Round($os.FreePhysicalMemory / 1MB, 1)) GB of $([math]::Round($os.TotalVisibleMemorySize / 1MB, 1)) GB usable"
}
# Modules: only size, speed and bank are asked for. SerialNumber, PartNumber
# and Manufacturer are deliberately not in this list.
try {
    $dimms = Get-CimInstance -ClassName Win32_PhysicalMemory -ErrorAction Stop |
        Select-Object -Property Capacity, Speed, ConfiguredClockSpeed, BankLabel
    $sizes = @($dimms | ForEach-Object { [math]::Round($_.Capacity / 1GB, 0) })
    $rated = @($dimms | ForEach-Object { $_.Speed }) | Sort-Object -Unique
    $actual = @($dimms | ForEach-Object { $_.ConfiguredClockSpeed }) | Sort-Object -Unique
    $banks = @($dimms | ForEach-Object { $_.BankLabel }) | Sort-Object -Unique
    Add-Line "  modules     : $(@($dimms).Count) of $($sizes -join '/') GB"
    Add-Line "  speed       : rated $($rated -join '/') MT/s, running at $($actual -join '/') MT/s"
    Add-Line "  banks       : $(@($banks).Count) (a hint at the channels in use)"
    if (@($actual)[0] -and @($rated)[0] -and @($actual)[0] -lt @($rated)[0]) {
        Add-Line '  note        : the modules run below their rating (XMP/EXPO is probably off).'
    }
} catch {
    Add-Line '  modules     : (not read)'
}

# ===========================================================================
# Commit - the limit that stopped an earlier field PC
# ===========================================================================
Add-Head 'COMMIT LIMIT (RAM + PAGE FILE)'
Add-Line 'The layer and the title together commit about 35-40 GB while playing, with bursts.'
Add-Line 'On a PC whose commit limit was too low this showed up as crashes, not as slowness,'
Add-Line 'so this is the first thing to get right.'
$commitGB = 0; $commitFreeGB = 0
if ($os) {
    $commitGB = [math]::Round($os.TotalVirtualMemorySize / 1MB, 1)
    $commitFreeGB = [math]::Round($os.FreeVirtualMemory / 1MB, 1)
    Add-Line "commit limit  : $commitGB GB, $commitFreeGB GB of it still free"
}
if ($cs) {
    $managed = 'no'
    if ($cs.AutomaticManagedPagefile) { $managed = 'yes' }
    Add-Line "  managed     : page file managed by Windows: $managed"
}
# Page file: sizes only. The file's path is never read or printed.
try {
    $pf = Get-CimInstance -ClassName Win32_PageFileUsage -ErrorAction Stop | Select-Object -Property AllocatedBaseSize, CurrentUsage, PeakUsage
    if ($pf) {
        Add-Line "  page file   : $(@($pf).Count) file(s), $((@($pf) | Measure-Object AllocatedBaseSize -Sum).Sum) MB allocated now, peak use $((@($pf) | Measure-Object PeakUsage -Maximum).Maximum) MB"
    } else {
        Add-Line '  page file   : none in use'
    }
} catch { Add-Line '  page file   : (not read)' }
try {
    $pfs = Get-CimInstance -ClassName Win32_PageFileSetting -ErrorAction Stop | Select-Object -Property InitialSize, MaximumSize
    foreach ($s in @($pfs)) {
        $mx = "$($s.MaximumSize) MB"
        if ($s.MaximumSize -eq 0) { $mx = 'system managed' }
        Add-Line "  set to      : initial $($s.InitialSize) MB, most $mx"
    }
} catch { }

# ===========================================================================
# Windows and its settings
# ===========================================================================
Add-Head 'WINDOWS'
$ubr = ''
try { $ubr = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' -Name UBR -ErrorAction Stop).UBR } catch { }
if ($os) {
    $build = "$($os.BuildNumber)"
    if ($ubr) { $build += ".$ubr" }
    Add-Line "edition       : $(Or-Unread $os.Caption), build $build"
}
$hags = '(not read)'
try {
    $v = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' -Name HwSchMode -ErrorAction Stop).HwSchMode
    if ($v -eq 2) { $hags = 'on (2)' } elseif ($v -eq 1) { $hags = 'off (1)' } else { $hags = "$v" }
} catch { $hags = 'no value in the registry, so whatever this Windows and driver default to' }
Add-Line "  GPU sched.  : hardware-accelerated GPU scheduling $hags"
$vbs = '(not read)'
try {
    $dg = Get-CimInstance -Namespace 'root\Microsoft\Windows\DeviceGuard' -ClassName Win32_DeviceGuard -ErrorAction Stop |
        Select-Object -Property VirtualizationBasedSecurityStatus, SecurityServicesRunning
    $hvci = 'off'
    if (@($dg.SecurityServicesRunning) -contains 2) { $hvci = 'on' }
    $vbsOn = 'off'
    if ($dg.VirtualizationBasedSecurityStatus -eq 2) { $vbsOn = 'on' }
    $vbs = "virtualization-based security $vbsOn, memory integrity (HVCI) $hvci"
} catch { }
Add-Line "  security    : $vbs"
if ($cs) {
    $hv = 'no'
    if ($cs.HypervisorPresent) { $hv = 'yes' }
    Add-Line "  hypervisor  : present: $hv"
}
# The power plan is taken as its id and named from a fixed table, never from
# what Windows calls it: that name would be in this PC's own language.
$plan = '(not read)'
try {
    $pcOut = & powercfg.exe /getactivescheme 2>$null
    $gm = [regex]::Match("$pcOut", '[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}')
    if ($gm.Success) {
        $guid = $gm.Value.ToLowerInvariant()
        $known = @{
            '381b4222-f694-41f0-9685-ff5bb260df2e' = 'balanced'
            '8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c' = 'high performance'
            'a1841308-3541-4fab-bc81-f71556f20b4a' = 'power saver'
            'e9a42b02-d5df-448d-aa00-03f14749eb61' = 'ultimate performance'
        }
        if ($known.ContainsKey($guid)) { $plan = "$($known[$guid]) ($guid)" } else { $plan = "other ($guid)" }
    }
} catch { }
Add-Line "  power plan  : $plan"
# Only the one privilege is looked for, and only yes or no is kept. The rest
# of whoami's output is never stored or printed.
$lockPages = 'no'
try {
    $priv = & whoami.exe /priv 2>$null
    if ($priv -and ($priv | Select-String -SimpleMatch 'SeLockMemoryPrivilege' -Quiet)) { $lockPages = 'yes' }
} catch { $lockPages = '(not read)' }
Add-Line "  lock pages  : this account may lock pages in memory: $lockPages"

# ===========================================================================
# What this PC can tell us
# ===========================================================================
Add-Head 'WHAT THIS PC CAN SETTLE'
Add-Line 'Worked out from the numbers above, with no measurement yet. The case names are'
Add-Line 'the open questions in the project notes; stage 2 picks the runs from this list.'
Add-Line ''

$vramGB = 0
$amd = @($gpuRows | Where-Object { $_.Name -match 'AMD|Radeon' })
if ($amd) { $vramGB = (@($amd)[0]).VramGB }

$can = New-Object System.Collections.Generic.List[string]
$blockers = New-Object System.Collections.Generic.List[string]

if (-not $amd) {
    $blockers.Add('No AMD card found. This build is for AMD cards; nothing below applies.')
}
if ($commitGB -gt 0 -and $commitGB -lt 48) {
    $wantMB = 48 * 1024 - [int]($ramGB * 1024)
    if ($wantMB -lt 16384) { $wantMB = 16384 }
    $blockers.Add("Commit limit is $commitGB GB. The run will probably crash with 0x8007000E before it teaches us anything. Raise the page file to about $wantMB MB initial (and let its maximum be at least that), then run this script again.")
}
if ($ramGB -gt 0 -and $ramGB -lt 16) {
    $blockers.Add("$ramGB GB of RAM is below anything measured so far; expect it to be slow or to fail. Useful anyway, but as a report of what breaks, not as a timing.")
}

if ($ramGB -ge 56) { $can.Add('D1  - 64 GB of RAM: THE most useful PC we can get. It decides whether the title''s slow memory mappings come from a full RAM or from pages taken out of the working set. We cannot fake more RAM than we have.') }
if ($ramGB -ge 16 -and $ramGB -lt 32) { $can.Add('D5  - 16-31 GB of RAM: the memory kept in place (1536 MB on this PC) and the texture RAM caps have never been measured at this size.') }
if ($vramGB -gt 0 -and $vramGB -lt 17) { $can.Add("D6  - card of $vramGB GB: the windows the CPU maps stay in the PC's memory below a 17 GiB budget, and the card-buffer ceiling takes a branch we have never measured.") }
if ($vramGB -ge 17 -and $vramGB -lt 23) { $can.Add("D2  - card of $vramGB GB: just over the threshold where the windows move into card memory; the only other card near it was a 20 GB one.") }
if ($vramGB -ge 23) { $can.Add("D2  - card of $vramGB GB: the same class as the reference card, so the card-side settings are the measured ones. Still worth a run if the driver version differs from ours.") }
if ($llcCount -eq 1) { $can.Add('D3  - one last-level cache: HLE_CCD has nothing to move here, and that is exactly what we need confirmed (it is worth -14.8 % while driving on a two-complex CPU).') }
if ($llcCount -ge 2) { $can.Add("D3  - $llcCount last-level caches: HLE_CCD near against far can be measured; so far it is measured on one CPU only.") }
if ($llcSizeMB -ge 64) { $can.Add('D3  - a very large last-level cache (an X3D part): never measured.') }
if ($kinds -gt 1) { $can.Add('D3  - two kinds of core: the path that keeps our threads on the fast cores has never run on such a CPU.') }
if ($logical -gt 0 -and $logical -lt 24) { $can.Add("D4  - $logical logical processors: our helper-thread counts below 24 are scaled by a rule nobody has measured. This PC can check its own row of that rule.") }
if ($logical -ge 24) { $can.Add("D4  - $logical logical processors: same class as the reference PC, so the thread counts are the measured ones.") }
$can.Add('D9  - every PC helps here: two faults we have only ever seen on other people''s machines (an error below 4 GiB, and one crash address) are still unexplained, and this census is half of what is needed to correlate them.')
if ($lockPages -eq 'no') { $can.Add('(For reference: this account may not lock pages in memory, which is the normal case and is what our defaults assume.)') }

if ($blockers.Count -gt 0) {
    Add-Line 'FIRST, THINGS TO SORT OUT:'
    foreach ($b in $blockers) { Add-Line "  ! $b" }
    Add-Line ''
}
Add-Line 'QUESTIONS THIS PC CAN HELP WITH:'
foreach ($c in $can) { Add-Line "  - $c" }

# A single machine-readable line, so many of these files can be put in one
# table later. Same facts as above, nothing more.
Add-Head 'SUMMARY LINE'
$sum = 'SUMMARY'
if ($amd) { $sum += " gpu=""$((@($amd)[0]).Name)""" } else { $sum += ' gpu="none"' }
$hagsShort = 'unset'
if ($hags -like 'on*') { $hagsShort = 'on' } elseif ($hags -like 'off*') { $hagsShort = 'off' }
$sum += " vram_gb=$vramGB ram_gb=$ramGB commit_gb=$commitGB logical=$logical llc=$llcCount llc_mb=$llcSizeMB kinds=$kinds hags=$hagsShort"
if ($os) { $sum += " build=$($os.BuildNumber)" }
Add-Line $sum

# ===========================================================================
# The file
# ===========================================================================
Add-Line ''
Add-Line 'End of census. Everything above is what the file contains.'

if (-not $NoFile) {
    try {
        if (-not (Test-Path $Out)) { New-Item -ItemType Directory -Force $Out | Out-Null }
        $name = "census-$(Get-Date -Format 'yyyyMMdd-HHmmss').txt"
        $path = Join-Path $Out $name
        $lines -join "`r`n" | Out-File -FilePath $path -Encoding utf8
        Write-Host ''
        Write-Host '  ----------------------------------------------------------------------'
        Write-Host "  Written to: $path"
        Write-Host '  That one file is the whole result. Nothing has been sent anywhere:'
        Write-Host '  this script has no network code. Open it, read it, and only then'
        Write-Host '  decide whether to pass it on.'
        Write-Host '  ----------------------------------------------------------------------'
        Write-Host ''
    } catch {
        Write-Host ''
        Write-Host "  Could not write the file ($($_.Exception.Message)). The census above is complete;"
        Write-Host '  copy it from this window, or run again with -Out pointing somewhere writable.'
        Write-Host ''
    }
}

# Started by double-clicking or from a shortcut, the window would close on the
# last line and nobody would get to read any of this.
if (-not $Yes) {
    try {
        if ([Environment]::UserInteractive -and -not [Console]::IsInputRedirected) {
            Read-Host '  Press Enter to close' | Out-Null
        }
    } catch { }
}
