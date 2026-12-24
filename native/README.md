# EvPlayer for Windows, the native player

This folder is the Windows version of EvPlayer: the same player as the Tauri build for Linux and
Android, without a browser engine. The graphics card draws the window (Direct3D 11), the sound
engine is its own (WASAPI), and all of the code is Rust. The goal is to match the Tauri player as
closely as possible while using as little memory, processor and graphics power as possible.

It reads the data of the older Tauri version, so on the first start the library, playlists,
settings, statistics, downloads and accounts move over by themselves. Files from either build
(backups, playlist codes) work in the other.

## How it is built

| Part | Made with |
|---|---|
| Window | winit; the interface in egui; its own renderer on Direct3D 11 with shaders compiled ahead of time. Without a graphics card the processor draws (softbuffer), only the parts that changed |
| Frames | a frame is drawn only when the picture changes. A hidden or minimized window is not laid out or drawn; after 5 s (2 s with memory saving on) it lets go of the graphics card, covers and pages |
| Live background | the Tauri build's shader rewritten in HLSL, at half resolution: 30 frames a second while a song plays, 10 when paused |
| Icons | the same outlines as the Tauri build, each drawn once for its size in pixels |
| Sound | cpal (WASAPI), symphonia (MP3, AAC, FLAC, Vorbis, WAV, ALAC), libopus; two decks for gapless playback and crossfade; its own resampler, equalizer, loudness levelling, limiter, pitch and reverb |
| Network | reqwest, only to the hosts on the list in `shared/src/proxy.rs` |
| Data | `%APPDATA%\EvPlayer\native\*.json`, in the format of the Tauri build's localStorage |
| System | tray, global hotkeys, media keys and the Windows media flyout (SMTC), Discord status, a single running copy, the mini player |
| Shared code | `../shared`: Discord, Last.fm, local files, downloads, service sign-in; both players use it |

Where things are in `src/`: `audio/` is the sound engine, `player/` the queue and the choice of
sources, `services/` the clients of the music services, `jam/` listening together, `ui/` the window
and the renderer, `app/` the pages, dialogs and settings.

## Building and testing

You need Rust 1.85+, the MSVC build tools and CMake (for libopus).

```powershell
cargo build --release
cargo test
cargo test -- --ignored net_     # checks against the real services
```

`--hidden` starts in the tray. A page can be saved as a picture without opening a window:

```powershell
evplayer-native.exe --snapshot out.png --page "search:Tame Impala" --size 1440x900 --english
```

`shared/checks/*.json` holds cases that both players' tests run: which recordings are the same, the
year in review, listening together, Last.fm. If you change such a rule in one player, change it in
the other too, or its tests fail.

## Differences from the Tauri build

- Windows only. Linux and Android stay on Tauri.
- Panels are translucent, but the background under them is not blurred.
- Colour emoji inside text are drawn in one colour.
- Not tried with real accounts: signing in to Spotify, SoundCloud and Last.fm, full sync with
  SoundCloud, and a listening session between a native and a Tauri copy. The logic behind them is
  covered by tests.

## Measurements

Private memory is what only this program uses, added up over all of its processes. No sound was
playing.

| | Tauri 0.7.6 | Native 0.8.2 | Native, 24 December 2026 |
|---|---|---|---|
| Processes | 8 (the program and WebView2) | 1 | 1 |
| Private memory, window open | 291 MB | 102 MB | 78 MB |
| Private memory, minimized | 294 MB | 39 MB | 20 MB |
| Private memory, started in the tray | not measured | 24 MB | 9 MB |
| Processor in the tray | not measured | 1.3 % of one core | 0.1 % of one core |

- The two native columns were measured on the same day, on the same computer with the same library:
  private memory about 15 s after the start with the home page open, and again 11 to 15 s after
  minimizing. They are single runs, so treat differences of a few megabytes as noise.
- The Tauri column was measured earlier with [tools/measure.ps1](tools/measure.ps1), as the average
  of three runs on a Ryzen 5 2600 with 16 GB of memory, a GTX 970 and a 2560×1440 screen, 25 s after
  minimizing.
- Minimized, the native player also asks Windows to take back memory it no longer touches. It then
  occupies about 5 MB of RAM.

To measure a build yourself:

```powershell
powershell -File native\tools\measure.ps1 -Exe path\to\program.exe -Minimize 25
```
