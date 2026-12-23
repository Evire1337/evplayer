//! A small key-value store on disk, in the shape of the page's localStorage: each key
//! (`evplayer.library.v1`, ...) is a file holding the same JSON text the Tauri build kept
//! under that key. Writes are gathered and made a moment later on a thread of their own, each
//! through a temporary file and a rename, so a crash never leaves half a file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// changes are written this long after the last one (a drag in a list makes many)
const SAVE_AFTER: Duration = Duration::from_millis(700);

pub struct Kv {
    dir: PathBuf,
    values: Mutex<BTreeMap<String, String>>,
    dirty: Mutex<BTreeSet<String>>,
    wake: Condvar,
    /// a backup was put in place: nothing more is written until the program starts again
    frozen: AtomicBool,
    /// one writer at a time: on quit the last write waits for the one going on
    writing: Mutex<()>,
}

fn file_of(dir: &Path, key: &str) -> PathBuf {
    // keys are ours ("evplayer.x.v1"); anything else in them is replaced
    let safe: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect();
    dir.join(format!("{safe}.json"))
}

impl Kv {
    /// the store in `dir`, with what is saved there; `seed` gives the values for an empty store
    /// (or for one that asks for them `again`)
    pub fn open(dir: PathBuf, again: bool, seed: impl FnOnce() -> Option<BTreeMap<String, String>>) -> Arc<Self> {
        let _ = std::fs::create_dir_all(&dir);
        let mut values = BTreeMap::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let Some(key) = name.strip_suffix(".json") else { continue };
                if let Ok(text) = std::fs::read_to_string(e.path()) {
                    values.insert(key.to_string(), text);
                }
            }
        }
        let fresh = values.is_empty() || again;
        let me = Arc::new(Self { dir, values: Mutex::new(values), dirty: Mutex::new(BTreeSet::new()), wake: Condvar::new(), frozen: AtomicBool::new(false), writing: Mutex::new(()) });
        if fresh {
            if let Some(seeded) = seed() {
                for (k, v) in seeded {
                    me.set(&k, v);
                }
                me.flush();
            }
        }
        let saver = me.clone();
        let _ = std::thread::Builder::new().name("store".into()).spawn(move || saver.saver());
        me
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.values.lock().unwrap().get(key).cloned()
    }

    pub fn set(&self, key: &str, value: String) {
        if self.frozen.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut v = self.values.lock().unwrap();
            if v.get(key) == Some(&value) {
                return;
            }
            v.insert(key.to_string(), value);
        }
        self.dirty.lock().unwrap().insert(key.to_string());
        self.wake.notify_all();
    }

    pub fn remove(&self, key: &str) {
        if self.frozen.load(Ordering::Relaxed) {
            return;
        }
        self.values.lock().unwrap().remove(key);
        let _ = std::fs::remove_file(file_of(&self.dir, key));
    }

    /// how many bytes a key takes (Настройки → память)
    pub fn size(&self, key: &str) -> usize {
        self.values.lock().unwrap().get(key).map(|v| v.len()).unwrap_or(0)
    }

    /// every key and its text
    pub fn snapshot(&self) -> BTreeMap<String, String> {
        self.values.lock().unwrap().clone()
    }

    /// Every key starting with `prefix` is replaced by `new` and written at once (a backup put
    /// back). After that the store takes no writes: what the running program still holds in
    /// memory must not overwrite the backup, and the program starts again right after.
    pub fn replace_all(&self, prefix: &str, new: &BTreeMap<String, String>) {
        self.frozen.store(true, Ordering::Relaxed);
        self.dirty.lock().unwrap().clear();
        let mut values = self.values.lock().unwrap();
        let old: Vec<String> = values.keys().filter(|k| k.starts_with(prefix)).cloned().collect();
        for k in old {
            values.remove(&k);
            let _ = std::fs::remove_file(file_of(&self.dir, &k));
        }
        for (k, v) in new.iter().filter(|(k, _)| k.starts_with(prefix)) {
            let path = file_of(&self.dir, k);
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, v.as_bytes()).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
            values.insert(k.clone(), v.clone());
        }
    }

    /// write everything changed now (on quit)
    pub fn flush(&self) {
        if self.frozen.load(Ordering::Relaxed) {
            return;
        }
        let _one = self.writing.lock().unwrap();
        let keys: Vec<String> = std::mem::take(&mut *self.dirty.lock().unwrap()).into_iter().collect();
        for key in keys {
            let Some(value) = self.get(&key) else { continue };
            let path = file_of(&self.dir, &key);
            if let Err(e) = write_whole(&path, value.as_bytes()) {
                // a full disk, a file held by an antivirus: it is written with the next change
                eprintln!("[store] {key} was not saved: {e}");
                self.dirty.lock().unwrap().insert(key);
                std::thread::sleep(SAVE_AFTER);
            }
        }
    }

    /// a value that cannot be read is put aside (`<key>.json.bad`), not written over by the
    /// empty one the program starts with instead
    fn put_aside(&self, key: &str) {
        let path = file_of(&self.dir, key);
        let _ = std::fs::copy(&path, path.with_extension("json.bad"));
    }

    fn saver(self: Arc<Self>) {
        loop {
            {
                let mut dirty = self.dirty.lock().unwrap();
                while dirty.is_empty() {
                    dirty = self.wake.wait(dirty).unwrap();
                }
            }
            // more changes may follow right away: wait for a quiet moment
            std::thread::sleep(SAVE_AFTER);
            self.flush();
        }
    }
}

/// the whole file or nothing: written beside it, down on the disk, then put in its place
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("json.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// a zustand `persist` value: `{"state": …, "version": N}`
pub fn read_state<T: serde::de::DeserializeOwned>(kv: &Kv, key: &str) -> Option<T> {
    let text = kv.get(key)?;
    let read = serde_json::from_str::<serde_json::Value>(&text).and_then(|v| serde_json::from_value(v.get("state").cloned().unwrap_or(v)));
    read.map_err(|e| {
        eprintln!("[store] {key}: {e}");
        kv.put_aside(key);
    })
    .ok()
}

/// is this field of a `persist` value written there at all (whatever it holds)
pub fn has_field(kv: &Kv, key: &str, field: &str) -> bool {
    kv.get(key).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).is_some_and(|v| v.get("state").unwrap_or(&v).get(field).is_some())
}

pub fn write_state<T: serde::Serialize>(kv: &Kv, key: &str, state: &T, version: u32) {
    if let Ok(state) = serde_json::to_value(state) {
        let v = serde_json::json!({ "state": state, "version": version });
        kv.set(key, v.to_string());
    }
}

/// a plain JSON value (not wrapped by zustand)
pub fn read_plain<T: serde::de::DeserializeOwned>(kv: &Kv, key: &str) -> Option<T> {
    serde_json::from_str(&kv.get(key)?).ok()
}

pub fn write_plain<T: serde::Serialize>(kv: &Kv, key: &str, value: &T) {
    if let Ok(s) = serde_json::to_string(value) {
        kv.set(key, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_value_is_put_aside_before_anything_writes_over_it() {
        let dir = std::env::temp_dir().join(format!("evplayer-kv-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("evplayer.library.v1.json"), "{\"state\":{\"likes\":7}}").unwrap();
        let kv = Kv::open(dir.clone(), false, || None);
        assert!(read_state::<crate::store::state::Library>(&kv, "evplayer.library.v1").is_none());
        kv.set("evplayer.library.v1", "{}".into());
        kv.flush();
        assert_eq!(std::fs::read_to_string(dir.join("evplayer.library.v1.json.bad")).unwrap(), "{\"state\":{\"likes\":7}}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_values_between_runs_and_seeds_an_empty_store() {
        let dir = std::env::temp_dir().join(format!("evplayer-kv-test-{}", rand::random::<u32>()));
        {
            let kv = Kv::open(dir.clone(), false, || Some([("evplayer.a.v1".to_string(), r#"{"state":{"x":1},"version":0}"#.to_string())].into()));
            #[derive(serde::Deserialize, serde::Serialize)]
            struct S {
                x: i32,
            }
            let s: S = read_state(&kv, "evplayer.a.v1").unwrap();
            assert_eq!(s.x, 1);
            write_state(&kv, "evplayer.a.v1", &S { x: 2 }, 0);
            kv.flush();
        }
        // a second run reads the files, and the seed is not used again
        let kv = Kv::open(dir.clone(), false, || panic!("seeded twice"));
        assert!(kv.get("evplayer.a.v1").unwrap().contains("\"x\":2"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
