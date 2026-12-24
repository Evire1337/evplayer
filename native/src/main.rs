//! EvPlayer without a browser engine. The same player as the Tauri build (src-tauri + src/),
//! written as one Rust program: a window drawn by the video card through Direct3D 11 (egui
//! lays it out), sound decoded and mixed here and played through WASAPI, the music services
//! asked directly. The parts of src-tauri that never needed the browser (offline copies,
//! local files, Discord, the services' sign-ins) are compiled in from there unchanged, so
//! both builds keep one copy of them.

// the shared modules of src-tauri, as they are
#[path = "../../src-tauri/src/discord.rs"]
#[allow(dead_code)]
pub mod discord;
#[path = "../../src-tauri/src/identity.rs"]
pub mod identity;
#[path = "../../src-tauri/src/leftovers.rs"]
pub mod leftovers;
#[path = "../../src-tauri/src/library.rs"]
#[allow(dead_code)]
pub mod library;
#[path = "../../src-tauri/src/media_server.rs"]
#[allow(dead_code)]
pub mod media_server;
#[path = "../../src-tauri/src/migrate.rs"]
#[allow(dead_code)]
pub mod migrate;
#[path = "../../src-tauri/src/offline.rs"]
#[allow(dead_code)]
pub mod offline;
#[path = "../../src-tauri/src/proxy.rs"]
#[allow(dead_code)]
pub mod proxy;
#[path = "../../src-tauri/src/services.rs"]
#[allow(dead_code)]
pub mod services_shared;
#[path = "../../src-tauri/src/userproxy.rs"]
#[allow(dead_code)]
pub mod userproxy;

pub mod app;
pub mod audio;
pub mod diagnostics;
pub mod downloads;
pub mod dialogs;
pub mod events;
pub mod i18n;
pub mod import;
pub mod model;
mod nettest;
pub mod player;
pub mod presence;
pub mod recap;
pub mod services;
pub mod state;
pub mod backup;
pub mod spotify_export;
pub mod updates;
pub mod keep;
pub mod jam;
pub mod i18n_native;
pub mod stats;
pub mod store;
pub mod system;
pub mod ui;

use std::path::PathBuf;

/// %APPDATA%\EvPlayer: the folder the Tauri and Electron versions use, so local files,
/// downloads and the services' ids carry over as they are
pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(".")).join("EvPlayer")
}

/// When the program started; with EVPLAYER_TRACE set, `stage` prints how long each step of
/// the start took, to see what keeps the window from showing sooner
static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

pub fn stage(name: &str) {
    if std::env::var_os("EVPLAYER_TRACE").is_some() {
        if let Some(t) = STARTED.get() {
            eprintln!("[start] {:>7.1} ms  {name}", t.elapsed().as_secs_f64() * 1000.0);
        }
    }
}

fn main() {
    let started = *STARTED.get_or_init(std::time::Instant::now);
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--glyphs") {
        if let Some(out) = args.get(i + 1) {
            let _ = ui::snapshot::glyph_sheet(out, &args[i + 2..]);
        }
        return;
    }
    let snapshot = args.iter().any(|a| a == "--snapshot");
    // started again after a backup was put back: the old copy finishes closing first
    if let Some(pid) = args.iter().position(|a| a == "--after").and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok()) {
        system::wait_for_exit(pid);
    }
    if !snapshot && !system::single_instance() {
        return;
    }
    stage("one copy checked");
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    userproxy::load(&dir);
    // a snapshot or a second copy for development keeps its hands off the name and icon Windows
    // knows the player by: they point into the player's own folder
    let dev_copy = std::env::var_os("EVPLAYER_DEV_COPY").is_some();
    if !snapshot && !dev_copy {
        identity::register(&dir);
        // the song splitter of the versions before is gone: so is what it kept on the disk
        leftovers::remove_in_background(&dir);
    }
    let event_loop = match winit::event_loop::EventLoop::<events::Event>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("[main] no event loop: {e}");
            return;
        }
    };
    stage("event loop");
    state::init(dir.clone());
    stage("saved data read");
    let ctx = egui::Context::default();
    let mut app = app::App::new(&ctx, dir, started);
    stage("app built");
    // "Слушать вместе": nothing of it runs until a session is opened
    jam::engine::init(app.player.clone());
    if let Some(opts) = ui::snapshot::parse(&args) {
        if let Err(e) = ui::snapshot::run(app, ctx, opts) {
            eprintln!("[snapshot] {e}");
        }
        return;
    }
    // a second copy for development can open at a page and play without a sound, to be measured
    if dev_copy {
        if args.iter().any(|a| a == "--play-silent") {
            app.player.set_volume(0.0);
            app.player.toggle();
        }
        if let Some(page) = args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1)) {
            app.open_page_by_name(page);
        }
    }
    ui::window::run(app, ctx, event_loop);
}
