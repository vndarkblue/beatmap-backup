//! Source file modification (`mtime` + `size` + path-aware per-file v2) fingerprint tracking for automatic pre-backup SQLite refresh (`FR-05`).

use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::ClientSourceType;
use bb_core::models::settings::AppSettings;
use bb_osu_db::lazer_realm::resolve_lazer_storage_dir;
use bb_sqlite::{get_meta, set_meta};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::error::IntoIpcError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct FileStamp {
    mtime_ms: u64,
    size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SourceFingerprintV2 {
    source_dir: String,
    files: BTreeMap<String, Option<FileStamp>>,
}

fn meta_keys(prefix: &str) -> (String, String) {
    (
        format!("{prefix}_synced_mtime_ms"),
        format!("{prefix}_synced_size_bytes"),
    )
}

fn v2_meta_key(prefix: &str) -> String {
    format!("{prefix}_synced_fingerprint_v2")
}

fn normalize_source_dir(dir: &Path) -> String {
    let resolved = dunce::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let normalized = resolved.to_string_lossy().replace('\\', "/");
    let trimmed = normalized.trim_end_matches('/');
    #[cfg(windows)]
    {
        trimmed.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        trimmed.to_string()
    }
}

fn build_single_source_watched_files(
    client: ClientSourceType,
    settings: &AppSettings,
) -> Option<(String, Vec<(&'static str, PathBuf)>)> {
    match client {
        ClientSourceType::Stable => {
            let dir = settings
                .osu_stable_dir
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let root = Path::new(dir);
            let source_dir = normalize_source_dir(root);
            let mut files = Vec::with_capacity(3);
            for name in ["osu!.db", "collection.db", "scores.db"] {
                let path = bb_fs::resolve_case_insensitive_child(root, name)
                    .unwrap_or_else(|_| root.join(name));
                files.push((name, path));
            }
            Some((source_dir, files))
        }
        ClientSourceType::Lazer => {
            let dir = settings
                .osu_lazer_dir
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let resolved = resolve_lazer_storage_dir(Path::new(dir));
            let source_dir = normalize_source_dir(&resolved);
            let realm = bb_fs::resolve_case_insensitive_child(&resolved, "client.realm")
                .unwrap_or_else(|_| resolved.join("client.realm"));
            Some((source_dir, vec![("client.realm", realm)]))
        }
        ClientSourceType::Hybrid => None,
    }
}

fn read_file_stamp(file: &Path) -> Option<FileStamp> {
    let meta = std::fs::metadata(file).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .and_then(|dur| u64::try_from(dur.as_millis()).ok())
        .unwrap_or(0);
    Some(FileStamp {
        mtime_ms,
        size_bytes: meta.len(),
    })
}

fn compute_source_fingerprint_v2(
    client: ClientSourceType,
    settings: &AppSettings,
) -> Option<SourceFingerprintV2> {
    let (source_dir, watched) = build_single_source_watched_files(client, settings)?;
    let mut files = BTreeMap::new();
    for (logical_name, path) in watched {
        files.insert(logical_name.to_string(), read_file_stamp(&path));
    }
    Some(SourceFingerprintV2 { source_dir, files })
}

fn read_recorded_fingerprint_v2(
    conn: &rusqlite::Connection,
    prefix: &str,
) -> Option<SourceFingerprintV2> {
    get_meta(conn, &v2_meta_key(prefix))
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

/// Collects the authoritative on-disk database files watched for staleness for `client` (`FR-05`).
#[must_use]
pub(crate) fn collect_client_source_files(
    client: ClientSourceType,
    settings: &AppSettings,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if client == ClientSourceType::Stable || client == ClientSourceType::Hybrid {
        if let Some((_, stable_files)) =
            build_single_source_watched_files(ClientSourceType::Stable, settings)
        {
            files.extend(stable_files.into_iter().map(|(_, p)| p));
        }
    }
    if client == ClientSourceType::Lazer || client == ClientSourceType::Hybrid {
        if let Some((_, lazer_files)) =
            build_single_source_watched_files(ClientSourceType::Lazer, settings)
        {
            files.extend(lazer_files.into_iter().map(|(_, p)| p));
        }
    }
    files
}

/// Reads the previously recorded `(last_synced_mtime_ms, last_synced_size_bytes)` from SQLite `meta`.
#[must_use]
pub(crate) fn read_recorded_fingerprint(
    conn: &rusqlite::Connection,
    prefix: &str,
) -> (Option<u64>, Option<u64>) {
    let (mtime_key, size_key) = meta_keys(prefix);
    let mtime = get_meta(conn, &mtime_key)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<u64>().ok());
    let size = get_meta(conn, &size_key)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<u64>().ok());
    (mtime, size)
}

/// Computes `(max_mtime_ms, total_size_bytes)` across all existing source database files (`FR-05`).
#[must_use]
pub fn compute_source_fingerprint(files: &[PathBuf]) -> Option<(u64, u64)> {
    let mut found_any = false;
    let mut max_mtime_ms = 0u64;
    let mut total_size_bytes = 0u64;

    for file in files {
        let Ok(meta) = std::fs::metadata(file) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        found_any = true;
        total_size_bytes = total_size_bytes.saturating_add(meta.len());
        if let Ok(modified) = meta.modified() {
            if let Ok(dur) = modified.duration_since(UNIX_EPOCH) {
                if let Ok(ms) = u64::try_from(dur.as_millis()) {
                    if ms > max_mtime_ms {
                        max_mtime_ms = ms;
                    }
                }
            }
        }
    }

    found_any.then_some((max_mtime_ms, total_size_bytes))
}

fn is_single_source_dirty(
    conn: &rusqlite::Connection,
    prefix: &str,
    client: ClientSourceType,
    settings: &AppSettings,
) -> bool {
    let Some(cur_fp) = compute_source_fingerprint_v2(client, settings) else {
        return false;
    };

    if let Some(rec_fp) = read_recorded_fingerprint_v2(conn, prefix) {
        return cur_fp != rec_fp;
    }

    let (rec_mtime, rec_size) = read_recorded_fingerprint(conn, prefix);
    if rec_mtime.is_some() || rec_size.is_some() {
        return true;
    }

    cur_fp.files.values().any(Option::is_some)
}

/// Returns `true` if the target client source has never been synced or its on-disk files changed since last sync (`FR-05`).
#[must_use]
pub fn is_client_source_dirty(
    conn: &rusqlite::Connection,
    client: ClientSourceType,
    settings: &AppSettings,
) -> bool {
    match client {
        ClientSourceType::Stable => {
            is_single_source_dirty(conn, "stable", ClientSourceType::Stable, settings)
        }
        ClientSourceType::Lazer => {
            is_single_source_dirty(conn, "lazer", ClientSourceType::Lazer, settings)
        }
        ClientSourceType::Hybrid => {
            is_single_source_dirty(conn, "stable", ClientSourceType::Stable, settings)
                || is_single_source_dirty(conn, "lazer", ClientSourceType::Lazer, settings)
        }
    }
}

fn record_single_source_fingerprint(
    conn: &rusqlite::Connection,
    prefix: &str,
    client: ClientSourceType,
    settings: &AppSettings,
) -> Result<(), IpcError> {
    if let Some(v2) = compute_source_fingerprint_v2(client, settings) {
        let json = serde_json::to_string(&v2)
            .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?;
        set_meta(conn, &v2_meta_key(prefix), &json).map_err(|e| e.into_ipc_error())?;
    }

    let files = collect_client_source_files(client, settings);
    if let Some((mtime_ms, size_bytes)) = compute_source_fingerprint(&files) {
        let (mtime_key, size_key) = meta_keys(prefix);
        set_meta(conn, &mtime_key, &mtime_ms.to_string()).map_err(|e| e.into_ipc_error())?;
        set_meta(conn, &size_key, &size_bytes.to_string()).map_err(|e| e.into_ipc_error())?;
    }
    Ok(())
}

/// Persists the current on-disk `(mtime_ms, size_bytes)` and v2 per-file fingerprint for `client` into SQLite `meta` (`FR-05`).
///
/// # Errors
/// Returns `IpcError` if writing metadata to SQLite fails.
pub fn record_client_sync_fingerprint(
    conn: &rusqlite::Connection,
    client: ClientSourceType,
    settings: &AppSettings,
) -> Result<(), IpcError> {
    match client {
        ClientSourceType::Stable => {
            record_single_source_fingerprint(conn, "stable", ClientSourceType::Stable, settings)
        }
        ClientSourceType::Lazer => {
            record_single_source_fingerprint(conn, "lazer", ClientSourceType::Lazer, settings)
        }
        ClientSourceType::Hybrid => {
            record_single_source_fingerprint(conn, "stable", ClientSourceType::Stable, settings)?;
            record_single_source_fingerprint(conn, "lazer", ClientSourceType::Lazer, settings)
        }
    }
}
