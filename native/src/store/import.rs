//! Moving over from the Tauri build: its page kept everything (library, settings, history,
//! statistics, the equalizer) in WebView2's localStorage, a LevelDB folder under
//! %LOCALAPPDATA%\io.github.evire1337.evplayer. The values there are the same JSON the
//! native build writes (zustand's `{"state": …, "version": N}`), so they are read once, on
//! the first start, and written into the native store as they are. The folder is read from a
//! copy, so a Tauri build that is still running is not disturbed, and nothing is changed in it:
//! both builds can be used side by side.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::state::LIBRARY;

/// the page's origin in the Tauri build on Windows, as Chromium prefixes its keys
const ORIGINS: &[&[u8]] = &[b"_http://tauri.localhost\x00\x01", b"_https://tauri.localhost\x00\x01"];

/// where WebView2 keeps the Tauri build's page data
pub fn webview_storage_dir() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join("io.github.evire1337.evplayer").join("EBWebView").join("Default").join("Local Storage").join("leveldb"))
}

fn decode(value: &[u8]) -> Option<String> {
    let (&kind, rest) = value.split_first()?;
    match kind {
        // UTF-16LE
        0 => {
            let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16(&units).ok()
        }
        // Latin-1
        1 => Some(rest.iter().map(|&b| b as char).collect()),
        _ => None,
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == "LOCK" {
            continue;
        }
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), to.join(name))?;
        }
    }
    Ok(())
}

/// The same, tried for a while: right after an update the Tauri build may still be closing and
/// hold its files for a moment, and giving up then would look like a lost library
pub fn read_patiently(source: &Path, scratch: &Path, tries: u32, wait: std::time::Duration) -> Result<Option<BTreeMap<String, String>>, String> {
    let mut last = Ok(None);
    for n in 0..tries {
        if n > 0 {
            std::thread::sleep(wait);
        }
        last = read_webview_storage(source, scratch);
        if last.is_ok() {
            break;
        }
    }
    last
}

/// Every `evplayer.*` value of the Tauri build's page; nothing if it never ran here; an error
/// when its data is there and could not be read
pub fn read_webview_storage(source: &Path, scratch: &Path) -> Result<Option<BTreeMap<String, String>>, String> {
    if !source.is_dir() {
        return Ok(None);
    }
    let copy = scratch.join("webview-localstorage");
    let _ = std::fs::remove_dir_all(&copy);
    copy_dir(source, &copy).map_err(|e| e.to_string())?;
    let mut options = rusty_leveldb::Options::default();
    options.create_if_missing = false;
    let mut out = BTreeMap::new();
    {
        let mut db = rusty_leveldb::DB::open(&copy, options).map_err(|e| e.to_string())?;
        let mut iter = db.new_iter().map_err(|e| e.to_string())?;
        use rusty_leveldb::LdbIterator;
        while let Some((key, value)) = iter.next() {
            let Some(name) = ORIGINS.iter().find_map(|o| key.strip_prefix(*o)) else { continue };
            let (Ok(name), Some(value)) = (String::from_utf8(name.to_vec()), decode(&value)) else { continue };
            if name.starts_with("evplayer.") {
                out.insert(name, value);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&copy);
    Ok((!out.is_empty()).then_some(out))
}

/// The Tauri build also wrote likes and playlists to a file after every change, because the
/// page's storage reaches the disk with a delay: a like added just before the update may be only
/// there. The newer of the two is taken, as that build did at its own start, and the file alone
/// when the storage has no library (or could not be read)
pub fn with_newer_library(values: Option<BTreeMap<String, String>>, copy: Option<&str>) -> Option<BTreeMap<String, String>> {
    use serde_json::{json, Value};
    let Some(copy) = copy.and_then(|c| serde_json::from_str::<Value>(c).ok()) else { return values };
    let (Some(saved), true, true) = (copy["savedAt"].as_f64(), copy["likes"].is_array(), copy["playlists"].is_array()) else { return values };
    let mut values = values.unwrap_or_default();
    let mut library = values.get(LIBRARY).and_then(|l| serde_json::from_str::<Value>(l).ok()).filter(|l| l["state"].is_object()).unwrap_or_else(|| json!({ "state": {}, "version": 0 }));
    if library["state"]["likes"].is_array() && library["state"]["savedAt"].as_f64().unwrap_or(0.0) >= saved {
        return Some(values);
    }
    for key in ["likes", "playlists", "savedAt"] {
        library["state"][key] = copy[key].clone();
    }
    values.insert(LIBRARY.to_string(), library.to_string());
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn storage(library: &str) -> Option<BTreeMap<String, String>> {
        Some([(LIBRARY.to_string(), library.to_string()), ("evplayer.volume".to_string(), "0.5".to_string())].into())
    }

    fn likes(values: &Option<BTreeMap<String, String>>) -> serde_json::Value {
        serde_json::from_str::<serde_json::Value>(&values.as_ref().unwrap()[LIBRARY]).unwrap()["state"]["likes"].clone()
    }

    #[test]
    fn the_last_likes_come_from_the_file_when_the_storage_is_behind() {
        let copy = r#"{"savedAt":20,"likes":["new"],"playlists":[]}"#;
        let old = r#"{"state":{"likes":["old"],"playlists":[],"savedAt":10},"version":0}"#;
        let newer = r#"{"state":{"likes":["old"],"playlists":[],"savedAt":30},"version":0}"#;
        let unstamped = r#"{"state":{"likes":["old"],"playlists":[]},"version":0}"#;
        let taken = with_newer_library(storage(old), Some(copy));
        assert_eq!(likes(&taken), serde_json::json!(["new"]));
        assert_eq!(taken.unwrap()["evplayer.volume"], "0.5");
        assert_eq!(likes(&with_newer_library(storage(unstamped), Some(copy))), serde_json::json!(["new"]));
        assert_eq!(likes(&with_newer_library(storage(newer), Some(copy))), serde_json::json!(["old"]));
        // nothing but the file, a broken file, no file
        assert_eq!(likes(&with_newer_library(None, Some(copy))), serde_json::json!(["new"]));
        assert_eq!(with_newer_library(storage(old), Some("{\"savedAt\":9")), storage(old));
        assert_eq!(with_newer_library(storage(old), None), storage(old));
        assert_eq!(with_newer_library(None, None), None);
    }

    #[test]
    fn data_that_cannot_be_read_yet_is_an_error_and_not_an_empty_library() {
        let base = std::env::temp_dir().join(format!("evplayer-import-{}", std::process::id()));
        let (source, scratch) = (base.join("leveldb"), base.join("scratch"));
        assert_eq!(read_webview_storage(&source, &scratch), Ok(None));
        // the folder is there, its files are not whole
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("CURRENT"), "MANIFEST-000001\n").unwrap();
        assert!(read_patiently(&source, &scratch, 2, std::time::Duration::from_millis(1)).is_err());
        // whole again: read, with the page's own values only
        std::fs::remove_dir_all(&source).unwrap();
        let mut db = rusty_leveldb::DB::open(&source, rusty_leveldb::Options::default()).unwrap();
        db.put(b"_http://tauri.localhost\x00\x01evplayer.library.v1", b"\x01{\"state\":{}}").unwrap();
        db.put(b"_https://example.com\x00\x01evplayer.x", b"\x01no").unwrap();
        db.flush().unwrap();
        drop(db);
        let found = read_patiently(&source, &scratch, 1, std::time::Duration::ZERO).unwrap().unwrap();
        assert_eq!(found.into_iter().collect::<Vec<_>>(), vec![("evplayer.library.v1".to_string(), "{\"state\":{}}".to_string())]);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// on a computer with the Tauri build: its saved keys are found (names and sizes only)
    #[test]
    #[ignore]
    fn lists_the_real_profile() {
        let Some(dir) = webview_storage_dir() else { return };
        let scratch = std::env::temp_dir().join("evplayer-native-import-test");
        let found = read_webview_storage(&dir, &scratch).unwrap().expect("storage");
        for (k, v) in &found {
            println!("{k}: {} bytes", v.len());
        }
        assert!(found.contains_key("evplayer.settings.v1"));
    }

    fn shape(v: &serde_json::Value, depth: usize) -> String {
        match v {
            serde_json::Value::Object(m) if depth < 4 => format!("{{{}}}", m.iter().take(40).map(|(k, v)| format!("{}: {}", if k.contains(':') || k.len() > 24 { "<id>" } else { k }, shape(v, depth + 1))).collect::<Vec<_>>().join(", ")),
            serde_json::Value::Object(_) => "{…}".into(),
            serde_json::Value::Array(a) => format!("[{}; {}]", a.first().map(|x| shape(x, depth + 1)).unwrap_or_default(), a.len()),
            serde_json::Value::String(_) => "str".into(),
            serde_json::Value::Number(_) => "num".into(),
            serde_json::Value::Bool(_) => "bool".into(),
            serde_json::Value::Null => "null".into(),
        }
    }

    /// the shapes (names and kinds, no values) of what the Tauri build saved
    #[test]
    #[ignore]
    fn shapes_of_the_real_profile() {
        let Some(dir) = webview_storage_dir() else { return };
        let found = read_webview_storage(&dir, &std::env::temp_dir().join("evplayer-native-import-shape")).unwrap().unwrap();
        for (k, v) in &found {
            match serde_json::from_str::<serde_json::Value>(v) {
                Ok(j) => {
                    let mut s = shape(&j, 0);
                    s.truncate(1400);
                    println!("{k} => {s}")
                }
                Err(_) => println!("{k} => (not json) {} chars", v.len()),
            }
        }
    }
}
