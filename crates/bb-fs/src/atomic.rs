use crate::error::FsError;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::sleep;
use std::time::Duration;

static COPY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn create_copy_temp(parent: &Path) -> Result<(PathBuf, File), FsError> {
    for _ in 0..64 {
        let seq = COPY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".copy.{}.{seq}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(source) => return Err(FsError::DestinationIo { path, source }),
        }
    }
    Err(FsError::DestinationIo {
        path: parent.to_path_buf(),
        source: std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "Unable to allocate temporary file",
        ),
    })
}

/// Streams a file to a sibling temporary file and atomically replaces the target.
/// Source failures and destination failures are reported separately.
///
/// # Errors
/// Returns `UnreadableSourceAsset` for source reads and `DestinationIo` for writes.
pub fn atomic_copy_file(source_path: &Path, target_path: &Path) -> Result<u64, FsError> {
    let source_error = |err: std::io::Error| FsError::UnreadableSourceAsset {
        path: source_path.to_path_buf(),
        reason: err.to_string(),
    };
    let destination_error = |source| FsError::DestinationIo {
        path: target_path.to_path_buf(),
        source,
    };
    let mut source = File::open(source_path).map_err(source_error)?;
    let parent = target_path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(destination_error)?;
    let (temp, mut target) = create_copy_temp(parent)?;
    let result = (|| -> Result<u64, FsError> {
        let mut buffer = vec![0_u8; 64 * 1024];
        let mut total = 0;
        loop {
            let count = source.read(&mut buffer).map_err(source_error)?;
            if count == 0 {
                break;
            }
            target
                .write_all(&buffer[..count])
                .map_err(destination_error)?;
            total += count as u64;
        }
        target.sync_all().map_err(destination_error)?;
        Ok(total)
    })();
    drop(target);
    let result = result.and_then(|count| {
        atomic_rename_file(&temp, target_path).map_err(|err| match err {
            FsError::Io(source) => destination_error(source),
            other => other,
        })?;
        Ok(count)
    });
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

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
