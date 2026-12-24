//! Songs kept offline, local files, saving and opening a file.

use super::*;

// ---- songs kept offline ------------------------------------------------------------------

#[tauri::command]
pub fn offline_list(state: tauri::State<'_, AppState>) -> Vec<OfflineEntry> {
    state.offline.list()
}

/// keep one song; progress goes to the page as `offline:progress` (at most a few times a second)
#[tauri::command]
pub async fn offline_download(app: AppHandle, id: String, source: offline::Source) -> Result<OfflineEntry, String> {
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
pub fn offline_cancel(state: tauri::State<'_, AppState>, id: String) {
    state.offline.cancel(&id);
}

#[tauri::command]
pub fn offline_remove(state: tauri::State<'_, AppState>, ids: Vec<String>) {
    state.offline.remove(&ids);
}

#[tauri::command]
pub fn offline_clear(state: tauri::State<'_, AppState>) {
    state.offline.clear();
}

/// copies kept songs into a folder the person picks, as ordinary tagged files (desktop only:
/// phones have no folder picker here); None when the dialog is closed without a folder
#[tauri::command]
pub async fn offline_export(app: AppHandle, items: Vec<offline::ExportItem>) -> Result<Option<offline::ExportResult>, String> {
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
pub fn offline_open_folder(app: AppHandle, state: tauri::State<'_, AppState>) {
    let _ = app.opener().open_path(state.offline.folder().to_string_lossy(), None::<&str>);
}

#[tauri::command]
pub fn local_list(state: tauri::State<'_, AppState>) -> Vec<LocalTrackRecord> {
    state.library.list()
}

pub fn add_paths(app: &AppHandle, paths: Vec<PathBuf>) -> AddResult {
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
pub async fn local_pick(app: AppHandle, kind: String) -> Result<AddResult, String> {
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
pub async fn local_add_paths(app: AppHandle, paths: Vec<String>) -> Result<AddResult, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || add_paths(&app, paths)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn local_remove(state: tauri::State<'_, AppState>, ids: Vec<String>) {
    state.library.remove(&ids);
}

#[tauri::command]
pub fn local_reveal(app: AppHandle, state: tauri::State<'_, AppState>, id: String) {
    if let Some(r) = state.library.get(&id) {
        let _ = app.opener().reveal_item_in_dir(r.path);
    }
}

#[tauri::command]
pub fn local_update(state: tauri::State<'_, AppState>, id: String, patch: LocalTrackEdit) -> Option<LocalTrackRecord> {
    state.library.update(&id, patch)
}

#[tauri::command]
pub fn local_watched_folders(state: tauri::State<'_, AppState>) -> Vec<String> {
    state.library.folders()
}

#[tauri::command]
pub fn local_unwatch_folder(state: tauri::State<'_, AppState>, folder: String) {
    state.library.unwatch(&folder);
    if let Some(w) = state.watcher.lock().unwrap().as_ref() {
        w.unwatch(&folder);
    }
}

#[tauri::command]
pub async fn save_text(app: AppHandle, name: String, text: String) -> Result<bool, String> {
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
pub async fn save_png(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<bool, String> {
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
pub async fn open_text(app: AppHandle, extensions: Vec<String>) -> Result<Vec<Value>, String> {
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
