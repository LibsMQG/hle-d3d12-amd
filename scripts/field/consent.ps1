<#
  consent.ps1 - the field kit asks once, here.

  Dot-sourced by every stage of the kit (census.ps1, verify.ps1, ...):

      . "$PSScriptRoot\consent.ps1"
      $consent = Confirm-FieldConsent -Dir $PSScriptRoot -Yes:$Yes

  It is asked ONCE and covers the whole kit. The answer is written to
  consent-given.txt next to these scripts, and the later stages read it
  instead of asking again. If the declaration below ever grows - if the kit
  starts collecting something it did not collect before - its version number
  goes up and the question is asked again, because the old answer was given
  to the old list.

  Returns a line describing the permission, for the stage to put in its
  output. Calls exit 0 if permission is not given: a no means nothing is
  read and nothing is written.

  WHEN HANDING THE KIT TO SOMEONE: consent-given.txt must NOT be in the
  folder you give them. It is one person's answer on one PC; shipped along, it
  would answer for them and they would never be asked. Delete it before
  copying the kit.
#>

#Requires -Version 5.1

# Up by one whenever the list below gains an item.
$script:FieldDeclarationVersion = 1
$script:FieldConsentFile = 'consent-given.txt'

function Get-FieldDeclaration {
    @'
  ========================================================================
   MAY THIS PC BE MEASURED?  (asked once, for the whole kit)
  ========================================================================

  This is the only time you will be asked. Nothing has been read yet, and
  nothing will be unless you say yes. The answer is written down next to
  these scripts so the later steps do not pester you again.

  WHAT THE KIT COLLECTS, AND WHAT FOR

   A. WHAT THIS PC IS MADE OF  (read in seconds, no game involved)
      The graphics card: model, PCI ids, memory size, driver version and date.
      The processor: model, cores, logical processors, clock, cache sizes, how
      many last-level caches and how many processors share each one, whether
      there are two kinds of core.
      Memory: total, free, how many modules, their size, their rated speed and
      the speed they actually run at, how many banks.
      The commit limit (memory plus page file), how much is free, and the page
      file's size - not its path.
      Windows: edition name, build number, GPU scheduling, virtualization-based
      security, the active power plan's id, whether this account may lock pages
      in memory.
      Why: every setting the layer picks by itself - how many helper threads,
      how much memory it keeps in place, how big its card buffers are - is
      picked from these numbers, and the rules have only ever been checked on
      one PC. And on one other PC a low commit limit caused crashes, so that
      one is checked before anything is started.

   B. THE LAYER'S OWN NUMBERS WHILE IT RUNS  (only if you run the test step)
      While the title runs, the layer counts its own work: frame times, what
      the frame was spent on, how much it copied, how long it waited for the
      card, how much memory it holds, and the warnings and errors it raises.
      Those counter lines are what gets kept.
      Why: this is the measurement. Without it the census is just a list.

   C. THIS PC'S OWN LOAD WHILE IT RUNS  (only if you run the test step)
      Every couple of seconds: processor use, page faults, memory in use and
      committed by that one process, and the graphics card's own use and
      memory for that one process.
      Why: it is how we tell "our code is slow" apart from "this PC ran out
      of memory".

  WHAT IS NEVER COLLECTED, AT ANY STEP

    - no user name, PC name, domain, e-mail or account of any kind
    - no file paths, not even shortened, and no folder contents
    - no serial numbers of anything: card, disk, motherboard, memory modules,
      SMBIOS/UUID, MachineGuid, monitor. Every query in these scripts names
      the fields it wants one by one; there is no "give me everything"
    - no MAC address, IP address, network or Wi-Fi name
    - no list of running or installed programs
    - no game, title, console or save-game name; the title's own log output is
      thrown away and only the layer's own counter lines are kept
    - no time zone and no language setting (the power plan is recorded as its
      id, because its name would be in your language)
    - no screenshot, no video, no recording of what you press
    - no memory dump of anything

  WHERE IT GOES

    Into plain-text files on this PC, next to these scripts. NOTHING IS SENT
    ANYWHERE: there is no network code in this kit at all. Everything is
    printed on screen as it is collected, and the files hold that and nothing
    more. Read them, then decide for yourself whether to pass them on.

  You can read these scripts first - every query is in plain sight - and you
  can stop at any point by closing the window.

'@
}

function Confirm-FieldConsent {
    [CmdletBinding()]
    param(
        # Where the answer is kept, and where the scripts live.
        [Parameter(Mandatory)][string]$Dir,
        # "I have read the declaration and agree to it."
        [switch]$Yes
    )

    $file = Join-Path $Dir $script:FieldConsentFile

    # Asked once: an answer already on disk, for this same declaration, stands.
    if (Test-Path $file) {
        $was = Get-Content $file -ErrorAction SilentlyContinue
        $m = [regex]::Match("$was", 'declaration version (\d+).*?given ([0-9T:\-]+Z)', 'Singleline')
        if ($m.Success -and [int]$m.Groups[1].Value -eq $script:FieldDeclarationVersion) {
            $when = $m.Groups[2].Value
            Write-Host ''
            Write-Host "  Permission was given on this PC on $when and covers this step too."
            Write-Host "  It is written in $script:FieldConsentFile next to these scripts; delete that file to take it back."
            Write-Host ''
            return "given on $when (declaration version $($script:FieldDeclarationVersion)), read back from $script:FieldConsentFile"
        }
        if ($m.Success) {
            Write-Host ''
            Write-Host "  The kit collects more than it did when you answered (declaration $($m.Groups[1].Value) then,"
            Write-Host "  $($script:FieldDeclarationVersion) now), so it has to ask again. The new list follows."
        }
    }

    Write-Host (Get-FieldDeclaration)

    if ($Yes) {
        $given = "in advance with -Yes by whoever started the script"
        Write-Host '  Answered yes in advance (-Yes). Going ahead.'
    } else {
        $interactive = $true
        try { if ([Console]::IsInputRedirected) { $interactive = $false } } catch { }
        if (-not [Environment]::UserInteractive) { $interactive = $false }
        if (-not $interactive) {
            Write-Host '  There is nobody to ask here (no interactive input). Nothing has been read.'
            Write-Host '  Read the list above and, if you agree, start it again with -Yes.'
            Write-Host ''
            exit 0
        }
        $answer = Read-Host '  May all of the above be collected? Type yes to go ahead, anything else to stop'
        if ("$answer".Trim().ToLowerInvariant() -notin @('y', 'yes', 's', 'si', 'ja', 'oui')) {
            Write-Host ''
            Write-Host '  Stopped. Nothing was read about this PC and no file was written.'
            Write-Host ''
            exit 0
        }
        $given = 'at the keyboard'
    }

    $when = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
    $record = @(
        'Permission for the field kit of the D3D12 layer.',
        "declaration version $($script:FieldDeclarationVersion), given $when (UTC), $given.",
        '',
        'This file is why the other steps do not ask again. Delete it to take the',
        'permission back: the next step will then ask from scratch.',
        '',
        'What was agreed to (the declaration shown at the time):',
        '',
        (Get-FieldDeclaration)
    )
    try {
        $record -join "`r`n" | Out-File -FilePath $file -Encoding utf8
        Write-Host "  Written down in $script:FieldConsentFile. Delete that file to take it back."
    } catch {
        Write-Host "  (Could not write $script:FieldConsentFile, so the next step will ask again.)"
    }
    Write-Host ''
    return "given $when (declaration version $($script:FieldDeclarationVersion)), $given"
}
