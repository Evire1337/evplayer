# Does an installed EvPlayer 0.7.6 (Tauri) become the native player, with everything the person
# had in it? For a clean computer in GitHub Actions: it installs and removes EvPlayer for real.
#
#   test-upgrade.ps1 -Installer EvPlayer_X_x64-setup.exe -Exe EvPlayer-X-native-x64.exe -Case storage
#
# storage: the library is in the page's storage only. newest: a like added just before the
# update reached only library-copy.json, the file 0.7.6 writes after every change.
param([Parameter(Mandatory)][string]$Installer, [Parameter(Mandatory)][string]$Exe,
  [Parameter(Mandatory)][ValidateSet("storage", "newest")][string]$Case, [string]$From = "0.7.6")
$ErrorActionPreference = "Stop"
if (-not $env:GITHUB_ACTIONS) { throw "only for GitHub Actions: this replaces the installed EvPlayer" }
$Installer = (Resolve-Path $Installer).Path
$Exe = (Resolve-Path $Exe).Path
$dir = "$env:LOCALAPPDATA\EvPlayer"
$app = "$dir\EvPlayer.exe"
$data = "$env:APPDATA\EvPlayer"
$copy = "$data\library-copy.json"
$library = "$data\native\evplayer.library.v1.json"
$leveldb = "$env:LOCALAPPDATA\io.github.evire1337.evplayer\EBWebView\Default\Local Storage\leveldb"
$uninstall = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\EvPlayer"

function Save-Screen([string]$name) {
  try {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $shot = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    [System.Drawing.Graphics]::FromImage($shot).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $shot.Save("$PWD\$name.png")
  } catch { Write-Host "no screenshot: $_" }
}
function Wait-For([string]$what, [int]$seconds, [scriptblock]$test) {
  foreach ($i in 1..$seconds) { if (& $test) { Write-Host "ok: $what ($i s)"; return }; Start-Sleep 1 }
  Save-Screen "failed"
  Get-Process EvPlayer, msedgewebview2 -ErrorAction SilentlyContinue | Format-Table Name, Id, Path | Out-String | Write-Host
  Get-ChildItem $dir, $data, "$data\native", $leveldb -ErrorAction SilentlyContinue | Format-Table FullName, Length | Out-String -Width 220 | Write-Host
  throw "waited $seconds s for: $what"
}
function Running { @(Get-Process EvPlayer -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app }) }
function Track([int]$n, [string]$title) { @{ id = "sc:$n"; source = "soundcloud"; title = $title; artists = @(@{ id = "a"; name = "Tester" }); durationMs = 200000 } }
function Save-Copy([string[]]$likes) {
  $now = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ")
  $n = 10
  $value = @{
    savedAt = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    likes = @($likes | ForEach-Object { $n++; @{ track = (Track $n $_); addedAt = $now } })
    playlists = @(@{ id = "p1"; title = "Upgrade test playlist"; createdAt = $now; updatedAt = $now; items = @(@{ id = "i1"; track = (Track 2 "Песня из плейлиста"); addedAt = $now }) })
  }
  New-Item -ItemType Directory -Force $data | Out-Null
  [IO.File]::WriteAllText($copy, ($value | ConvertTo-Json -Depth 10 -Compress))
}
# the page's storage as it is on the disk, while the old program has it open
function In-Storage([string]$text) {
  foreach ($f in Get-ChildItem $leveldb -File -ErrorAction SilentlyContinue) {
    try {
      $s = [IO.File]::Open($f.FullName, "Open", "Read", "ReadWrite, Delete")
      $m = New-Object IO.MemoryStream; $s.CopyTo($m); $s.Dispose()
      $latin = [Text.Encoding]::Latin1.GetString($m.ToArray())
      if ($latin.Contains($text) -or $latin.Contains([Text.Encoding]::Latin1.GetString([Text.Encoding]::Unicode.GetBytes($text)))) { return $true }
    } catch { }
  }
  $false
}

"--- $From is installed and used"
$old = "$env:RUNNER_TEMP\old-setup.exe"
Invoke-WebRequest "https://github.com/Evire1337/evplayer/releases/download/v$From/EvPlayer_${From}_x64-setup.exe" -OutFile $old
Start-Process $old -ArgumentList "/S" -Wait
if (-not (Test-Path $app)) { throw "$From did not install into $dir" }
if ((Get-ItemProperty $uninstall).DisplayVersion -ne $From) { throw "wrong version installed" }
# at its start $From takes the library from its file when its page has none
Save-Copy "Upgrade test like"
Start-Process $app
Wait-For "$From has the library in its page's storage" 120 { In-Storage "Upgrade test playlist" }
Save-Screen "before"
$expected = @("Upgrade test like", "Upgrade test playlist", "Песня из плейлиста")
if ($Case -eq "storage") { Remove-Item $copy } else { Save-Copy "Last second like", "Upgrade test like"; $expected += "Last second like" }

"--- the update, run as the updater of $From runs it, while the old program is still open"
$want = (Get-FileHash $Exe).Hash
Start-Process $Installer -ArgumentList "/P", "/R", "/UPDATE", "/ARGS"
Wait-For "the native program is in place" 90 { (Get-FileHash $app -ErrorAction SilentlyContinue).Hash -eq $want }
Wait-For "it was started again by itself" 60 { (Running).Count -eq 1 }
Wait-For "the library moved over" 40 { Test-Path $library }
Start-Sleep 8
$text = Get-Content $library -Raw -Encoding utf8
foreach ($s in $expected) { if (-not $text.Contains($s)) { throw "lost in the move: $s" } }
if (Test-Path "$data\native\import-pending") { throw "the move is marked as unfinished" }
"ok: moved over: $($expected -join ', ')"
if ((Running).Count -ne 1) { throw "the native player closed by itself" }
$version = (Get-ItemProperty $uninstall).DisplayVersion
if ($version -eq $From) { throw "Windows still lists $From" }
"ok: Windows lists EvPlayer $version"
$link = Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter "EvPlayer.lnk" | Select-Object -First 1
if (-not $link -or (New-Object -ComObject WScript.Shell).CreateShortcut($link.FullName).TargetPath -ne $app) { throw "the Start menu shortcut does not lead to the player" }
if ((Get-ItemProperty "HKCU:\Software\Classes\evplayer\shell\open\command").'(default)' -notlike "*$app*") { throw "evplayer:// links do not lead to the player" }
"ok: the Start menu and evplayer:// links lead to it"
Save-Screen "after"

"--- a second start, then the uninstaller"
Running | Stop-Process -Force
Start-Sleep 2
Start-Process $app
Wait-For "it starts again" 30 { (Running).Count -eq 1 }
Start-Sleep 5
if (-not (Get-Content $library -Raw -Encoding utf8).Contains("Upgrade test playlist")) { throw "the library is gone after a second start" }
Running | Stop-Process -Force
Start-Sleep 2
Start-Process "$dir\uninstall.exe" -ArgumentList "/S" -Wait
Wait-For "the program is removed" 30 { -not (Test-Path $app) }
if (-not (Test-Path $library)) { throw "the uninstaller took the library" }
"ok: removed, the library stays"
