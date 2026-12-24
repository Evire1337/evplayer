//! EvPlayer's desktop side: windows, tray, keys, the mini player, local files, the network
//! proxy, Discord and updates. The page talks to it through the commands below; the
//! JavaScript side (src/platform/tauri.ts) offers them to the app as `window.evplayer`,
//! the same interface the Electron version had.

mod commands;
mod diagnostics;
mod memory;
// desktop: tray, mini player window, installer updates; phones get stand-ins
#[cfg(desktop)]
mod overlay;
#[cfg(desktop)]
mod tray;
#[cfg(desktop)]
mod updates;
#[cfg(mobile)]
mod mobile;
#[cfg(mobile)]
use mobile::{overlay, tray, updates};

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_dialog::DialogExt;
#[cfg(desktop)]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;

use evplayer_shared::{discord, identity, lastfm, leftovers, library, media_server, migrate, offline, proxy, services, userproxy};
use library::{AddResult, Library, LocalTrackEdit, LocalTrackRecord, Watcher};
use offline::{Offline, OfflineEntry};
use commands::data::{browser_args, clear_cache_dirs, no_cache_flag};
use overlay::Overlay;
use tray::Tray;

pub const MAIN: &str = "main";

pub struct AppState {
    pub data_dir: PathBuf,
    pub library: Arc<Library>,
    pub offline: Arc<Offline>,
    pub watcher: Mutex<Option<Arc<Watcher>>>,
    pub lastfm: Arc<lastfm::LastFm>,
    pub discord: discord::Discord,
    /// was the main window minimized at the last resize (to notice minimize and restore)
    minimized: Mutex<bool>,
    quitting: Mutex<bool>,
}

/// the data folder: the same one the Electron version used, so local files and caches carry over
fn data_dir(app: &AppHandle) -> PathBuf {
    app.path().config_dir().map(|d| d.join("EvPlayer")).unwrap_or_else(|_| PathBuf::from("."))
}

pub fn send_command(app: &AppHandle, action: &str, value: Option<f64>) {
    let _ = app.emit_to(MAIN, "player:command", serde_json::json!({ "action": action, "value": value }));
}

pub fn main_visible(app: &AppHandle) -> bool {
    app.get_webview_window(MAIN)
        .map(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
        .unwrap_or(false)
}

fn set_visible(app: &AppHandle, visible: bool) {
    let _ = app.emit_to(MAIN, "window:visible", visible);
    if let Some(w) = app.get_webview_window(MAIN) {
        memory::set_low(&w, !visible);
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        #[cfg(desktop)]
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    *app.state::<AppState>().minimized.lock().unwrap() = false;
    set_visible(app, true);
    app.state::<Overlay>().hide_for_restore(app);
    tray::rebuild(app);
}

pub fn hide_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.hide();
    }
    set_visible(app, false);
    tray::rebuild(app);
}

pub fn quit(app: &AppHandle) {
    *app.state::<AppState>().quitting.lock().unwrap() = true;
    app.state::<AppState>().discord.quit();
    app.state::<Overlay>().destroy(app);
    app.exit(0);
}

// ---- start ----------------------------------------------------------------------------

fn create_main(app: &AppHandle, media_base: &str) -> tauri::Result<()> {
    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        // where the page gets songs from (see media_server.rs)
        .initialization_script(format!("window.__EVPLAYER_MEDIA__ = {};", serde_json::to_string(media_base).unwrap_or_default()));
    #[cfg(desktop)]
    let builder = builder
        .additional_browser_args(&browser_args(app))
        .title("EvPlayer")
        .inner_size(1280.0, 800.0)
        .min_inner_size(900.0, 600.0)
        .decorations(false)
        .background_color(tauri::window::Color(6, 32, 29, 255))
        // music has to keep playing and counting while the window is hidden
        .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
    let win = builder.build()?;
    let app2 = app.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            let state = app2.state::<AppState>();
            if *state.quitting.lock().unwrap() {
                return;
            }
            api.prevent_close();
            if app2.state::<Tray>().options.lock().unwrap().close_to_tray {
                hide_main(&app2);
            } else {
                quit(&app2);
            }
        }
        WindowEvent::Resized(_) => {
            let Some(w) = app2.get_webview_window(MAIN) else { return };
            let now = w.is_minimized().unwrap_or(false);
            let state = app2.state::<AppState>();
            let was = std::mem::replace(&mut *state.minimized.lock().unwrap(), now);
            if now && !was {
                if app2.state::<Tray>().options.lock().unwrap().minimize_to_tray {
                    hide_main(&app2);
                } else {
                    set_visible(&app2, false);
                }
                if app2.state::<Overlay>().options.lock().unwrap().on_minimize {
                    app2.state::<Overlay>().show_for_minimize(&app2);
                }
                tray::rebuild(&app2);
            } else if !now && was {
                set_visible(&app2, true);
                app2.state::<Overlay>().hide_for_restore(&app2);
                tray::rebuild(&app2);
            }
        }
        WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
            let list: Vec<String> = paths.iter().map(|p| p.to_string_lossy().to_string()).collect();
            let _ = app2.emit_to(MAIN, "files:drop", list);
        }
        WindowEvent::DragDrop(tauri::DragDropEvent::Enter { .. }) => {
            let _ = app2.emit_to(MAIN, "files:drag", true);
        }
        WindowEvent::DragDrop(tauri::DragDropEvent::Leave) => {
            let _ = app2.emit_to(MAIN, "files:drag", false);
        }
        WindowEvent::ScaleFactorChanged { .. } => app2.state::<Overlay>().replace(&app2),
        _ => {}
    });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // one copy of the app, system-wide keys and installer updates are desktop things
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .register_asynchronous_uri_scheme_protocol("evproxy", |_ctx, request, responder| {
            tauri::async_runtime::spawn(async move { responder.respond(proxy::handle(request).await) });
        })
        .register_asynchronous_uri_scheme_protocol("evmedia", |ctx, request, responder| {
            let library = ctx.app_handle().state::<AppState>().library.clone();
            tauri::async_runtime::spawn_blocking(move || responder.respond(library.handle(&request)));
        })
        .manage(Overlay::default())
        .manage(Tray::default())
        .manage(updates::Updates::default())
        .invoke_handler(tauri::generate_handler![
            commands::data::soundcloud_client_id,
            commands::data::cache_size,
            commands::data::clear_cache,
            commands::data::set_no_cache,
            commands::data::open_data_folder,
            commands::data::library_copy_save,
            commands::data::lastfm_status,
            commands::data::lastfm_set_keys,
            commands::data::lastfm_sign_in,
            commands::data::lastfm_sign_out,
            commands::data::lastfm_playing,
            commands::data::lastfm_heard,
            commands::data::proxy_get,
            commands::data::proxy_set,
            commands::data::library_copy_load,
            commands::data::show_window,
            commands::data::open_url,
            commands::files::local_list,
            commands::files::offline_list,
            commands::files::offline_download,
            commands::files::offline_cancel,
            commands::files::offline_remove,
            commands::files::offline_clear,
            commands::files::offline_open_folder,
            commands::files::offline_export,
            commands::files::local_pick,
            commands::files::local_add_paths,
            commands::files::local_remove,
            commands::files::local_reveal,
            commands::files::local_update,
            commands::files::local_watched_folders,
            commands::files::local_unwatch_folder,
            commands::files::save_text,
            commands::files::save_png,
            commands::files::open_text,
            commands::desktop::tray_set_options,
            commands::desktop::tray_update,
            commands::desktop::set_global_shortcuts,
            commands::desktop::overlay_set_options,
            commands::desktop::overlay_toggle,
            commands::desktop::overlay_hide,
            commands::desktop::overlay_state,
            commands::desktop::overlay_ready,
            commands::desktop::overlay_command,
            commands::accounts::spotify_sign_in,
            commands::accounts::spotify_refresh,
            commands::accounts::soundcloud_sign_in,
            commands::accounts::soundcloud_refresh,
            commands::accounts::discord_set,
            commands::accounts::discord_update,
            commands::accounts::discord_status,
            commands::accounts::discord_answer,
            commands::accounts::start_link,
            commands::accounts::diagnostics_processes,
            commands::accounts::migrate_electron,
            updates::updates_get,
            updates::updates_check,
            updates::updates_install,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let dir = data_dir(&handle);
            // the user's own proxy, before the first connection is made
            userproxy::load(&dir);
            // Windows names the playing app by this id (the media flyout said "Unknown app")
            identity::register(&dir);
            // the song splitter is gone: so is what it kept on the disk
            leftovers::remove_in_background(&dir);
            let library = Library::new(dir.clone());
            let offline = Offline::new(&dir);
            app.manage(AppState {
                lastfm: lastfm::LastFm::new(dir.clone()),
                data_dir: dir,
                library: library.clone(),
                offline: offline.clone(),
                watcher: Mutex::new(None),
                discord: discord::Discord::new(),
                minimized: Mutex::new(false),
                quitting: Mutex::new(false),
            });
            // "don't keep a cache": what the last run left behind goes before anything starts
            if no_cache_flag(&handle).exists() {
                clear_cache_dirs(&handle);
            }
            let media = media_server::MediaServer::start(library.clone(), offline.clone()).map(|m| m.base).unwrap_or_default();
            create_main(&handle, &media)?;
            tray::create(&handle)?;
            let notify = handle.clone();
            let watcher = Watcher::start(library, move || {
                let _ = notify.emit_to(MAIN, "local:changed", ());
            });
            *app.state::<AppState>().watcher.lock().unwrap() = Some(watcher);
            updates::start(&handle);
            // a friend asks to join in Discord, or this person was let in
            let events = handle.clone();
            app.state::<AppState>().discord.on_event(move |event| {
                let _ = events.emit_to(MAIN, "discord:event", event);
            });
            // evplayer://jam/... links (an invite to listen together); the one the app was
            // started with waits until the page asks for it
            #[cfg(desktop)]
            let _ = app.deep_link().register_all();
            let links = handle.clone();
            app.deep_link().on_open_url(move |event| {
                for url in event.urls() {
                    show_main(&links);
                    let _ = links.emit_to(MAIN, "link:open", url.as_str());
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building EvPlayer")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &event {
                // closing the last window is not quitting: the player lives on in the tray
                if code.is_none() && !*app.state::<AppState>().quitting.lock().unwrap() {
                    api.prevent_exit();
                }
            }
        });
}

