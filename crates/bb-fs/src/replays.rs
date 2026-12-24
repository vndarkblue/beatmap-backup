use crate::error::FsError;
use std::fs;
use std::path::{Path, PathBuf};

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

    let replays_dir = stable_root.join("Replays");
    if replays_dir.is_dir() {
        candidate_dirs.push(replays_dir);
    } else {
        let lower = stable_root.join("replays");
        if lower.is_dir() {
            candidate_dirs.push(lower);
        }
    }

    let data_r = stable_root.join("Data").join("r");
    if data_r.is_dir() {
        candidate_dirs.push(data_r);
    } else {
        let lower = stable_root.join("data").join("r");
        if lower.is_dir() {
            candidate_dirs.push(lower);
        }
    }

    for dir in candidate_dirs {
        if !dir.is_dir() {
            continue;
        }

        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(err) => {
                tracing::warn!("Failed to read replay directory {}: {}", dir.display(), err);
                continue;
            }
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Some(ext) = path.extension() {
                    if ext.to_string_lossy().eq_ignore_ascii_case("osr") {
                        replays.push(path);
                    }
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
