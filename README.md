<div align="center">

<a href="https://github.com/Evire1337/evplayer/releases/latest">
  <img src="public/icon.png" alt="EvPlayer" width="120" />
</a>

# EvPlayer

**One music player for SoundCloud, YouTube Music and your own files**<br />
On Windows it is fully native: written in Rust, no browser engine, a single process.<br />
Free and open source. No ads, no sign-up.

[![Version](https://img.shields.io/github/v/release/Evire1337/evplayer?style=for-the-badge&label=version&color=6ff0c4&labelColor=06201d)](https://github.com/Evire1337/evplayer/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Evire1337/evplayer/total?style=for-the-badge&label=downloads&color=6ff0c4&labelColor=06201d)](https://github.com/Evire1337/evplayer/releases)
[![Stars](https://img.shields.io/github/stars/Evire1337/evplayer?style=for-the-badge&label=stars&color=6ff0c4&labelColor=06201d)](https://github.com/Evire1337/evplayer/stargazers)
[![License](https://img.shields.io/github/license/Evire1337/evplayer?style=for-the-badge&label=license&color=6ff0c4&labelColor=06201d)](LICENSE)

![Windows](https://img.shields.io/badge/Windows_10_%7C_11-0078D4?style=flat-square&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-FCC624?style=flat-square&logo=linux&logoColor=black)
![Android](https://img.shields.io/badge/Android_7+-34A853?style=flat-square&logo=android&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white)
[![Telegram](https://img.shields.io/badge/Telegram-26A5E4?style=flat-square&logo=telegram&logoColor=white)](https://t.me/evvplayer)

<a href="https://github.com/Evire1337/evplayer/releases/latest">
  <img src="https://img.shields.io/badge/Download_EvPlayer-6ff0c4?style=for-the-badge&logo=github&logoColor=06201d&labelColor=6ff0c4" alt="Download EvPlayer" height="42" />
</a>

<br /><br />

<img src="docs/screenshots/native/artist.jpg" alt="EvPlayer: an artist's page" width="900" />

<sub>If EvPlayer is useful to you, a ⭐ helps others find it.</sub>

</div>

---

## What it is

EvPlayer searches **SoundCloud** and **YouTube Music** at the same time, plays **your own files** (MP3, FLAC, ALAC, M4A, OGG/Opus, WAV) and keeps everything in one library, so a single playlist can mix songs from all of them. Playlists move over from **Spotify**, **Yandex Music**, **Deezer** and **VK**. Any song or playlist can be **downloaded** and played offline.

There are no EvPlayer accounts and no EvPlayer servers: your library stays on your device. The interface is in English and Russian.

## Download

Get the installer from the [latest release](https://github.com/Evire1337/evplayer/releases/latest).

| System | File |
|---|---|
| Windows 10 / 11, 64-bit | `EvPlayer_x.y.z_x64-setup.exe` |
| Windows, no installation | `EvPlayer-x.y.z-native-x64.exe`, the same player as a single file |
| Linux x64 / ARM | `.AppImage` (updates itself), `.deb` or `.rpm` |
| Arch Linux | `evplayer-bin-….pkg.tar.zst`, or the `PKGBUILD` from the release |
| Android 7+ | `EvPlayer-x.y.z.apk` |

> [!NOTE]
> The Windows files are not code-signed yet, so SmartScreen may show "Windows protected your PC". Click **More info → Run anyway**.

## Features

Items marked 🆕 are already in the source code and come with the next release.

**Playback**
- Search for songs, artists, albums and playlists on SoundCloud and YouTube Music
- When a song will not play, EvPlayer finds the same recording on the other service, not a remix or somebody's cover
- Labels next to titles: remix, sped up, slowed, cover, parody
- The uncensored version is preferred when there is one
- A queue you can drag around, shuffle, repeat, song radio, gapless playback and crossfade
- Speed, pitch and reverb

**Sound**
- Opus at about 160 kbit/s from YouTube, AAC at 160 kbit/s from SoundCloud
- A parametric equalizer with 6 or 10 bands, a live spectrum and presets you can share as a code
- Loudness levelling between songs and a clipping guard

**Library**
- Likes, playlists and smart playlists: *On repeat*, *New discoveries*, *Forgotten favorites*
- Watched folders for your own files, with a tag and cover editor
- Playlists shared with friends as one line of text, and a backup in one file

**Listening**
- Synced lyrics: click a line to jump to it
- Statistics for every song, and top songs and artists for a week, a month or all time
- **Your year in review**, with a picture to save and a playlist; 🆕 your own top songs play while you look through it
- 🆕 **Last.fm** scrobbling
- **Listen together**: one queue for you and your friends, on any system EvPlayer runs on

**Desktop**
- A mini player above other windows, the tray, media keys and your own hotkeys
- What you listen to in your Discord status

## Screenshots

<table>
<tr>
<td><img src="docs/screenshots/native/search.jpg" alt="Search" /><p align="center"><sub>Search across SoundCloud and YouTube Music</sub></p></td>
<td><img src="docs/screenshots/native/year.jpg" alt="Year in review" /><p align="center"><sub>Your year in review</sub></p></td>
</tr>
<tr>
<td><img src="docs/screenshots/native/artist.jpg" alt="Artist" /><p align="center"><sub>An artist's page</sub></p></td>
<td><img src="docs/screenshots/native/equalizer.jpg" alt="Equalizer" /><p align="center"><sub>Sound settings and the equalizer</sub></p></td>
</tr>
</table>

## How light it is

Until version 0.8 EvPlayer for Windows ran inside a browser engine (Tauri and WebView2). Now the graphics card draws the window directly through Direct3D 11, and the sound is decoded inside the program and played through WASAPI.

| Windows, private memory | Tauri 0.7.6 | Native 0.8.2 | Native, next release 🆕 |
|---|---|---|---|
| Processes | 8 | 1 | **1** |
| Window open | 291 MB | 102 MB | **78 MB** |
| Minimized | 294 MB | 39 MB | **20 MB** |
| Started in the tray | not measured | 24 MB | **9 MB** |

Your numbers will depend on your computer and library. How this was measured: [native/README.md](native/README.md#measurements).

Linux and Android use the Tauri build, with the same library format and the same features apart from what those systems do not have.

## Import from other services

Open **Library → Import** and paste a link, a list or a code.

| From | How | What moves over |
|---|---|---|
| Spotify | a link to a playlist, album or song | the whole playlist, no sign-in |
| Spotify | sign in under **Settings → Services** | liked songs and all your playlists |
| Spotify | the archive from "Download your data" | liked songs, playlists, most played |
| YouTube / YouTube Music | a link to a playlist or video | the whole playlist |
| SoundCloud | a link, or your profile under **Services** | songs, playlists, public likes |
| SoundCloud | sign in under **Services** | likes and playlists; with full sync, changes go back to your account too |
| Deezer | a link to a playlist, album or song | the whole playlist |
| Yandex Music | a link, or your profile under **Services** | playlists, albums, public likes |
| VK | songs copied from a playlist's page | every copied song |
| Any list | lines like `Artist — Title` | every song found |
| EvPlayer | an `EVP2.…` code from a friend | the playlist with its cover |

Songs from Spotify, Deezer, Yandex Music and plain lists are looked up on YouTube Music and SoundCloud. If there is no confident match, the song is skipped rather than replaced with a wrong one.

> [!TIP]
> VK does not let other apps read music. Open the playlist on vk.com in a browser, select the songs with the mouse, copy them and paste them into the import window.

## Last.fm 🆕

Open **Settings → Services → Last.fm** and sign in. If the build has no Last.fm key of its own, the card asks for yours: [create one for free](https://www.last.fm/api/account/create) and paste the API key and the shared secret. A song counts once you have heard half of it, or four minutes.

## Keyboard shortcuts

You can change all of them in **Settings → Keys**. The defaults:

| In the window | | Anywhere in the system | |
|---|---|---|---|
| `Space` | play / pause | `Ctrl+Alt+Space` | play / pause |
| `Ctrl+→` / `Ctrl+←` | next / previous | `Ctrl+Alt+→` / `←` | next / previous |
| `→` / `←` | seek 5 seconds | `Ctrl+Alt+L` | like |
| `↑` / `↓` | volume | `Ctrl+Alt+M` | mini player |
| `L` / `M` / `S` / `R` | like / mute / shuffle / repeat | `Ctrl+Alt+E` | show the window |
| `Ctrl+F` / `Ctrl+,` | search / settings | media keys | always work |

## Where your data is

| | Windows | Linux |
|---|---|---|
| Library, statistics, settings, downloads | `%APPDATA%\EvPlayer` | `~/.config/EvPlayer` |
| Backup | a `.json` file you save in **Settings → Data and backup** | the same |

On Android everything is kept inside the app.

## Build from source

**Windows (native).** You need [Rust](https://rustup.rs) 1.85+, [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with "Desktop development with C++", and [CMake](https://cmake.org).

```powershell
git clone https://github.com/Evire1337/evplayer.git
cd evplayer\native
cargo build --release      # target\release\evplayer-native.exe
cargo test
```

**Linux and Android (Tauri).** You need Rust, Node.js 22+ and [pnpm](https://pnpm.io). On Debian and Ubuntu, also `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev`. An APK needs the Android SDK and NDK.

```bash
pnpm install
pnpm dev                          # run the app
pnpm tauri build                  # Linux packages
pnpm tauri android build --apk    # Android
```

| Folder | What is in it |
|---|---|
| `native/` | the Windows player: Rust, egui, Direct3D 11, WASAPI |
| `src/`, `src-tauri/` | the Linux and Android player: React, TypeScript, Tauri 2 |
| `shared/` | Rust code both players use, and the checks both have to pass |

## Contributing

Found a bug or have an idea? [Open an issue](https://github.com/Evire1337/evplayer/issues/new/choose). To send a change, see [CONTRIBUTING.md](CONTRIBUTING.md); how the code is organized is in [AGENTS.md](AGENTS.md) (both in Russian). News is on [Telegram](https://t.me/evvplayer).

<a href="https://star-history.com/#Evire1337/evplayer&Date">
  <img src="https://api.star-history.com/svg?repos=Evire1337/evplayer&type=Date&theme=dark" alt="Star history" width="600" />
</a>

## License

[MIT](LICENSE) © Evire1337

EvPlayer is not affiliated with SoundCloud, YouTube, Spotify or any other service named here.
