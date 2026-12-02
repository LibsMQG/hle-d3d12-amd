# The window play.ps1 opens by itself while it makes the caches ahead of the start: it shows the
# bars play.ps1 writes to the state file (-State, one JSON line every half second) and closes when
# play.ps1 says it is done or play.ps1 (-Parent) is gone. Not meant to be started by hand.
param([Parameter(Mandatory)][string]$State, [int]$Parent = 0)
$Host.UI.RawUI.WindowTitle = 'hle-d3d12-amd: caches made ahead of the start'
Write-Host 'Caches made ahead of the start: the title starts when they are done.'
Write-Host 'Closing this window does not stop them; Ctrl+C in the window play.ps1 runs in does.'
while ($true) {
    if ($Parent -and -not (Get-Process -Id $Parent -ErrorAction SilentlyContinue)) { break }
    $s = $null
    try { $s = Get-Content -Raw -LiteralPath $State -ErrorAction Stop | ConvertFrom-Json } catch { }
    if ($s) {
        if ($s.Done) { break }
        Write-Progress -Id 1 -Activity 'Caches made ahead of the start' -Status $s.Overall
        $bar = @{ Id = 2; ParentId = 1; Activity = $s.What; Status = $s.Status; CurrentOperation = $s.Operation }
        if ($s.Percent -ge 0) { $bar.PercentComplete = $s.Percent }
        if ($s.Left -ge 0) { $bar.SecondsRemaining = $s.Left }
        Write-Progress @bar
    }
    Start-Sleep -Milliseconds 500
}
