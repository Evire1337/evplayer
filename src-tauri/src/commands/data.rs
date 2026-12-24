//! What the page asks about the program's own data: caches, the copy of the library, Last.fm,
//! the proxy, opening links and folders.

use super::*;

#[tauri::command]
pub async fn soundcloud_client_id(state: tauri::State<'_, AppState>, force: bool) -> Result<String, String> {
    services::soundcloud_client_id(state.data_dir.clone(), force).await
}

pub fn dir_size(path: &std::path::Path) -> u64 {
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
pub fn no_cache_flag(app: &AppHandle) -> PathBuf {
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

pub fn clear_cache_dirs(app: &AppHandle) {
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
pub fn set_no_cache(app: AppHandle, on: bool) {
    let flag = no_cache_flag(&app);
    let _ = std::fs::create_dir_all(data_dir(&app));
    let _ = if on { std::fs::write(&flag, b"1") } else { std::fs::remove_file(&flag) };
    if on {
        clear_cache_dirs(&app);
    }
}

pub fn cache_dirs(app: &AppHandle) -> Vec<PathBuf> {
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
pub fn cache_size(app: AppHandle) -> Value {
    let total: u64 = cache_dirs(&app).iter().map(|d| dir_size(d)).sum();
    serde_json::json!({ "cache": total })
}

#[tauri::command]
pub fn clear_cache(app: AppHandle) {
    clear_cache_dirs(&app);
}

#[tauri::command]
pub fn open_data_folder(app: AppHandle, state: tauri::State<'_, AppState>) {
    let _ = app.opener().open_path(state.data_dir.to_string_lossy(), None::<&str>);
}

/// A second copy of likes and playlists next to the program's data. The page keeps them in
/// the browser storage, which the system writes to disk with a delay: a program that is
/// closed, updated or killed right after a change can lose the change. The file is written
/// at once and is what the page falls back to when the storage turns out older.
// ---- Last.fm (shared/src/lastfm.rs) ------------------------------------------------------

#[tauri::command]
pub fn lastfm_status(state: tauri::State<'_, AppState>) -> lastfm::Status {
    state.lastfm.status()
}

#[tauri::command]
pub fn lastfm_set_keys(state: tauri::State<'_, AppState>, api_key: String, secret: String) -> Result<(), String> {
    state.lastfm.set_keys(&api_key, &secret)
}

/// Last.fm asks in the system browser; the page looks at the status meanwhile
#[tauri::command]
pub fn lastfm_sign_in(app: AppHandle, state: tauri::State<'_, AppState>) {
    state.lastfm.sign_in(move |url| {
        let _ = app.opener().open_url(url, None::<&str>);
    });
}

#[tauri::command]
pub fn lastfm_sign_out(state: tauri::State<'_, AppState>) {
    state.lastfm.sign_out();
}

#[tauri::command]
pub fn lastfm_playing(state: tauri::State<'_, AppState>, song: lastfm::Song) {
    state.lastfm.playing(song);
}

#[tauri::command]
pub fn lastfm_heard(state: tauri::State<'_, AppState>, song: lastfm::Song, ago_ms: f64) {
    state.lastfm.heard(song, std::time::Duration::from_millis(ago_ms.max(0.0) as u64));
}

/// the proxy address saved for the next start ("" when none)
#[tauri::command]
pub fn proxy_get(state: tauri::State<'_, AppState>) -> String {
    userproxy::saved(&state.data_dir)
}

/// saves a proxy address ("" removes it); it is used from the next start
#[tauri::command]
pub fn proxy_set(state: tauri::State<'_, AppState>, address: String) -> Result<(), String> {
    userproxy::save(&state.data_dir, &address)
}

#[tauri::command]
pub fn library_copy_save(state: tauri::State<'_, AppState>, data: String) -> Result<(), String> {
    let path = state.data_dir.join("library-copy.json");
    let tmp = state.data_dir.join("library-copy.json.tmp");
    std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn library_copy_load(state: tauri::State<'_, AppState>) -> Option<String> {
    std::fs::read_to_string(state.data_dir.join("library-copy.json")).ok()
}

/// a web page in the system browser (the phone downloads a new APK this way)
#[tauri::command]
pub fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    if !url.starts_with("https://github.com/Evire1337/evplayer/") {
        return Err("only EvPlayer's own releases".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn show_window(app: AppHandle) {
    show_main(&app);
}
