# The page file this project asks for (docs/requirements.md): what this PC has and, on request, setting it.
#   scripts\pagefile.ps1          says what the page file is, what is asked and why; changes nothing
#   scripts\pagefile.ps1 -Set     sets what is asked: it asks first, then Windows asks for administrator
#                                 rights (a page file is a setting of the whole PC). The larger file is
#                                 taken at once where Windows allows it (an increase), otherwise at the
#                                 next restart. Nothing else is changed.
#   -Yes     answers this script's own question in advance (Windows still asks for the rights)
#   -Brief   one line, only when there is something to say (play.ps1 uses it)
#   -InitialMB N -MaximumMB N   these sizes in place of the asked ones (the start window's Memory
#            tab sets what it recommends for this PC: estimated from its card, measured in its starts)
#   -Drive X:  that disk and these sizes exactly, as the user picked them in the start window (a size of
#            their own): set even when the page file is as asked already, and on that disk
# Asked (docs/requirements.md): with 20 GB of RAM or less, three times the RAM, initial and maximum
# (49152 MB with 16 GB); with 21-32 GB, 32 GB initial and three times the RAM, at most 88 GB, maximum;
# with more, nothing. The process commits 35-40 GB while it plays, with bursts of 7 GB in 40 s. A page
# file left to Windows grows by itself, but only once the commit reaches 90 % of the limit, and only up
# to three times the RAM and an eighth of its disk: a burst can outrun it.
param([switch]$Set, [switch]$Yes, [switch]$Brief, [switch]$Elevated,
    [ValidateRange(0, 1048576)][int]$InitialMB = 0, [ValidateRange(0, 1048576)][int]$MaximumMB = 0,
    [ValidatePattern('^([A-Za-z]:)?$')][string]$Drive = '')

# What is asked for `$ramMB` of RAM: initial and maximum MB (0, 0: nothing).
function Get-PageAsk([double]$ramMB) {
    $gb = [math]::Round($ramMB / 1024)
    if ($gb -le 20) { return @(($gb * 3 * 1024), ($gb * 3 * 1024)) }
    if ($gb -le 32) { return @(32768, ([math]::Min($gb * 3, 88) * 1024)) }
    return @(0, 0)
}

# The page files of this PC as Windows has them now.
function Get-PageState {
    $cs = Get-CimInstance Win32_ComputerSystem
    $os = Get-CimInstance Win32_OperatingSystem
    [pscustomobject]@{
        RamMB    = [double]($cs.TotalPhysicalMemory / 1MB)
        Auto     = [bool]$cs.AutomaticManagedPagefile
        Settings = @(Get-CimInstance Win32_PageFileSetting -ErrorAction SilentlyContinue | ForEach-Object {
                [pscustomobject]@{ Name = $_.Name; InitialMB = [double]$_.InitialSize; MaximumMB = [double]$_.MaximumSize } })
        Usage    = @(Get-CimInstance Win32_PageFileUsage -ErrorAction SilentlyContinue | ForEach-Object {
                [pscustomobject]@{ Name = $_.Name; AllocatedMB = [double]$_.AllocatedBaseSize } })
        Disks    = @(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' -ErrorAction SilentlyContinue | ForEach-Object {
                [pscustomobject]@{ Drive = $_.DeviceID; SizeMB = [double]($_.Size / 1MB); FreeMB = [double]($_.FreeSpace / 1MB) } })
        LimitMB  = [double]($os.TotalVirtualMemorySize / 1KB)
        System   = $env:SystemDrive
    }
}

# Each page file there is or will be: its drive, MB now, how far it can go (`Reach`, MB), whether
# Windows sizes it, and its set sizes.
function Get-PageFiles($state) {
    $names = @($state.Settings | ForEach-Object Name) + @($state.Usage | ForEach-Object Name)
    if ($names.Count -eq 0 -and $state.Auto) { $names = @("$($state.System)\pagefile.sys") }
    $drives = @($names | ForEach-Object { $_.Substring(0, 2).ToUpper() } | Where-Object { $_ -match '^[A-Z]:$' } | Select-Object -Unique)
    foreach ($d in $drives) {
        $setting = @($state.Settings | Where-Object { $_.Name.Substring(0, 2) -ieq $d }) | Select-Object -First 1
        $now = (@($state.Usage | Where-Object { $_.Name.Substring(0, 2) -ieq $d }) | Measure-Object AllocatedMB -Sum).Sum
        if (-not $now) { $now = 0 }
        $disk = @($state.Disks | Where-Object { $_.Drive -ieq $d }) | Select-Object -First 1
        $room = $(if ($disk) { $now + $disk.FreeMB } else { $now })
        $managed = $state.Auto -or ($setting -and $setting.MaximumMB -eq 0)
        if ($managed) {
            # Windows' own rule: three times the RAM or 4 GB, no more than an eighth of the disk.
            $cap = [math]::Max(3 * $state.RamMB, 4096)
            if ($disk) { $cap = [math]::Min($cap, $disk.SizeMB / 8) }
            $reach = [math]::Min($cap, $room)
            $initial = $now; $maximum = 0
        } elseif ($setting) {
            $reach = [math]::Min($setting.MaximumMB, $room)
            $initial = $setting.InitialMB; $maximum = $setting.MaximumMB
        } else {
            # A file still there whose setting is gone: it goes at the next restart.
            $reach = 0; $initial = 0; $maximum = 0
        }
        [pscustomobject]@{ Drive = $d; NowMB = $now; ReachMB = $reach; Managed = $managed; InitialMB = $initial; MaximumMB = $maximum; DiskMB = $(if ($disk) { $disk.SizeMB } else { 0 }) }
    }
}

# How this PC stands: 'none' (nothing asked), 'ok', 'grows' (it can reach what is asked, but only by
# growing on the way: a burst can outrun it), 'short' (it cannot reach it, or there is none). $ask:
# initial and maximum MB asked, the rule's for the RAM if not given.
function Get-PageVerdict($state, $ask = $null) {
    if (-not $ask) { $ask = Get-PageAsk $state.RamMB }
    if ($ask[1] -eq 0) { return 'none' }
    $files = @(Get-PageFiles $state)
    if ($files.Count -eq 0) { return 'short' }
    $reach = ($files | Measure-Object ReachMB -Sum).Sum
    # Short only when it cannot reach the size asked (the initial one); the maximum asked is room
    # to grow beyond it.
    if ($reach -lt $ask[0]) { return 'short' }
    if (@($files | Where-Object Managed).Count -gt 0) { return 'grows' }
    if (($files | Measure-Object InitialMB -Sum).Sum -lt 0.9 * $ask[0]) { return 'grows' }
    return 'ok'
}

# One sentence for the page files: drive, MB now, how they are sized.
function Format-PageFiles($files) {
    if (@($files).Count -eq 0) { return 'none' }
    (@($files) | ForEach-Object {
            if ($_.Managed) { "$($_.Drive) $([math]::Round($_.NowMB)) MB, sized by Windows (it can grow to $([math]::Round($_.ReachMB)) MB)" }
            else { "$($_.Drive) $([math]::Round($_.InitialMB))-$([math]::Round($_.MaximumMB)) MB" }
        }) -join '; '
}

# The drive to put the asked page file on: one that has a page file and room, else the one with most room.
function Select-PageDrive($state, [double]$initialMB) {
    $files = @(Get-PageFiles $state)
    $fit = @($state.Disks | Where-Object {
            $disk = $_
            $now = (@($files | Where-Object { $_.Drive -ieq $disk.Drive }) | Measure-Object NowMB -Sum).Sum
            if (-not $now) { $now = 0 }
            $disk.FreeMB + $now -ge $initialMB + 2048
        })
    $has = @($fit | Where-Object { $d = $_.Drive; @($files | Where-Object { $_.Drive -ieq $d }).Count -gt 0 })
    if ($has.Count -gt 0) { return ($has | Sort-Object FreeMB -Descending | Select-Object -First 1).Drive }
    if ($fit.Count -gt 0) { return ($fit | Sort-Object FreeMB -Descending | Select-Object -First 1).Drive }
    return $null
}

# The page files Windows sizes by itself now on drives other than `$drive`: when -Set turns that off,
# each gets a setting of its own of size 0, 0 ("system managed size"), so it stays as it is instead of
# going at the next restart. With Windows sizing them, the one in use is usually on the system drive;
# if none is listed in use there, the system drive's is kept all the same.
function Get-OtherManagedFiles($state, [string]$drive) {
    if (-not $state.Auto) { return @() }
    $names = @($state.Usage | ForEach-Object Name | Where-Object { $_ -and $_.Substring(0, 2) -ine $drive })
    if ($names.Count -eq 0 -and $state.System -and $state.System -ine $drive) { $names = @("$($state.System)\pagefile.sys") }
    return @($names | Select-Object -Unique)
}

# (Dot-sourced: the functions only, for tests.)
if ($MyInvocation.InvocationName -eq '.') { return }

$state = Get-PageState
$ask = Get-PageAsk $state.RamMB
# The sizes given (the start window's), in place of the rule's.
$given = $InitialMB -gt 0
if ($given) { $ask = @($InitialMB, [math]::Max($InitialMB, $MaximumMB)) }
$ramGB = [math]::Round($state.RamMB / 1024)
$files = @(Get-PageFiles $state)
$verdict = Get-PageVerdict $state $ask
$have = Format-PageFiles $files
$askText = $(if ($ask[0] -eq $ask[1]) { "$($ask[0]) MB, initial and maximum" } else { "$($ask[0]) MB initial, $($ask[1]) MB maximum" })

if ($Brief) {
    switch ($verdict) {
        'grows' {
            Write-Host "page file: $have; with $ramGB GB of RAM $askText is asked from the start, as a run's bursts can outrun its growth (0x8007000E): scripts\pagefile.ps1 -Set sets it (it asks first; administrator)"
        }
        'short' {
            Write-Host "page file: $have; with $ramGB GB of RAM the run can end with 0x8007000E: $askText is asked. scripts\pagefile.ps1 -Set sets it (it asks first; administrator), or see docs/requirements.md" -ForegroundColor Yellow
        }
    }
    exit 0
}

if (-not $Set) {
    Write-Host "RAM            : $ramGB GB"
    Write-Host "commit limit   : $([math]::Round($state.LimitMB)) MB now (RAM and page files)"
    Write-Host "page files     : $have$(if ($state.Auto) { ' (all managed by Windows)' })"
    if ($verdict -eq 'none') {
        Write-Host "asked          : nothing with more than 32 GB of RAM"
        exit 0
    }
    Write-Host "asked          : $askText ($(if ($given) { "the start window's recommendation for this PC" } else { 'docs/requirements.md' })): the process commits 35-44 GB while it plays, with bursts"
    switch ($verdict) {
        'ok' { Write-Host 'as asked       : yes' -ForegroundColor Green }
        'grows' {
            Write-Host 'as asked       : it can get there by growing, but Windows grows it only from 90 % of the' -ForegroundColor Yellow
            Write-Host '                 commit limit on, and a burst can outrun that. scripts\pagefile.ps1 -Set sets it.' -ForegroundColor Yellow
        }
        'short' { Write-Host 'as asked       : no, it cannot get there. scripts\pagefile.ps1 -Set sets it.' -ForegroundColor Yellow }
    }
    exit 0
}

# -Set
# A size of the user's own on a disk they picked (-Drive with the sizes): set as given.
$own = $given -and $Drive
if (-not $own -and $verdict -eq 'none') { Write-Host "Nothing is asked with $ramGB GB of RAM: nothing changed."; exit 0 }
if (-not $own -and $verdict -eq 'ok') { Write-Host "The page file is as asked already ($have): nothing changed."; exit 0 }
if ($own) {
    $drive = $Drive.ToUpper()
    $disk = @($state.Disks | Where-Object { $_.Drive -ieq $drive }) | Select-Object -First 1
    $nowThere = (@($files | Where-Object { $_.Drive -ieq $drive }) | Measure-Object NowMB -Sum).Sum
    if (-not $nowThere) { $nowThere = 0 }
    if (-not $disk) { Write-Host "$drive is not a fixed disk of this PC: nothing changed." -ForegroundColor Yellow; exit 3 }
    if ($disk.FreeMB + $nowThere -lt $ask[0] + 2048) {
        Write-Host "$drive has $([math]::Round(($disk.FreeMB + $nowThere) / 1024)) GB for it, $([math]::Ceiling(($ask[0] + 2048) / 1024)) GB are needed: nothing changed." -ForegroundColor Yellow
        exit 3
    }
} else {
    $drive = Select-PageDrive $state $ask[0]
}
if (-not $drive) {
    Write-Host "No disk has $($ask[0] + 2048) MB free for it: nothing changed. Free some room, then run this again." -ForegroundColor Yellow
    exit 3
}
$path = "$drive\pagefile.sys"
$admin = (New-Object Security.Principal.WindowsPrincipal ([Security.Principal.WindowsIdentity]::GetCurrent())).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $Elevated) {
    Write-Host "Now: $have; commit limit $([math]::Round($state.LimitMB)) MB."
    Write-Host "This sets the page file $path to $askText$(if ($state.Auto) { ', and turns off Windows sizing it by itself' })."
    $others = @(Get-OtherManagedFiles $state $drive)
    if ($others.Count -gt 0) { Write-Host "Windows keeps sizing the page file on $(($others | ForEach-Object { $_.Substring(0, 2) }) -join ', ') as it does now." }
    Write-Host 'Other page files stay as they are. Windows asks for administrator rights next; the larger file is'
    Write-Host 'taken at once where Windows allows it, otherwise at the next restart. To undo it: System > About >'
    Write-Host 'Advanced system settings > Performance > Settings > Advanced > Virtual memory.'
    if (-not $Yes) {
        # (A window that cannot ask answers no.)
        $answer = ''
        try { $answer = Read-Host 'Set it? [y/N]' } catch { $answer = '' }
        if ($answer -notmatch '^\s*(y|yes|s|si)\s*$') { Write-Host 'Nothing changed.'; exit 0 }
    }
}
if (-not $admin) {
    if ($Elevated) { Write-Host 'Still without administrator rights: nothing changed.' -ForegroundColor Yellow; exit 4 }
    $before = $state.LimitMB
    try {
        $more = $(if ($given) { @('-InitialMB', "$($ask[0])", '-MaximumMB', "$($ask[1])") } else { @() })
        if ($own) { $more += @('-Drive', $drive) }
        $p = Start-Process powershell -Verb RunAs -Wait -PassThru -ArgumentList (@('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Set', '-Yes', '-Elevated') + $more)
    } catch {
        Write-Host 'Windows did not give administrator rights: nothing changed.' -ForegroundColor Yellow
        exit 4
    }
    $after = Get-PageState
    Write-Host "Page files now: $(Format-PageFiles @(Get-PageFiles $after)); commit limit $([math]::Round($before)) -> $([math]::Round($after.LimitMB)) MB."
    if ($p.ExitCode -eq 0 -and $after.LimitMB -gt $before + 1024) { Write-Host 'Taken at once: no restart needed.' -ForegroundColor Green }
    elseif ($p.ExitCode -eq 0) { Write-Host 'Set: Windows takes it at the next restart.' -ForegroundColor Yellow }
    else { Write-Host "It did not go through (exit $($p.ExitCode)); see the lines of the window that asked for the rights." -ForegroundColor Yellow }
    exit $p.ExitCode
}

# With administrator rights: the setting, then the file itself where Windows allows it now.
try {
    if ($state.Auto) {
        $others = @(Get-OtherManagedFiles $state $drive)
        Get-CimInstance Win32_ComputerSystem | Set-CimInstance -Property @{ AutomaticManagedPagefile = $false } -ErrorAction Stop
        # The page files Windows was sizing on other drives stay so (size 0, 0: system managed).
        foreach ($other in $others) {
            if (-not @(Get-CimInstance Win32_PageFileSetting -ErrorAction SilentlyContinue | Where-Object { $_.Name -ieq $other })) {
                New-CimInstance -ClassName Win32_PageFileSetting -Property @{ Name = $other; InitialSize = [uint32]0; MaximumSize = [uint32]0 } -ErrorAction Stop | Out-Null
            }
        }
    }
    $setting = @(Get-CimInstance Win32_PageFileSetting -ErrorAction SilentlyContinue | Where-Object { $_.Name -ieq $path }) | Select-Object -First 1
    if (-not $setting) { $setting = New-CimInstance -ClassName Win32_PageFileSetting -Property @{ Name = $path } -ErrorAction Stop }
    $setting | Set-CimInstance -Property @{ InitialSize = [uint32]$ask[0]; MaximumSize = [uint32]$ask[1] } -ErrorAction Stop
} catch {
    Write-Host "The setting did not go through: $($_.Exception.Message)" -ForegroundColor Red
    Start-Sleep -Seconds 8
    exit 5
}
Write-Host "Set: $path, $askText."
# The file itself, now: the call Windows makes at start for each page file, which on a running
# system makes a new one or makes an existing one larger (a smaller one waits for a restart).
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class HlePageFile {
    [StructLayout(LayoutKind.Sequential)]
    struct UnicodeString { public ushort Length; public ushort MaximumLength; public IntPtr Buffer; }
    [DllImport("ntdll.dll")]
    static extern int RtlAdjustPrivilege(int privilege, [MarshalAs(UnmanagedType.U1)] bool enable,
        [MarshalAs(UnmanagedType.U1)] bool currentThread, [MarshalAs(UnmanagedType.U1)] out bool wasEnabled);
    [DllImport("ntdll.dll")]
    static extern int NtCreatePagingFile(ref UnicodeString name, ref long minimum, ref long maximum, uint priority);
    public static int Grow(string path, long minimum, long maximum) {
        bool was;
        int status = RtlAdjustPrivilege(15, true, false, out was); // SeCreatePagefilePrivilege
        if (status != 0) return status;
        string nt = @"\??\" + path;
        IntPtr buffer = Marshal.StringToHGlobalUni(nt);
        try {
            UnicodeString name = new UnicodeString();
            name.Length = (ushort)(nt.Length * 2);
            name.MaximumLength = (ushort)(nt.Length * 2 + 2);
            name.Buffer = buffer;
            return NtCreatePagingFile(ref name, ref minimum, ref maximum, 0);
        } finally {
            Marshal.FreeHGlobal(buffer);
        }
    }
}
'@
$status = [HlePageFile]::Grow($path, [long]$ask[0] * 1MB, [long]$ask[1] * 1MB)
if ($status -eq 0) { Write-Host 'The file is made larger now.' }
else { Write-Host ('Windows takes it at the next restart (the file now: status 0x{0:X8}).' -f $status) }
Start-Sleep -Seconds 4
exit 0
