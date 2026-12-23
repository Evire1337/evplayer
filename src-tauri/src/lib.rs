//! EvPlayer's desktop side: windows, tray, keys, the mini player, local files, the network
//! proxy, Discord and updates. The page talks to it through the commands below; the
//! JavaScript side (src/platform/tauri.ts) offers them to the app as `window.evplayer`,
//! the same interface the Electron version had.

mod diagnostics;
mod discord;
mod identity;
mod library;
mod media_server;
mod memory;
mod migrate;
mod offline;
mod proxy;
mod services;
mod stems;
mod userproxy;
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

use library::{AddResult, Library, LocalTrackEdit, LocalTrackRecord, Watcher};
use offline::{Offline, OfflineEntry};
use overlay::Overlay;
use tray::Tray;

pub const MAIN: &str = "main";

pub struct AppState {
    pub data_dir: PathBuf,
    pub library: Arc<Library>,
    pub offline: Arc<Offline>,
    pub stems: Arc<stems::Stems>,
    pub watcher: Mutex<Option<Arc<Watcher>>>,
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

// ---- commands -------------------------------------------------------------------------

#[tauri::command]
async fn soundcloud_client_id(state: tauri::State<'_, AppState>, force: bool) -> Result<String, String> {
    services::soundcloud_client_id(state.data_dir.clone(), force).await
}

fn dir_size(path: &std::path::Path) -> u64 {
    std::fs::read_dir(path)
        .map(|rd| {
            rd.flatten()
                .map(|e| match e.file_type() {
                    Ok(t) if t.is_dir() => dir_size(&e.path()),
                    _ => e.metadata().map(|m| m.len()).unwrap_or(0),
                })
                .sum()
        })
        .unwrap_or(0)
}

/// the "don't keep a cache" setting, as a file so it is known before any window starts
fn no_cache_flag(app: &AppHandle) -> PathBuf {
    data_dir(app).join("no-cache")
}

/// options for the browser engine; every window must get the same ones (WebView2 refuses a
/// second window with different options)
pub fn browser_args(app: &AppHandle) -> String {
    // the first two are what Tauri passes by default; autoplay lets media keys and global
    // hotkeys start the music while the window is hidden, before any click in it
    let mut args = String::from("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required");
    // the main window and the mini player share one page process instead of one each: minimized
    // with the mini player up, that is one process fewer (~100 MB); a soft limit, the engine may
    // still start another when it must
    args.push_str(" --renderer-process-limit=1");
    // The media flyout of Windows 11 (volume, media keys) names the program that owns the
    // playing session, and that is the browser engine's process, not ours: without its own id
    // it is shown as "Unknown app". The engine takes the id from here (see identity.rs for
    // the name and picture registered under it).
    #[cfg(windows)]
    args.push_str(&format!(" --app-user-model-id={}", identity::APP_ID));
    if let Some(arg) = userproxy::browser_arg() {
        args.push_str(&arg);
    }
    if no_cache_flag(app).exists() {
        args.push_str(" --disk-cache-size=1");
    }
    args
}

fn clear_cache_dirs(app: &AppHandle) {
    // files the browser engine holds open stay; everything else goes
    for d in cache_dirs(app) {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
            }
        }
    }
}

#[tauri::command]
fn set_no_cache(app: AppHandle, on: bool) {
    let flag = no_cache_flag(&app);
    let _ = std::fs::create_dir_all(data_dir(&app));
    let _ = if on { std::fs::write(&flag, b"1") } else { std::fs::remove_file(&flag) };
    if on {
        clear_cache_dirs(&app);
    }
}

fn cache_dirs(app: &AppHandle) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(local) = app.path().app_local_data_dir() {
        for d in ["Cache", "Code Cache", "GPUCache"] {
            out.push(local.join("EBWebView").join("Default").join(d));
        }
    }
    if let Ok(cache) = app.path().app_cache_dir() {
        out.push(cache);
    }
    out
}

#[tauri::command]
fn cache_size(app: AppHandle) -> Value {
    let total: u64 = cache_dirs(&app).iter().map(|d| dir_size(d)).sum();
    serde_json::json!({ "cache": total })
}

#[tauri::command]
fn clear_cache(app: AppHandle) {
    clear_cache_dirs(&app);
}

#[tauri::command]
fn open_data_folder(app: AppHandle, state: tauri::State<'_, AppState>) {
    let _ = app.opener().open_path(state.data_dir.to_string_lossy(), None::<&str>);
}

/// A second copy of likes and playlists next to the program's data. The page keeps them in
/// the browser storage, which the system writes to disk with a delay: a program that is
/// closed, updated or killed right after a change can lose the change. The file is written
/// at once and is what the page falls back to when the storage turns out older.
/// the proxy address saved for the next start ("" when none)
#[tauri::command]
fn proxy_get(state: tauri::State<'_, AppState>) -> String {
    userproxy::saved(&state.data_dir)
}

/// saves a proxy address ("" removes it); it is used from the next start
#[tauri::command]
fn proxy_set(state: tauri::State<'_, AppState>, address: String) -> Result<(), String> {
    userproxy::save(&state.data_dir, &address)
}

#[tauri::command]
fn library_copy_save(state: tauri::State<'_, AppState>, data: String) -> Result<(), String> {
    let path = state.data_dir.join("library-copy.json");
    let tmp = state.data_dir.join("library-copy.json.tmp");
    std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

#[tauri::command]
fn library_copy_load(state: tauri::State<'_, AppState>) -> Option<String> {
    std::fs::read_to_string(state.data_dir.join("library-copy.json")).ok()
}

// ---- the song splitter ("Дорожки", stems.rs) --------------------------------------------

#[tauri::command]
fn stems_state(state: tauri::State<'_, AppState>) -> stems::StemsState {
    state.stems.state()
}

/// the one-time download of the model; progress goes to the page as `stems:model`
#[tauri::command]
async fn stems_download_model(app: AppHandle) -> Result<(), String> {
    let stems = app.state::<AppState>().stems.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let last = Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
        let report = |done: u64, total: u64| {
            let mut at = last.lock().unwrap();
            if at.elapsed() >= std::time::Duration::from_millis(250) || done >= total {
                *at = std::time::Instant::now();
                let _ = app.emit_to(MAIN, "stems:model", serde_json::json!({ "done": done, "total": total }));
            }
        };
        stems.download_models(&report)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// switch on: the networks are opened and stay in memory
#[tauri::command]
async fn stems_load(app: AppHandle) -> Result<(), String> {
    let stems = app.state::<AppState>().stems.clone();
    tauri::async_runtime::spawn_blocking(move || stems.load()).await.map_err(|e| e.to_string())?
}

/// switch off: the networks are dropped and what runs is stopped
#[tauri::command]
fn stems_unload(state: tauri::State<'_, AppState>) {
    state.stems.unload();
}

#[tauri::command]
fn stems_cancel(state: tauri::State<'_, AppState>) {
    state.stems.cancel();
}

#[tauri::command]
fn stems_meta(state: tauri::State<'_, AppState>, key: String) -> Option<stems::StemsMeta> {
    state.stems.meta(&key)
}

#[tauri::command]
fn stems_cache_clear(state: tauri::State<'_, AppState>) {
    state.stems.clear_cache();
}

/// splits a song: the body is its sound (16-bit stereo, 44.1 kHz), the headers carry the song's
/// key and the size the finished songs may take; progress goes to the page as `stems:progress`
#[tauri::command]
async fn stems_separate(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<stems::StemsMeta, String> {
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).map(|v| v.to_string());
    let key = header("x-stems-key").ok_or("нет ключа песни")?;
    let limit = header("x-stems-limit").and_then(|v| v.parse::<u64>().ok()).unwrap_or(2_000_000_000);
    let tauri::ipc::InvokeBody::Raw(pcm) = request.body() else { return Err("нужен звук песни".into()) };
    let pcm = pcm.clone();
    let stems = app.state::<AppState>().stems.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let last = Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
        let report = |share: f32| {
            let mut at = last.lock().unwrap();
            if at.elapsed() >= std::time::Duration::from_millis(250) || share >= 1.0 {
                *at = std::time::Instant::now();
                let _ = app.emit_to(MAIN, "stems:progress", serde_json::json!({ "key": key, "share": share }));
            }
        };
        let meta = stems.separate(&key, &pcm, &report)?;
        stems.trim_cache(limit, &key);
        Ok::<_, String>(meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// a web page in the system browser (the phone downloads a new APK this way)
#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    if !url.starts_with("https://github.com/Evire1337/evplayer/") {
        return Err("only EvPlayer's own releases".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn show_window(app: AppHandle) {
    show_main(&app);
}

// ---- songs kept offline ------------------------------------------------------------------

#[tauri::command]
fn offline_list(state: tauri::State<'_, AppState>) -> Vec<OfflineEntry> {
    state.offline.list()
}

/// keep one song; progress goes to the page as `offline:progress` (at most a few times a second)
#[tauri::command]
async fn offline_download(app: AppHandle, id: String, source: offline::Source) -> Result<OfflineEntry, String> {
    let offline = app.state::<AppState>().offline.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let last = Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
        let report = |done: u64, total: u64| {
            let mut at = last.lock().unwrap();
            if at.elapsed() >= std::time::Duration::from_millis(250) || (total > 0 && done >= total) {
                *at = std::time::Instant::now();
                let _ = app.emit_to(MAIN, "offline:progress", serde_json::json!({ "id": id, "done": done, "total": total }));
            }
        };
        offline.fetch(&id, &source, proxy::is_open_host, &report)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn offline_cancel(state: tauri::State<'_, AppState>, id: String) {
    state.offline.cancel(&id);
}

#[tauri::command]
fn offline_remove(state: tauri::State<'_, AppState>, ids: Vec<String>) {
    state.offline.remove(&ids);
}

#[tauri::command]
fn offline_clear(state: tauri::State<'_, AppState>) {
    state.offline.clear();
}

/// copies kept songs into a folder the person picks, as ordinary tagged files (desktop only:
/// phones have no folder picker here); None when the dialog is closed without a folder
#[tauri::command]
async fn offline_export(app: AppHandle, items: Vec<offline::ExportItem>) -> Result<Option<offline::ExportResult>, String> {
    #[cfg(desktop)]
    {
        let offline = app.state::<AppState>().offline.clone();
        let Some(folder) = app.dialog().file().blocking_pick_folder().and_then(|p| p.into_path().ok()) else { return Ok(None) };
        tauri::async_runtime::spawn_blocking(move || offline.export(&items, &folder).map(Some)).await.map_err(|e| e.to_string())?
    }
    #[cfg(mobile)]
    {
        let _ = (app, items);
        Err("Сохранение в папку пока есть только на компьютере".into())
    }
}

#[tauri::command]
fn offline_open_folder(app: AppHandle, state: tauri::State<'_, AppState>) {
    let _ = app.opener().open_path(state.offline.folder().to_string_lossy(), None::<&str>);
}

#[tauri::command]
fn local_list(state: tauri::State<'_, AppState>) -> Vec<LocalTrackRecord> {
    state.library.list()
}

fn add_paths(app: &AppHandle, paths: Vec<PathBuf>) -> AddResult {
    let state = app.state::<AppState>();
    let (result, folders) = state.library.add(&paths);
    if let Some(w) = state.watcher.lock().unwrap().as_ref() {
        for f in &folders {
            w.watch(f);
        }
    }
    result
}

#[tauri::command]
async fn local_pick(app: AppHandle, kind: String) -> Result<AddResult, String> {
    let dialog = app.dialog().file();
    let picked: Vec<PathBuf> = if kind == "folder" {
        #[cfg(desktop)]
        {
            dialog.blocking_pick_folder().and_then(|p| p.into_path().ok()).into_iter().collect()
        }
        // phones have no folder picker here; files are picked one by one
        #[cfg(mobile)]
        {
            let _ = dialog;
            Vec::new()
        }
    } else {
        dialog
            .add_filter("Audio", library::AUDIO_EXTENSIONS)
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| p.into_path().ok())
            .collect()
    };
    if picked.is_empty() {
        return Ok(AddResult { added: vec![], skipped: 0 });
    }
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || add_paths(&app2, picked)).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn local_add_paths(app: AppHandle, paths: Vec<String>) -> Result<AddResult, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || add_paths(&app, paths)).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn local_remove(state: tauri::State<'_, AppState>, ids: Vec<String>) {
    state.library.remove(&ids);
}

#[tauri::command]
fn local_reveal(app: AppHandle, state: tauri::State<'_, AppState>, id: String) {
    if let Some(r) = state.library.get(&id) {
        let _ = app.opener().reveal_item_in_dir(r.path);
    }
}

#[tauri::command]
fn local_update(state: tauri::State<'_, AppState>, id: String, patch: LocalTrackEdit) -> Option<LocalTrackRecord> {
    state.library.update(&id, patch)
}

#[tauri::command]
fn local_watched_folders(state: tauri::State<'_, AppState>) -> Vec<String> {
    state.library.folders()
}

#[tauri::command]
fn local_unwatch_folder(state: tauri::State<'_, AppState>, folder: String) {
    state.library.unwatch(&folder);
    if let Some(w) = state.watcher.lock().unwrap().as_ref() {
        w.unwatch(&folder);
    }
}

#[tauri::command]
async fn save_text(app: AppHandle, name: String, text: String) -> Result<bool, String> {
    let dir = app.path().document_dir().ok();
    let mut dialog = app.dialog().file().set_file_name(&name).add_filter("JSON", &["json"]);
    if let Some(d) = dir {
        dialog = dialog.set_directory(d);
    }
    let Some(path) = dialog.blocking_save_file().and_then(|p| p.into_path().ok()) else { return Ok(false) };
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    Ok(true)
}

/// a picture made by the page («Итоги года»), saved where the person chooses: the body is the
/// PNG, the header its suggested name. Phones put it into the gallery instead (MediaBridge.kt)
#[tauri::command]
async fn save_png(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<bool, String> {
    let name = request.headers().get("x-file-name").and_then(|v| v.to_str().ok()).unwrap_or("EvPlayer.png").to_string();
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else { return Err("нужна картинка".into()) };
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("это не PNG".into());
    }
    let mut dialog = app.dialog().file().set_file_name(&name).add_filter("PNG", &["png"]);
    if let Ok(dir) = app.path().picture_dir() {
        dialog = dialog.set_directory(dir);
    }
    let Some(path) = dialog.blocking_save_file().and_then(|p| p.into_path().ok()) else { return Ok(false) };
    std::fs::write(path, png).map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command]
async fn open_text(app: AppHandle, extensions: Vec<String>) -> Result<Vec<Value>, String> {
    let ext: Vec<&str> = extensions.iter().map(String::as_str).collect();
    let files = app.dialog().file().add_filter("Data", &ext).blocking_pick_files().unwrap_or_default();
    let mut out = Vec::new();
    for f in files {
        let Ok(path) = f.into_path() else { continue };
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        out.push(serde_json::json!({ "name": name, "text": text }));
    }
    Ok(out)
}

#[tauri::command]
fn tray_set_options(app: AppHandle, options: Value) {
    let tray = app.state::<Tray>();
    {
        let mut o = tray.options.lock().unwrap();
        if let Some(v) = options.get("closeToTray").and_then(Value::as_bool) {
            o.close_to_tray = v;
        }
        if let Some(v) = options.get("minimizeToTray").and_then(Value::as_bool) {
            o.minimize_to_tray = v;
        }
        if let Some(v) = options.get("locale").and_then(Value::as_str) {
            o.locale = Some(v.to_string());
        }
    }
    tray::rebuild(&app);
}

#[tauri::command]
fn tray_update(app: AppHandle, state: tray::TrayUpdate) {
    tray::update(&app, state);
}

/// Electron-style key names from the settings to the names the system hotkey library knows
pub fn accelerator(text: &str) -> String {
    text.split('+')
        .map(|part| match part {
            "," => "Comma",
            "." => "Period",
            "/" => "Slash",
            "\\" => "Backslash",
            ";" => "Semicolon",
            "'" => "Quote",
            "[" => "BracketLeft",
            "]" => "BracketRight",
            "-" => "Minus",
            "=" => "Equal",
            "`" => "Backquote",
            "MediaNextTrack" => "MediaTrackNext",
            "MediaPreviousTrack" => "MediaTrackPrevious",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[tauri::command]
fn set_global_shortcuts(app: AppHandle, map: BTreeMap<String, String>) -> Vec<String> {
    // phones have no system-wide keys
    #[cfg(mobile)]
    {
        let _ = (app, map);
        return Vec::new();
    }
    #[cfg(desktop)]
    set_desktop_shortcuts(app, map)
}

#[cfg(desktop)]
fn set_desktop_shortcuts(app: AppHandle, map: BTreeMap<String, String>) -> Vec<String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut failed = Vec::new();
    for (acc, action) in map {
        let ok = accelerator(&acc)
            .parse::<tauri_plugin_global_shortcut::Shortcut>()
            .ok()
            .map(|shortcut| {
                let action = action.clone();
                gs.on_shortcut(shortcut, move |app, _sc, event| {
                    if event.state != ShortcutState::Pressed {
                        return;
                    }
                    match action.as_str() {
                        "showWindow" => show_main(app),
                        "toggleOverlay" => app.state::<Overlay>().toggle(app),
                        other => send_command(app, other, None),
                    }
                })
                .is_ok()
            })
            .unwrap_or(false);
        if !ok {
            failed.push(acc);
        }
    }
    failed
}

#[tauri::command]
fn overlay_set_options(app: AppHandle, options: Value) {
    app.state::<Overlay>().set_options(&app, options);
}

#[tauri::command]
fn overlay_toggle(app: AppHandle) {
    app.state::<Overlay>().toggle(&app);
}

#[tauri::command]
fn overlay_hide(app: AppHandle) {
    app.state::<Overlay>().hide(&app);
}

#[tauri::command]
fn overlay_state(app: AppHandle, state: Value) {
    app.state::<Overlay>().send(&app, state);
}

#[tauri::command]
fn overlay_ready(app: AppHandle) {
    app.state::<Overlay>().resend(&app);
    let _ = app.emit_to(MAIN, "overlay:ready", ());
}

#[tauri::command]
fn overlay_command(app: AppHandle, action: String, value: Option<f64>) {
    match action.as_str() {
        "showWindow" => show_main(&app),
        _ => send_command(&app, &action, value),
    }
}

#[tauri::command]
async fn spotify_sign_in(app: AppHandle, client_id: String) -> Result<Value, String> {
    let opener = app.clone();
    let tokens = services::spotify_sign_in(client_id, move |url| {
        let _ = opener.opener().open_url(url, None::<&str>);
    })
    .await?;
    serde_json::to_value(tokens).map_err(|e| e.to_string())
}

#[tauri::command]
async fn spotify_refresh(client_id: String, refresh_token: String) -> Result<Value, String> {
    let tokens = services::spotify_refresh(client_id, refresh_token).await?;
    serde_json::to_value(tokens).map_err(|e| e.to_string())
}

#[tauri::command]
async fn soundcloud_sign_in(app: AppHandle, client_id: String, client_secret: String) -> Result<Value, String> {
    let opener = app.clone();
    let tokens = services::soundcloud_sign_in(client_id, client_secret, move |url| {
        let _ = opener.opener().open_url(url, None::<&str>);
    })
    .await?;
    serde_json::to_value(tokens).map_err(|e| e.to_string())
}

#[tauri::command]
async fn soundcloud_refresh(client_id: String, client_secret: String, refresh_token: String) -> Result<Value, String> {
    let tokens = services::soundcloud_refresh(client_id, client_secret, refresh_token).await?;
    serde_json::to_value(tokens).map_err(|e| e.to_string())
}

#[tauri::command]
fn discord_set(state: tauri::State<'_, AppState>, app_id: Option<String>) {
    state.discord.set_app_id(app_id);
}

#[tauri::command]
fn discord_update(state: tauri::State<'_, AppState>, presence: Option<discord::PresenceState>) {
    state.discord.update(presence);
}

#[tauri::command]
fn discord_status(state: tauri::State<'_, AppState>) -> discord::Status {
    state.discord.status()
}

/// the memory and processor time of the app's processes (the diagnostics page)
#[tauri::command]
async fn diagnostics_processes(app: AppHandle) -> Vec<diagnostics::ProcessInfo> {
    let kinds = diagnostics::webview_kinds(&app).await;
    let mut list = tauri::async_runtime::spawn_blocking(diagnostics::processes).await.unwrap_or_default();
    for p in &mut list {
        p.kind = kinds.get(&p.pid).cloned();
    }
    list
}

/// the link the app was started with (evplayer://jam/...), if any
#[tauri::command]
fn start_link(app: AppHandle) -> Option<String> {
    app.deep_link().get_current().ok().flatten()?.first().map(|u| u.to_string())
}

/// a friend's "Ask to join": let them in or turn them down
#[tauri::command]
fn discord_answer(state: tauri::State<'_, AppState>, user_id: String, accept: bool) {
    state.discord.answer(user_id, accept);
}

/// the saved state of the Electron version, read once on the first start of this one
#[tauri::command]
async fn migrate_electron(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<Option<BTreeMap<String, String>>, String> {
    let from = state.data_dir.clone();
    let scratch = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || migrate::read_electron_storage(&from, &scratch)).await.map_err(|e| e.to_string())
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
            soundcloud_client_id,
            cache_size,
            clear_cache,
            set_no_cache,
            open_data_folder,
            library_copy_save,
            stems_state,
            stems_download_model,
            stems_load,
            stems_unload,
            stems_cancel,
            stems_meta,
            stems_cache_clear,
            stems_separate,
            proxy_get,
            proxy_set,
            library_copy_load,
            show_window,
            open_url,
            local_list,
            offline_list,
            offline_download,
            offline_cancel,
            offline_remove,
            offline_clear,
            offline_open_folder,
            offline_export,
            local_pick,
            local_add_paths,
            local_remove,
            local_reveal,
            local_update,
            local_watched_folders,
            local_unwatch_folder,
            save_text,
            save_png,
            open_text,
            tray_set_options,
            tray_update,
            set_global_shortcuts,
            overlay_set_options,
            overlay_toggle,
            overlay_hide,
            overlay_state,
            overlay_ready,
            overlay_command,
            spotify_sign_in,
            spotify_refresh,
            soundcloud_sign_in,
            soundcloud_refresh,
            discord_set,
            discord_update,
            discord_status,
            discord_answer,
            start_link,
            diagnostics_processes,
            migrate_electron,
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
            let library = Library::new(dir.clone());
            let offline = Offline::new(&dir);
            let stems = stems::Stems::new(&dir);
            app.manage(AppState {
                data_dir: dir,
                library: library.clone(),
                offline: offline.clone(),
                stems: stems.clone(),
                watcher: Mutex::new(None),
                discord: discord::Discord::new(),
                minimized: Mutex::new(false),
                quitting: Mutex::new(false),
            });
            // "don't keep a cache": what the last run left behind goes before anything starts
            if no_cache_flag(&handle).exists() {
                clear_cache_dirs(&handle);
            }
            let media = media_server::MediaServer::start(library.clone(), offline.clone(), stems.clone()).map(|m| m.base).unwrap_or_default();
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

#[cfg(test)]
mod tests {
    #[test]
    fn accelerators() {
        assert_eq!(super::accelerator("Ctrl+Shift+L"), "Ctrl+Shift+L");
        assert_eq!(super::accelerator("Ctrl+,"), "Ctrl+Comma");
        assert_eq!(super::accelerator("MediaNextTrack"), "MediaTrackNext");
        for a in ["Ctrl+Shift+L", "Alt+Right", "MediaPlayPause", "Ctrl+num5", "F7", "Ctrl+Alt+Space"] {
            assert!(super::accelerator(a).parse::<tauri_plugin_global_shortcut::Shortcut>().is_ok(), "{a}");
        }
    }
}
