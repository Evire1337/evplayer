# Does an older native EvPlayer update itself to the published release, as a person does it: it
# is started, offers the new version, "Restart" is clicked, and the new one comes up with the
# library. For a clean computer in GitHub Actions: it takes the mouse.
#
#   test-native-update.ps1 -From https://github.com/.../EvPlayer-0.8.0-native-x64.exe
param([Parameter(Mandatory)][string]$From)
$ErrorActionPreference = "Stop"
if (-not $env:GITHUB_ACTIONS) { throw "only for GitHub Actions: this takes the mouse" }
$app = "$env:RUNNER_TEMP\native\EvPlayer-native.exe"
$library = "$env:APPDATA\EvPlayer\native\evplayer.library.v1.json"
New-Item -ItemType Directory -Force (Split-Path $app), (Split-Path $library) | Out-Null
Invoke-WebRequest $From -OutFile $app
[IO.File]::WriteAllText($library, '{"state":{"likes":[],"playlists":[{"id":"p1","title":"Update test playlist","createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z","items":[]}]},"version":0}')
$latest = Invoke-RestMethod "https://github.com/Evire1337/evplayer/releases/latest/download/latest.json"
$new = "$env:RUNNER_TEMP\new.exe"
Invoke-WebRequest $latest.platforms."windows-x86_64-native".url -OutFile $new
$want = (Get-FileHash $new).Hash
if ((Get-FileHash $app).Hash -eq $want) { throw "that is the newest version already" }
"--- $From should become $($latest.version)"

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Win {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
}
"@
function Save-Screen([string]$name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $shot = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($shot).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $shot.Save("$PWD\$name.png")
}
function Running { @(Get-Process | Where-Object { $_.Path -eq $app }) }

$old = Start-Process $app -PassThru
Start-Sleep 5
$h = (Get-Process -Id $old.Id).MainWindowHandle
[void][Win]::MoveWindow($h, 0, 0, 1000, 700, $true)
[void][Win]::SetWindowPos($h, [IntPtr](-1), 0, 0, 1000, 700, 0x40)
[void][Win]::SetForegroundWindow($h)
Start-Sleep 35 # looks for updates 10 s after the start, then downloads
Save-Screen "offer"
$r = New-Object Win+R
[void][Win]::GetWindowRect($h, [ref]$r)
"window: $($r.L),$($r.T) - $($r.Rt),$($r.B)"
# "Restart" is in the bar over the player, left of "Later"
$y = $r.B - 164
$middle = [int](($r.L + $r.Rt) / 2)
foreach ($dx in 40, 55, 70, 85, 100, 115, 130, 145, 160) {
  [void][Win]::SetCursorPos($middle + $dx, $y); Start-Sleep -Milliseconds 250
  [Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 80
  [Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 700
  if ((Get-FileHash $app).Hash -eq $want) { "ok: clicked, the new program is in place"; break }
}
if ((Get-FileHash $app).Hash -ne $want) { Save-Screen "failed"; throw "the program was not replaced" }
Start-Sleep 12
Save-Screen "updated"
$now = Running
if ($now.Count -ne 1 -or $now[0].Id -eq $old.Id) { throw "the new version did not start by itself" }
"ok: the new version runs"
if (Test-Path "$env:RUNNER_TEMP\native\EvPlayer-native.exe.old") { throw "the old file was left behind" }
if (-not (Get-Content $library -Raw).Contains("Update test playlist")) { throw "the library is gone" }
"ok: the library is there, nothing is left of the old version"
