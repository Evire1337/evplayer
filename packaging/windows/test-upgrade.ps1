# Does an installed EvPlayer 0.7.6 (Tauri) become the native player, with everything the person
# had in it? For a clean computer in GitHub Actions: it installs and removes EvPlayer for real.
#
#   test-upgrade.ps1 -Installer EvPlayer_X_x64-setup.exe -Exe EvPlayer-X-native-x64.exe
param([Parameter(Mandatory)][string]$Installer, [Parameter(Mandatory)][string]$Exe, [string]$From = "0.7.6")
$ErrorActionPreference = "Stop"
if (-not $env:GITHUB_ACTIONS) { throw "only for GitHub Actions: this replaces the installed EvPlayer" }
$Installer = (Resolve-Path $Installer).Path
$Exe = (Resolve-Path $Exe).Path
$dir = "$env:LOCALAPPDATA\EvPlayer"
$app = "$dir\EvPlayer.exe"
$store = "$env:APPDATA\EvPlayer\native"
$uninstall = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\EvPlayer"

function Wait-For([string]$what, [int]$seconds, [scriptblock]$test) {
  foreach ($i in 1..$seconds) { if (& $test) { "ok: $what"; return }; Start-Sleep 1 }
  throw "waited $seconds s for: $what"
}
function Running { @(Get-Process EvPlayer -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app }) }

"--- $From is installed and used"
$old = "$env:RUNNER_TEMP\old-setup.exe"
Invoke-WebRequest "https://github.com/Evire1337/evplayer/releases/download/v$From/EvPlayer_${From}_x64-setup.exe" -OutFile $old
Start-Process $old -ArgumentList "/S" -Wait
if (-not (Test-Path $app)) { throw "$From did not install into $dir" }
if ((Get-ItemProperty $uninstall).DisplayVersion -ne $From) { throw "wrong version installed" }
# its page is reached through WebView2's debugging port, to put a library into it
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9333"
Start-Process $app
node "$PSScriptRoot\seed-library.mjs" 9333
if ($LASTEXITCODE) { throw "the library was not put into $From" }
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $null

"--- the update, run as the updater of $From runs it, while the old program is still open"
Start-Process $Installer -ArgumentList "/P", "/R", "/UPDATE", "/ARGS"
$want = (Get-FileHash $Exe).Hash
Wait-For "the native program is in place" 90 { (Get-FileHash $app -ErrorAction SilentlyContinue).Hash -eq $want }
Wait-For "it was started again by itself" 60 { (Running).Count -eq 1 }
Wait-For "the library moved over" 40 { Test-Path "$store\evplayer.library.v1.json" }
$library = Get-Content "$store\evplayer.library.v1.json" -Raw -Encoding utf8
foreach ($s in "Upgrade test like", "Upgrade test playlist", "Песня из плейлиста") { if (-not $library.Contains($s)) { throw "lost in the move: $s" } }
if (Test-Path "$store\import-pending") { throw "the move is marked as unfinished" }
"ok: the like, the playlist and its song are there"
Start-Sleep 8
if ((Running).Count -ne 1) { throw "the native player closed by itself" }
if (Get-Process msedgewebview2 -ErrorAction SilentlyContinue | Where-Object { $_.CommandLine -like "*io.github.evire1337.evplayer*" }) { throw "the old program's web engine still runs" }
if ((Get-ItemProperty $uninstall).DisplayVersion -eq $From) { throw "Windows still lists $From" }
"ok: Windows lists EvPlayer $((Get-ItemProperty $uninstall).DisplayVersion)"
$link = Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter "EvPlayer.lnk" | Select-Object -First 1
if (-not $link -or (New-Object -ComObject WScript.Shell).CreateShortcut($link.FullName).TargetPath -ne $app) { throw "the Start menu shortcut does not lead to the player" }
if ((Get-ItemProperty "HKCU:\Software\Classes\evplayer\shell\open\command").'(default)' -notlike "*$app*") { throw "evplayer:// links do not lead to the player" }
"ok: the Start menu and evplayer:// links lead to it"

try {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $shot = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($shot).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $shot.Save("$PWD\upgraded.png")
} catch { "no screenshot: $_" }

"--- a second start, then the uninstaller"
Running | Stop-Process -Force
Start-Sleep 2
Start-Process $app
Wait-For "it starts again" 30 { (Running).Count -eq 1 }
Start-Sleep 5
if (-not (Get-Content "$store\evplayer.library.v1.json" -Raw -Encoding utf8).Contains("Upgrade test playlist")) { throw "the library is gone after a second start" }
Running | Stop-Process -Force
Start-Sleep 2
Start-Process "$dir\uninstall.exe" -ArgumentList "/S" -Wait
Wait-For "the program is removed" 30 { -not (Test-Path $app) }
if (-not (Test-Path "$store\evplayer.library.v1.json")) { throw "the uninstaller took the library" }
"ok: removed, the library stays"
