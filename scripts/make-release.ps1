# make-release.ps1 -- a ready-made copy for players: the built engine and launcher with the files they read,
# in one zip, and hle-release.json that says its version, its size and SHA-256 and what is new. Both go to
# the repository's GitHub release ("latest"): the launcher of a ready-made copy reads hle-release.json from
# https://github.com/LibsMQG/hle-d3d12-amd/releases/latest/download/ and updates itself from the zip, with
# no Git and no Rust on the player's PC. hle-d3d12-amd-setup.exe is the launcher itself: opened on its own,
# outside a copy, it installs the newest release (checked by its SHA-256) and opens it. SHA256SUMS.txt lists
# the SHA-256 of the zip and of the setup, for whoever wants to check them by hand (Get-FileHash).
#
#   powershell -File scripts\make-release.ps1 [-Out <folder>] [-Version <name>] [-NoIcon] [-NoBuild]
#
# It builds the engine and the launcher itself (below, into target\publish). -Out: default target\dist.
# -Version: default the UTC date and time (2026.12.08.1830). The copy holds: hle.exe and hle-launcher.exe
# (in target\release, where the launcher looks), target\shader-replace, scripts\launcher.ps1, play.ps1 and pagefile.ps1, launcher.cmd,
# README.md, LICENSE, CHANGELOG.md, docs\, and release.json (its version and its files, which the next
# update replaces or takes away). Not in it: what the launcher gets by itself (the Agility SDK, AMD's FSR
# files, the Visual C++ runtime) and the player's own files (choices, caches, saves: %LOCALAPPDATA%\hle).
param([string]$Out = '', [string]$Version = '', [switch]$NoIcon, [switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $Out) { $Out = Join-Path $repo 'target\dist' }
$now = (Get-Date).ToUniversalTime()
if (-not $Version) { $Version = $now.ToString('yyyy.MM.dd.HHmm') }
$built = $now.ToString('yyyy-MM-ddTHH:mm:ssZ')
$zipName = 'hle-d3d12-amd-windows-x64.zip'
# The launcher (and so the setup) carries this version in its Properties and its manifest (launcher\build.rs,
# HLE_RELEASE_VERSION). Windows keeps up to four numbers of at most 65535: any other version is refused here,
# before anything is built.
if ($Version -notmatch '^\d{1,5}(\.\d{1,5}){0,3}$' -or @($Version.Split('.') | Where-Object { [int]$_ -gt 65535 }).Count) {
    throw "-Version $Version is not up to four numbers of at most 65535 (2026.12.08.1830): the launcher could not carry it."
}

# The two exes are built here, in a folder of their own (target\publish), with the builder's folders taken
# out of them: Rust writes into an exe the source path of every place that can stop with an error, and the
# debug information names the .pdb by its full path. --remap-path-prefix turns the user's folder into '~',
# cargo's folder into 'cargo' and this repository into 'hle'; /PDBALTPATH keeps only the .pdb's name. The
# everyday builds (target\release) keep their paths, which stay on the PC that made them. -NoBuild: take
# target\publish as it is. A build: one at a time, under the build lock if other builds share this PC.
$pub = Join-Path $repo 'target\publish'
$bin = Join-Path $pub 'release'
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$remaps = @(@(@($env:USERPROFILE, '~'), @($cargoHome, 'cargo'), @($repo, 'hle')) | Where-Object { $_[0] })
if (-not $NoBuild) {
    $flags = @(foreach ($r in $remaps) {
            $from = [IO.Path]::GetFullPath($r[0]).TrimEnd('\')
            if ($from.Contains("'")) { throw "$from has a ' in it, which the build's settings cannot carry." }
            "'--remap-path-prefix=$from=$($r[1])'"
        }) + "'-Clink-arg=/PDBALTPATH:%_PDB%'"
    # Added to what .cargo\config.toml already gives (launcher\: the C runtime linked in).
    $config = "target.x86_64-pc-windows-msvc.rustflags=[$($flags -join ',')]"
    $before = $env:HLE_RELEASE_VERSION
    $env:HLE_RELEASE_VERSION = $Version
    # The name the program shows in its caption and log (src/header.rs): a release, not "dev".
    $beforeBuild = $env:HLE_BUILD
    $env:HLE_BUILD = "v$Version-amd"
    try {
        foreach ($dir in $repo, (Join-Path $repo 'launcher')) {
            Write-Host "Building in $dir (cargo build --locked --release, into target\publish)"
            Push-Location $dir
            try { & cargo build --locked --release --target-dir $pub --config $config } finally { Pop-Location }
            if ($LASTEXITCODE -ne 0) { throw "The build in $dir failed." }
        }
    } finally { $env:HLE_RELEASE_VERSION = $before; $env:HLE_BUILD = $beforeBuild }
}
$exes = [ordered]@{ 'target\release\hle.exe' = (Join-Path $bin 'hle.exe'); 'target\release\hle-launcher.exe' = (Join-Path $bin 'hle-launcher.exe') }
foreach ($exe in $exes.Values) {
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "$exe is not built: run this without -NoBuild." }
}
# The launcher says this release's version (Properties: FileVersion; ProductVersion '<version> (<commit>)').
$said = (Get-Item -LiteralPath $exes['target\release\hle-launcher.exe']).VersionInfo.FileVersion
if ($said -ne $Version) { throw "hle-launcher.exe says version '$said', not ${Version}: build it again without -NoBuild." }
# Nothing of the builder's PC in what is published: no user folder, no cargo folder, no repository folder,
# looked for as bytes and as UTF-16, any case.
$marks = @('\users\', '/users/') + @($remaps | ForEach-Object { [IO.Path]::GetFullPath($_[0]).TrimEnd('\').ToLowerInvariant() }) +
    (Split-Path $repo -Leaf).ToLowerInvariant()
foreach ($exe in $exes.Values) {
    $bytes = [IO.File]::ReadAllBytes($exe)
    $texts = @([Text.Encoding]::GetEncoding(28591).GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes))
    if ($bytes.Length -gt 1) { $texts += [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1) }
    foreach ($t in $texts) {
        $low = $t.ToLowerInvariant()
        foreach ($mark in $marks) {
            if ($low.Contains($mark)) { throw "$(Split-Path $exe -Leaf) holds '$mark' (a folder of this PC): build it again without -NoBuild." }
        }
    }
}
# The launcher (and so the setup, the same exe) carries its icon from the build (launcher\build.rs: the .ico
# named by HLE_LAUNCHER_ICON, else %LOCALAPPDATA%\hle\icon.ico; the file is not in the repository). A release
# without it would show Windows' plain icon: stop, unless -NoIcon says that is wanted.
if (-not $NoIcon) {
    Add-Type -Namespace HleRelease -Name Res -MemberDefinition @'
[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern IntPtr LoadLibraryExW(string f, IntPtr h, uint flags);
[DllImport("kernel32.dll")] public static extern IntPtr FindResourceW(IntPtr m, IntPtr name, IntPtr type);
[DllImport("kernel32.dll")] public static extern bool FreeLibrary(IntPtr m);
'@
    $m = [HleRelease.Res]::LoadLibraryExW($exes['target\release\hle-launcher.exe'],[IntPtr]::Zero, 0x22)
    if ($m -eq [IntPtr]::Zero) { throw 'target\release\hle-launcher.exe could not be read for its icon.' }
    $hasIcon = [HleRelease.Res]::FindResourceW($m, [IntPtr]1, [IntPtr]14) -ne [IntPtr]::Zero
    [void][HleRelease.Res]::FreeLibrary($m)
    if (-not $hasIcon) { throw 'hle-launcher.exe has no icon: put the .ico in %LOCALAPPDATA%\hle\icon.ico (or HLE_LAUNCHER_ICON) and build launcher\ again, or pass -NoIcon.' }
}
$list = [Collections.Generic.List[string]]::new()
foreach ($f in @($exes.Keys)) { $list.Add($f) }
foreach ($f in 'scripts\launcher.ps1', 'scripts\play.ps1', 'scripts\pagefile.ps1', 'launcher.cmd', 'README.md', 'LICENSE', 'CHANGELOG.md') {
    if (-not (Test-Path -LiteralPath (Join-Path $repo $f) -PathType Leaf)) { throw "$f is missing." }
    $list.Add($f)
}
foreach ($d in 'target\shader-replace', 'docs') {
    $dir = Join-Path $repo $d
    if (-not (Test-Path -LiteralPath $dir -PathType Container)) { throw "$d is missing (target\shader-replace is made by the engine's build)." }
    foreach ($f in @(Get-ChildItem -LiteralPath $dir -File -Recurse)) { $list.Add($f.FullName.Substring($repo.Length + 1)) }
}

# The copy, in a folder of its own first.
$stage = Join-Path $Out 'stage'
if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage | Out-Null
foreach ($f in $list) {
    $to = Join-Path $stage $f
    New-Item -ItemType Directory -Force (Split-Path $to -Parent) | Out-Null
    $from = if ($exes.Contains($f)) { $exes[$f] } else { Join-Path $repo $f }
    Copy-Item -LiteralPath $from -Destination $to
}
$info = [ordered]@{ name = 'hle-d3d12-amd'; version = $Version; built = $built; files = @($list) }
[IO.File]::WriteAllText((Join-Path $stage 'release.json'), ($info | ConvertTo-Json -Depth 4), (New-Object Text.UTF8Encoding $false))

# The zip and what the launcher reads of it.
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = Join-Path $Out $zipName
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
[IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip, [IO.Compression.CompressionLevel]::Optimal, $false)
Remove-Item -LiteralPath $stage -Recurse -Force

# What is new: CHANGELOG.md's versions ('## ' headings with their '- ' lines); the launcher shows those the
# copy it updates has not got.
$changes = @()
$cur = $null
foreach ($line in [IO.File]::ReadAllLines((Join-Path $repo 'CHANGELOG.md'))) {
    if ($line -match '^##\s+(.+?)\s*$') { $cur = [ordered]@{ head = $Matches[1]; items = [Collections.Generic.List[string]]::new() }; $changes += $cur }
    elseif ($cur -and $line -match '^\s*[-*]\s+(.+?)\s*$') { $cur.items.Add($Matches[1]) }
    elseif ($cur -and $cur.items.Count -and $line -match '^\s+(\S.*?)\s*$') { $cur.items[$cur.items.Count - 1] += ' ' + $Matches[1] }
}
$manifest = [ordered]@{
    version = $Version; built = $built; zip = $zipName; bytes = (Get-Item -LiteralPath $zip).Length
    sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash
    changes = @($changes | ForEach-Object { [ordered]@{ head = $_.head; items = @($_.items) } })
}
[IO.File]::WriteAllText((Join-Path $Out 'hle-release.json'), ($manifest | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding $false))
# The setup (the launcher, opened on its own) and the SHA-256 of what is uploaded.
$setup = Join-Path $Out 'hle-d3d12-amd-setup.exe'
Copy-Item -LiteralPath $exes['target\release\hle-launcher.exe'] -Destination $setup -Force
$sums = foreach ($f in @($zip, $setup)) { "$((Get-FileHash -Algorithm SHA256 -LiteralPath $f).Hash.ToLowerInvariant())  $(Split-Path $f -Leaf)" }
[IO.File]::WriteAllText((Join-Path $Out 'SHA256SUMS.txt'), (($sums -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false))
Write-Host "Release $Version in $Out"
Write-Host "  $zipName  $([math]::Round($manifest.bytes / 1MB, 1)) MB, $($list.Count) files, SHA-256 $($manifest.sha256)"
Write-Host '  hle-release.json, hle-d3d12-amd-setup.exe, SHA256SUMS.txt'
Write-Host 'Upload all four to a GitHub release of LibsMQG/hle-d3d12-amd marked latest (only with the maintainer''s word).'
