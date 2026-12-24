use crate::error::DownloadError;
use bb_core::models::download::{DownloadStatus, QueueItem};
use bb_fs::atomic::atomic_write_file;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SNAPSHOT_VERSION: u32 = 2;

/// Serializable snapshot of the download queue state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSnapshot {
    pub version: u32,
    pub updated_at: i64,
    pub items: Vec<QueueItem>,
}

/// Atomically persists the current queue snapshot to disk using `atomic_write_file`.
///
/// # Errors
/// Returns `DownloadError` on serialization or disk write error.
pub fn save_queue_snapshot(path: &Path, items: &[QueueItem]) -> Result<(), DownloadError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));

    let snapshot = QueueSnapshot {
        version: SNAPSHOT_VERSION,
        updated_at: now,
        items: items.to_vec(),
    };

    let json_bytes = serde_json::to_vec_pretty(&snapshot)?;
    atomic_write_file(path, &json_bytes)?;
    Ok(())
}

/// Loads a persisted queue snapshot, resetting any `"downloading"` tasks back to `"queued"`.
///
/// Returns `Ok(None)` if the snapshot file does not exist.
///
/// # Errors
/// Returns `DownloadError` on read or JSON parse failure.
pub fn load_queue_snapshot_full(path: &Path) -> Result<Option<QueueSnapshot>, DownloadError> {
    if !path.exists() {
        return Ok(None);
    }

    let bytes = std::fs::read(path)?;
    let mut snapshot: QueueSnapshot = serde_json::from_slice(&bytes)?;

    for item in &mut snapshot.items {
        if item.status == DownloadStatus::Downloading {
            item.status = DownloadStatus::Queued;
            item.speed_bytes_per_sec = 0;
        }
    }

    Ok(Some(snapshot))
}

/// Loads a persisted queue snapshot items list, resetting any `"downloading"` tasks back to `"queued"`.
///
/// If file does not exist, returns `Ok(Vec::new())`.
///
/// # Errors
/// Returns `DownloadError` on read or JSON parse failure.
pub fn load_queue_snapshot(path: &Path) -> Result<Vec<QueueItem>, DownloadError> {
    Ok(load_queue_snapshot_full(path)?.map_or_else(Vec::new, |s| s.items))
}

/// Cleans up any leftover `*.osz.part` incomplete download files in the target directory.
///
/// # Errors
/// Returns `DownloadError` on filesystem read or removal error.
pub fn cleanup_leftover_part_files(dest_dir: &Path) -> Result<usize, DownloadError> {
    if !dest_dir.exists() {
        return Ok(0);
    }

    let mut removed_count = 0;
    for entry in std::fs::read_dir(dest_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() {
            if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
                if ext.eq_ignore_ascii_case("part") {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        let is_osz = Path::new(stem)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("osz"));
                        if is_osz {
                            let _ = std::fs::remove_file(&path);
                            removed_count += 1;
                        }
                    }
                }
            }
        }
    }

    Ok(removed_count)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use bb_core::models::download::MirrorId;
    use tempfile::tempdir;

    #[test]
    fn test_save_and_recover_queue_snapshot() {
        let dir = tempdir().unwrap();
        let snapshot_file = dir.path().join("download-queue.json");

        let items = vec![
            QueueItem {
                beatmapset_id: 101,
                title: "Test Map 1".to_string(),
                artist: "Test Artist".to_string(),
                creator: "Mapper".to_string(),
                status: DownloadStatus::Downloading,
                progress: 45.0,
                bytes_downloaded: 4500,
                total_bytes: 10000,
                speed_bytes_per_sec: 1000,
                current_mirror: Some(MirrorId::OsuDirect),
                retries: 0,
                error_message: None,
                queued_at: 1000,
                file_name: None,
                file_path: None,
                last_used_mirror: None,
            },
            QueueItem {
                beatmapset_id: 102,
                title: "Test Map 2".to_string(),
                artist: "Test Artist".to_string(),
                creator: "Mapper".to_string(),
                status: DownloadStatus::Completed,
                progress: 100.0,
                bytes_downloaded: 10000,
                total_bytes: 10000,
                speed_bytes_per_sec: 0,
                current_mirror: Some(MirrorId::Nerinyan),
                retries: 0,
                error_message: None,
                queued_at: 1001,
                file_name: None,
                file_path: None,
                last_used_mirror: None,
            },
        ];

        save_queue_snapshot(&snapshot_file, &items).unwrap();

        let loaded = load_queue_snapshot(&snapshot_file).unwrap();
        assert_eq!(loaded.len(), 2);
        // Item 101 must be reset from Downloading to Queued
        assert_eq!(loaded[0].status, DownloadStatus::Queued);
        assert_eq!(loaded[0].speed_bytes_per_sec, 0);
        // Item 102 must remain Completed
        assert_eq!(loaded[1].status, DownloadStatus::Completed);
    }

    #[test]
    fn test_cleanup_leftover_part_files() {
        let dir = tempdir().unwrap();
        let part1 = dir.path().join("123.osz.part");
        let part2 = dir.path().join("456.osz.part");
        let real_osz = dir.path().join("789.osz");
        let other_file = dir.path().join("readme.txt");

        std::fs::write(&part1, b"incomplete 1").unwrap();
        std::fs::write(&part2, b"incomplete 2").unwrap();
        std::fs::write(&real_osz, b"valid osz").unwrap();
        std::fs::write(&other_file, b"info").unwrap();

        let cleaned = cleanup_leftover_part_files(dir.path()).unwrap();
        assert_eq!(cleaned, 2);
        assert!(!part1.exists());
        assert!(!part2.exists());
        assert!(real_osz.exists());
        assert!(other_file.exists());
    }
}
