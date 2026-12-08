# setup.ps1 -- what hle-launcher.exe runs when it is opened by itself, outside a copy (the release's
# hle-d3d12-amd-setup.exe is the same program): it reads the newest release of
# https://github.com/LibsMQG/hle-d3d12-amd (hle-release.json), and on Install downloads its zip, checks its
# size and SHA-256 against hle-release.json, and unpacks it into the folder given. The exe carries this
# file (include_str!) and writes it to %LOCALAPPDATA%\hle before it runs it.
#
#   -Facts -Self <exe> -Log <json>        the newest release and this program's own SHA-256, as JSON
#   -Install -To <folder> -State <json> -Log <txt>   the install, step by step (0 when installed)
#
# HLE_RELEASE_SOURCE names another place (an https address or a folder with the two files), for a test.
param([switch]$Facts, [switch]$Install, [string]$Self = '', [string]$To = '', [string]$State = '', [string]$Log = '')
$ErrorActionPreference = 'Stop'
$source = $(if ($env:HLE_RELEASE_SOURCE) { $env:HLE_RELEASE_SOURCE.TrimEnd('/', '\') } else { 'https://github.com/LibsMQG/hle-d3d12-amd/releases/latest/download' })
$local = Test-Path -LiteralPath $source -PathType Container
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

function Read-Manifest {
    if ($local) { return [IO.File]::ReadAllText((Join-Path $source 'hle-release.json')) | ConvertFrom-Json }
    $web = New-Object Net.WebClient
    try {
        $web.Headers['User-Agent'] = 'hle-d3d12-amd setup'
        $web.Encoding = [Text.Encoding]::UTF8
        $web.DownloadString("$source/hle-release.json") | ConvertFrom-Json
    } finally { $web.Dispose() }
}

function Write-Text([string]$Path, [string]$Text) {
    if ($Path) { [IO.File]::WriteAllText($Path, $Text, (New-Object Text.UTF8Encoding $false)) } else { $Text }
}

if ($Facts) {
    $f = [ordered]@{ source = $source; ok = $false; text = ''; version = ''; built = ''; bytes = 0; sha256 = ''; self = ''; selfSha256 = '' }
    if ($Self -and (Test-Path -LiteralPath $Self -PathType Leaf)) { $f.self = $Self; $f.selfSha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $Self).Hash }
    try {
        $m = Read-Manifest
        $f.version = [string]$m.version; $f.built = [string]$m.built; $f.bytes = [long]$m.bytes; $f.sha256 = [string]$m.sha256
        $f.ok = [bool]($m.zip -and $m.sha256 -and [long]$m.bytes -gt 0)
        if (-not $f.ok) { $f.text = 'The newest release names no zip.' }
    } catch { $f.text = "Could not read the newest release from $source ($($_.Exception.Message -replace '\s+$', '')). Check the internet connection." }
    Write-Text $Log ($f | ConvertTo-Json -Compress)
    exit 0
}

if (-not $Install) { exit 1 }
$writer = $null
if ($Log) { $writer = New-Object IO.StreamWriter($Log, $false, (New-Object Text.UTF8Encoding $false)); $writer.AutoFlush = $true }
$say = { param([string]$Text) if ($writer) { $writer.WriteLine($Text) } else { Write-Host $Text } }
$p = @{ step = 0; steps = 4; title = ''; done = 0; total = 0; unit = ''; line = '' }
$set = {
    param([int]$Step, [string]$Title)
    if ($Step -gt 0) { $p.step = $Step; $p.title = $Title; $p.done = 0; $p.total = 0; $p.unit = '' }
    if ($State) {
        $j = [ordered]@{ step = $p.step; steps = $p.steps; title = $p.title; done = $p.done; total = $p.total; line = $p.line; unit = $p.unit } | ConvertTo-Json -Compress
        try { [IO.File]::WriteAllText("$State.new", $j, (New-Object Text.UTF8Encoding $false)); Move-Item -LiteralPath "$State.new" -Destination $State -Force } catch { }
    }
}
$work = Join-Path $env:LOCALAPPDATA 'hle\downloads'
$zipFile = Join-Path $work 'hle-setup.zip'
$part = "$To.part"
$code = 1
try {
    & $set 1 'Reading the newest release'
    if (-not $To -or -not [IO.Path]::IsPathRooted($To)) { throw 'no folder to install into.' }
    if ((Test-Path -LiteralPath $To) -and @(Get-ChildItem -LiteralPath $To -Force).Count) { throw "$To is not empty: pick an empty or new folder." }
    $m = Read-Manifest
    if (-not $m.zip -or [string]$m.zip -match '[\\/]' -or -not $m.sha256 -or [long]$m.bytes -le 0) { throw 'the newest release names no zip.' }
    & $say "Version $($m.version) from $source"

    & $set 2 'Downloading'
    New-Item -ItemType Directory -Force $work | Out-Null
    foreach ($x in @($zipFile, $part)) { if (Test-Path -LiteralPath $x) { Remove-Item -LiteralPath $x -Recurse -Force } }
    $p.unit = 'MB'; $p.total = [int][math]::Ceiling([long]$m.bytes / 1MB)
    if ($local) {
        Copy-Item -LiteralPath (Join-Path $source $m.zip) -Destination $zipFile
    } else {
        $req = [Net.HttpWebRequest]::Create("$source/$($m.zip)")
        $req.UserAgent = 'hle-d3d12-amd setup'
        $resp = $req.GetResponse()
        $in = $resp.GetResponseStream()
        $out = [IO.File]::Create($zipFile)
        try {
            $buf = New-Object byte[] (1MB)
            $got = 0L
            $tick = [Diagnostics.Stopwatch]::StartNew()
            while (($n = $in.Read($buf, 0, $buf.Length)) -gt 0) {
                $out.Write($buf, 0, $n); $got += $n
                if ($tick.ElapsedMilliseconds -ge 300) { $p.done = [int]($got / 1MB); $p.line = "Downloaded $($p.done) of $($p.total) MB"; & $set 0 ''; $tick.Restart() }
            }
        } finally { $out.Dispose(); $in.Dispose(); $resp.Dispose() }
    }
    $p.done = $p.total; & $set 0 ''

    & $set 3 'Checking the download'
    $len = (Get-Item -LiteralPath $zipFile).Length
    if ($len -ne [long]$m.bytes) { throw "the zip came with $len bytes, not the $($m.bytes) the release lists." }
    $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipFile).Hash
    if ($sha -ne ([string]$m.sha256).ToUpperInvariant()) { throw 'the zip is not the one the release lists (its SHA-256 differs).' }
    & $say "Checked: $len bytes, SHA-256 $sha, as the release lists."

    & $set 4 'Installing'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory($zipFile, $part)
    foreach ($f in 'release.json', 'scripts\launcher.ps1', 'target\release\hle.exe', 'target\release\hle-launcher.exe') {
        if (-not (Test-Path -LiteralPath (Join-Path $part $f) -PathType Leaf)) { throw "the zip has no $f." }
    }
    if (Test-Path -LiteralPath $To) { Remove-Item -LiteralPath $To -Force }
    New-Item -ItemType Directory -Force (Split-Path $To -Parent) | Out-Null
    Move-Item -LiteralPath $part -Destination $To
    & $say "Installed in $To."
    $code = 0
} catch {
    & $say "Not installed: $($_.Exception.Message -replace '\s+$', '') Nothing was kept."
    Remove-Item -LiteralPath $part -Recurse -Force -ErrorAction SilentlyContinue
} finally {
    Remove-Item -LiteralPath $zipFile -Force -ErrorAction SilentlyContinue
    if ($writer) { $writer.Close() }
}
exit $code
