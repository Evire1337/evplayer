//! The tray, system-wide keys and the mini player's window.

use super::*;

#[tauri::command]
pub fn tray_set_options(app: AppHandle, options: Value) {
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
pub fn tray_update(app: AppHandle, state: tray::TrayUpdate) {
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
pub fn set_global_shortcuts(app: AppHandle, map: BTreeMap<String, String>) -> Vec<String> {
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
pub fn set_desktop_shortcuts(app: AppHandle, map: BTreeMap<String, String>) -> Vec<String> {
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
pub fn overlay_set_options(app: AppHandle, options: Value) {
    app.state::<Overlay>().set_options(&app, options);
}

#[tauri::command]
pub fn overlay_toggle(app: AppHandle) {
    app.state::<Overlay>().toggle(&app);
}

#[tauri::command]
pub fn overlay_hide(app: AppHandle) {
    app.state::<Overlay>().hide(&app);
}

#[tauri::command]
pub fn overlay_state(app: AppHandle, state: Value) {
    app.state::<Overlay>().send(&app, state);
}

#[tauri::command]
pub fn overlay_ready(app: AppHandle) {
    app.state::<Overlay>().resend(&app);
    let _ = app.emit_to(MAIN, "overlay:ready", ());
}

#[tauri::command]
pub fn overlay_command(app: AppHandle, action: String, value: Option<f64>) {
    match action.as_str() {
        "showWindow" => show_main(&app),
        _ => send_command(&app, &action, value),
    }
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
