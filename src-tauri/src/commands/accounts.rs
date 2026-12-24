//! Signing in to services, Discord, diagnostics, the first start.

use super::*;

#[tauri::command]
pub async fn spotify_sign_in(app: AppHandle, client_id: String) -> Result<Value, String> {
    let opener = app.clone();
    let tokens = services::spotify_sign_in(client_id, move |url| {
        let _ = opener.opener().open_url(url, None::<&str>);
    })
    .await?;
    serde_json::to_value(tokens).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn spotify_refresh(client_id: String, refresh_token: String) -> Result<Value, String> {
    let tokens = services::spotify_refresh(client_id, refresh_token).await?;
    serde_json::to_value(tokens).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn soundcloud_sign_in(app: AppHandle, client_id: String, client_secret: String) -> Result<Value, String> {
    let opener = app.clone();
    let tokens = services::soundcloud_sign_in(client_id, client_secret, move |url| {
        let _ = opener.opener().open_url(url, None::<&str>);
    })
    .await?;
    serde_json::to_value(tokens).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn soundcloud_refresh(client_id: String, client_secret: String, refresh_token: String) -> Result<Value, String> {
    let tokens = services::soundcloud_refresh(client_id, client_secret, refresh_token).await?;
    serde_json::to_value(tokens).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn discord_set(state: tauri::State<'_, AppState>, app_id: Option<String>) {
    state.discord.set_app_id(app_id);
}

#[tauri::command]
pub fn discord_update(state: tauri::State<'_, AppState>, presence: Option<discord::PresenceState>) {
    state.discord.update(presence);
}

#[tauri::command]
pub fn discord_status(state: tauri::State<'_, AppState>) -> discord::Status {
    state.discord.status()
}

/// the memory and processor time of the app's processes (the diagnostics page)
#[tauri::command]
pub async fn diagnostics_processes(app: AppHandle) -> Vec<diagnostics::ProcessInfo> {
    let kinds = diagnostics::webview_kinds(&app).await;
    let mut list = tauri::async_runtime::spawn_blocking(diagnostics::processes).await.unwrap_or_default();
    for p in &mut list {
        p.kind = kinds.get(&p.pid).cloned();
    }
    list
}

/// the link the app was started with (evplayer://jam/...), if any
#[tauri::command]
pub fn start_link(app: AppHandle) -> Option<String> {
    app.deep_link().get_current().ok().flatten()?.first().map(|u| u.to_string())
}

/// a friend's "Ask to join": let them in or turn them down
#[tauri::command]
pub fn discord_answer(state: tauri::State<'_, AppState>, user_id: String, accept: bool) {
    state.discord.answer(user_id, accept);
}

/// the saved state of the Electron version, read once on the first start of this one
#[tauri::command]
pub async fn migrate_electron(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<Option<BTreeMap<String, String>>, String> {
    let from = state.data_dir.clone();
    let scratch = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || migrate::read_electron_storage(&from, &scratch)).await.map_err(|e| e.to_string())
}
