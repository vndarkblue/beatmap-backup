use crate::error::FsError;
use crate::path_guards::resolve_case_insensitive_child;
use std::fs;
use std::path::{Path, PathBuf};

fn is_symlink_or_reparse_meta(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

/// Scans an osu!stable installation directory for `.osr` replay files.
///
/// Discovers replays across both standard locations:
/// 1. `<Stable>/Replays/` (manual saves and exports)
/// 2. `<Stable>/Data/r/` (auto-saved local scores, hidden folder on Windows)
///
/// # Errors
/// Returns `FsError` on unrecoverable filesystem error.
pub fn scan_stable_replays(stable_root: &Path) -> Result<Vec<PathBuf>, FsError> {
    let mut replays = Vec::new();

    let mut candidate_dirs = Vec::new();
    for rel in ["Replays", "Data/r"] {
        if let Ok(dir) = resolve_case_insensitive_child(stable_root, rel) {
            if let Ok(meta) = fs::symlink_metadata(&dir) {
                if !is_symlink_or_reparse_meta(&meta) && meta.is_dir() {
                    candidate_dirs.push(dir);
                }
            }
        }
    }

    for dir in candidate_dirs {
        let dir_canon = dunce::canonicalize(&dir).ok();
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(err) => {
                tracing::warn!("Failed to read replay directory {}: {}", dir.display(), err);
                continue;
            }
        };

        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if is_symlink_or_reparse_meta(&meta) || !meta.is_file() {
                continue;
            }
            if let Some(ref dc) = dir_canon {
                if !dunce::canonicalize(&path).is_ok_and(|p| p.starts_with(dc)) {
                    continue;
                }
            }
            if let Some(ext) = path.extension() {
                if ext.to_string_lossy().eq_ignore_ascii_case("osr") {
                    replays.push(path);
                }
            }
        }
    }

    replays.sort();
    replays.dedup();
    Ok(replays)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_scan_stable_replays() {
        let dir = tempdir().expect("tempdir failed");
        let root = dir.path();

        let replays_dir = root.join("Replays");
        let data_r_dir = root.join("Data").join("r");
        fs::create_dir_all(&replays_dir).unwrap();
        fs::create_dir_all(&data_r_dir).unwrap();

        fs::write(replays_dir.join("user_replay.osr"), b"test").unwrap();
        fs::write(replays_dir.join("not_a_replay.txt"), b"test").unwrap();
        fs::write(data_r_dir.join("auto_replay.OSR"), b"test").unwrap();

        let found = scan_stable_replays(root).expect("scan_stable_replays failed");
        assert_eq!(found.len(), 2);
    }
}
