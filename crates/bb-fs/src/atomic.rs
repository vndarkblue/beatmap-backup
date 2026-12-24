use crate::error::FsError;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

/// Atomically writes content to `target_path` via a temporary sibling file and atomic rename.
///
/// Ensures crash-consistency, filesystem sync (`FlushFileBuffers` on Windows / `fsync` on Unix),
/// and automatic retry handling for Windows antivirus file locking (`ERROR_ACCESS_DENIED` / `ERROR_SHARING_VIOLATION`).
///
/// # Errors
/// Returns `FsError::Io` if write, sync, or atomic rename fails.
pub fn atomic_write_file(target_path: &Path, content: &[u8]) -> Result<(), FsError> {
    let parent_dir = target_path.parent().unwrap_or_else(|| Path::new("."));
    if !parent_dir.exists() {
        fs::create_dir_all(parent_dir)?;
    }

    let file_stem = target_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");

    // Generate random hex suffix using time ticks and process ID
    let random_id = format!(
        "{:x}{:x}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let temp_path = parent_dir.join(format!("{file_stem}.{random_id}.tmp"));

    let write_res = (|| -> Result<(), FsError> {
        {
            let mut file = File::create(&temp_path)?;
            file.write_all(content)?;
            file.sync_all()?;
        } // File handle dropped and closed here (critical on Windows before rename)

        atomic_rename_file(&temp_path, target_path)
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&temp_path);
    }

    write_res
}

/// Atomically renames `temp_path` to `target_path`, retrying up to 3 times with backoff on Windows.
///
/// # Errors
/// Returns `FsError::Io` if rename fails after 3 attempts.
pub fn atomic_rename_file(temp_path: &Path, target_path: &Path) -> Result<(), FsError> {
    let mut retries = 0;
    loop {
        match fs::rename(temp_path, target_path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                retries += 1;
                if retries >= 3 {
                    return Err(FsError::Io(err));
                }
                // Retry with backoff for Windows file lock contention
                sleep(Duration::from_millis(50));
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_atomic_write_file_success() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("atomic_test.txt");

        atomic_write_file(&target, b"Hello Atomic World!").unwrap();

        assert!(target.exists());
        let content = fs::read_to_string(&target).unwrap();
        assert_eq!(content, "Hello Atomic World!");
    }

    #[test]
    fn test_atomic_write_overwrite() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("overwrite.txt");

        atomic_write_file(&target, b"Version 1").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "Version 1");

        atomic_write_file(&target, b"Version 2").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "Version 2");
    }
}
