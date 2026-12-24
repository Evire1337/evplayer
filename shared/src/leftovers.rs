//! What features that are gone left on the disk. Up to 0.8.2 the player could split a song into
//! its parts: the model it downloaded (about 80 MB) and the finished songs (up to several GB)
//! stayed in the data folder, and nothing opens them any more.

use std::path::Path;

/// removes the splitter's model and finished songs, and nothing else of the data folder
fn remove_split_songs(data_dir: &Path) {
    let dir = data_dir.join("stems");
    for part in ["models", "cache"] {
        let _ = std::fs::remove_dir_all(dir.join(part));
    }
    // only an empty folder goes: a file someone else put there stays
    let _ = std::fs::remove_dir(&dir);
}

/// Called at start. There is something to do once; what could not be removed (a file still
/// open) is tried again next time. Gigabytes take a while, so the start does not wait for it.
pub fn remove_in_background(data_dir: &Path) {
    if !data_dir.join("stems").is_dir() {
        return;
    }
    let data_dir = data_dir.to_path_buf();
    std::thread::spawn(move || remove_split_songs(&data_dir));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn data_folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("evplayer-leftovers-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for file in ["stems/models/vocals.fp16.onnx", "stems/cache/a1b2/vocals.wav", "stems/cache/a1b2/meta.json"] {
            write(&dir, file);
        }
        dir
    }

    fn write(dir: &Path, file: &str) {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }

    #[test]
    fn removes_the_model_and_split_songs_and_nothing_else() {
        let dir = data_folder("all");
        let kept = ["library-copy.json", "local/index.json", "offline/song.m4a", "offline/stems/cache/song.m4a", "native/models/a.json", "cache/b", "models/c"];
        for file in kept {
            write(&dir, file);
        }
        remove_split_songs(&dir);
        assert!(!dir.join("stems").exists());
        for file in kept {
            assert!(dir.join(file).is_file(), "{file} was removed");
        }
        // nothing left to do: the next start is quiet
        remove_split_songs(&dir);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_the_splitter_did_not_write_stays() {
        let dir = data_folder("foreign");
        write(&dir, "stems/mine.txt");
        remove_split_songs(&dir);
        assert!(dir.join("stems/mine.txt").is_file());
        assert!(!dir.join("stems/models").exists() && !dir.join("stems/cache").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
