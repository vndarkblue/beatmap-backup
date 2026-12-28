//! Source file modification (`mtime` + `size`) fingerprint tracking for automatic pre-backup SQLite refresh (`FR-05`).

use bb_core::error::IpcError;
use bb_core::models::backup::ClientSourceType;
use bb_core::models::settings::AppSettings;
use bb_osu_db::lazer_realm::resolve_lazer_storage_dir;
use bb_sqlite::{get_meta, set_meta};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::error::IntoIpcError;

fn meta_keys(prefix: &str) -> (String, String) {
    (
        format!("{prefix}_synced_mtime_ms"),
        format!("{prefix}_synced_size_bytes"),
    )
}

/// Collects the authoritative on-disk database files watched for staleness for `client` (`FR-05`).
#[must_use]
pub(crate) fn collect_client_source_files(
    client: ClientSourceType,
    settings: &AppSettings,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if client == ClientSourceType::Stable || client == ClientSourceType::Hybrid {
        if let Some(ref dir) = settings.osu_stable_dir {
            if !dir.trim().is_empty() {
                let root = Path::new(dir);
                for name in ["osu!.db", "collection.db", "scores.db"] {
                    if let Ok(resolved) = bb_fs::resolve_case_insensitive_child(root, name) {
                        files.push(resolved);
                    }
                }
            }
        }
    }
    if client == ClientSourceType::Lazer || client == ClientSourceType::Hybrid {
        if let Some(ref dir) = settings.osu_lazer_dir {
            if !dir.trim().is_empty() {
                let resolved = resolve_lazer_storage_dir(Path::new(dir));
                files.push(resolved.join("client.realm"));
            }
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
    let files = collect_client_source_files(client, settings);
    let Some((cur_mtime, cur_size)) = compute_source_fingerprint(&files) else {
        return false;
    };
    let (rec_mtime, rec_size) = read_recorded_fingerprint(conn, prefix);
    (rec_mtime, rec_size) != (Some(cur_mtime), Some(cur_size))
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
    let files = collect_client_source_files(client, settings);
    if let Some((mtime_ms, size_bytes)) = compute_source_fingerprint(&files) {
        let (mtime_key, size_key) = meta_keys(prefix);
        set_meta(conn, &mtime_key, &mtime_ms.to_string()).map_err(|e| e.into_ipc_error())?;
        set_meta(conn, &size_key, &size_bytes.to_string()).map_err(|e| e.into_ipc_error())?;
    }
    Ok(())
}

/// Persists the current on-disk `(mtime_ms, size_bytes)` fingerprint for `client` into SQLite `meta` (`FR-05`).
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
