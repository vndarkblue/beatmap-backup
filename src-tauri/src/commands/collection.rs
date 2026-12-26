use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::collection::{
    CollectionInfo, CollectionInput, CollectionSource, CollectionSyncOptions,
    CollectionSyncResultDto,
};
use bb_downloader::{DownloadError, OsuDirectClient};
use bb_fs::process::is_osu_process_running;
use bb_osu_db::collection_db::{
    write_stable_collections, StableCollection, StableCollectionDatabase,
};
use bb_sqlite::{
    clear_not_found_md5_resolutions, list_source_collections_with_counts,
    replace_source_collections, upsert_md5_resolution, Md5ResolutionEntry, Md5ResolutionStatus,
};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn get_collections(
    state: State<'_, AppState>,
    source: CollectionSource,
) -> Result<Vec<CollectionInfo>, IpcError> {
    let db_conn = state.db_conn.clone();
    let source_str = source.as_str().to_string();

    tokio::task::spawn_blocking(move || {
        let conn = db_conn.lock();
        let cols = list_source_collections_with_counts(&conn, &source_str)
            .map_err(|e| e.into_ipc_error())?;
        Ok(cols
            .into_iter()
            .map(|c| CollectionInfo {
                name: c.name,
                source,
                beatmap_count: c.md5_list.len(),
                beatmapset_count: c.beatmapset_count,
                missing_count: c.resolved_online_count + c.not_found_count + c.pending_count,
                resolved_online_count: c.resolved_online_count,
                not_found_count: c.not_found_count,
                pending_count: c.pending_count,
                resolved_online_md5s: c.resolved_online_md5s,
                not_found_md5s: c.not_found_md5s,
                pending_md5s: c.pending_md5s,
                md5_list: c.md5_list,
            })
            .collect())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
pub async fn save_stable_collections(
    state: State<'_, AppState>,
    osu_dir: String,
    collections: Vec<CollectionInput>,
) -> Result<(), IpcError> {
    let dir_path = PathBuf::from(&osu_dir);
    if !dir_path.exists() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            format!("osu!stable directory not found: {osu_dir}"),
        ));
    }

    let check = is_osu_process_running(Some(&dir_path)).map_err(|e| e.into_ipc_error())?;
    if check.running {
        return Err(IpcError::new(
            ErrorCode::OsuProcessRunning,
            "Cannot save collections while osu! is running. Please close osu! first.",
        ));
    }

    let db_conn = state.db_conn.clone();

    tokio::task::spawn_blocking(move || {
        let coll_path = dir_path.join("collection.db");
        let stable_collections: Vec<StableCollection> = collections
            .iter()
            .map(|c| StableCollection {
                name: c.name.clone(),
                beatmap_md5s: c.md5_list.clone(),
            })
            .collect();

        let db = StableCollectionDatabase {
            version: 20_250_108,
            collections: stable_collections,
        };

        write_stable_collections(&coll_path, &db, true).map_err(IntoIpcError::into_ipc_error)?;

        // Update local collection cache in SQLite
        let mut conn = db_conn.lock();
        let cols: Vec<_> = collections
            .into_iter()
            .map(|c| (c.name, c.md5_list))
            .collect();
        replace_source_collections(&mut conn, "stable", &cols).map_err(|e| e.into_ipc_error())?;
        Ok(())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

/// Serialized testability seam for `sync_missing_collection_maps` (`FR-01` / Q3).
///
/// # Errors
/// Returns `IpcError` on SQLite failure.
pub async fn sync_missing_collection_maps_with_lock(
    db_conn: Arc<parking_lot::Mutex<rusqlite::Connection>>,
    sync_lock: &tokio::sync::Mutex<()>,
    client: &OsuDirectClient,
    options: CollectionSyncOptions,
    request_delay: std::time::Duration,
) -> Result<CollectionSyncResultDto, IpcError> {
    use std::collections::BTreeSet;
    if options.sources.as_ref().is_some_and(Vec::is_empty)
        || options
            .selected_collection_keys
            .as_ref()
            .is_some_and(Vec::is_empty)
    {
        return Ok(CollectionSyncResultDto::default());
    }
    let _guard = sync_lock.lock().await;
    let (pending, missing_local_count) = {
        let conn = db_conn.lock();
        let mut pending = BTreeSet::new();
        let mut missing = BTreeSet::new();
        let mut not_found = BTreeSet::new();
        for source in [CollectionSource::Stable, CollectionSource::Lazer] {
            if options
                .sources
                .as_ref()
                .is_some_and(|sources| !sources.contains(&source))
            {
                continue;
            }
            let cols = list_source_collections_with_counts(&conn, source.as_str())
                .map_err(|e| e.into_ipc_error())?;
            for col in cols {
                if options
                    .selected_collection_keys
                    .as_ref()
                    .is_some_and(|keys| {
                        !keys.iter().any(|k| {
                            k == &format!("{}:{}", source.as_str(), col.name)
                                || k == &format!("both:{}", col.name)
                                || k == &col.name
                        })
                    })
                {
                    continue;
                }
                missing.extend(col.pending_md5s.iter().cloned());
                missing.extend(col.not_found_md5s.iter().cloned());
                missing.extend(col.resolved_online_md5s);
                pending.extend(col.pending_md5s);
                not_found.extend(col.not_found_md5s);
            }
        }
        if options.retry_not_found {
            let nfs: Vec<_> = not_found.into_iter().collect();
            clear_not_found_md5_resolutions(&conn, Some(&nfs)).map_err(|e| e.into_ipc_error())?;
            pending.extend(nfs);
        }
        (pending.into_iter().collect::<Vec<_>>(), missing.len())
    };
    let mut result = CollectionSyncResultDto {
        missing_local_count,
        ..Default::default()
    };
    for (index, md5) in pending.into_iter().enumerate() {
        if index > 0 && !request_delay.is_zero() {
            tokio::time::sleep(request_delay).await;
        }
        let entry = match client.resolve_md5(&md5).await {
            Ok(info) => {
                let set_id = info
                    .as_ref()
                    .and_then(|i| i.beatmap_set_id)
                    .filter(|id| *id > 0);
                let status = if set_id.is_some() {
                    result.resolved_count += 1;
                    Md5ResolutionStatus::Resolved
                } else {
                    result.not_found_count += 1;
                    Md5ResolutionStatus::NotFound
                };
                Md5ResolutionEntry {
                    md5,
                    status,
                    beatmapset_id: set_id,
                    beatmap_id: info.and_then(|i| i.beatmap_id),
                    checked_at: chrono::Utc::now().timestamp_millis(),
                }
            }
            Err(DownloadError::RateLimited { retry_after_ms, .. }) => {
                result.rate_limited = true;
                result.retry_after_ms = Some(retry_after_ms);
                break;
            }
            Err(_) => {
                result.failed_count += 1;
                continue;
            }
        };
        let conn = db_conn.lock();
        upsert_md5_resolution(&conn, &entry).map_err(|e| e.into_ipc_error())?;
    }
    Ok(result)
}

/// Convenience wrapper for isolated synchronization.
pub async fn sync_missing_collection_maps_with_client(
    db_conn: Arc<parking_lot::Mutex<rusqlite::Connection>>,
    client: &OsuDirectClient,
    options: CollectionSyncOptions,
    request_delay: std::time::Duration,
) -> Result<CollectionSyncResultDto, IpcError> {
    let lock = tokio::sync::Mutex::new(());
    sync_missing_collection_maps_with_lock(db_conn, &lock, client, options, request_delay).await
}

#[tauri::command]
#[specta::specta]
pub async fn sync_missing_collection_maps(
    state: State<'_, AppState>,
    options: Option<CollectionSyncOptions>,
) -> Result<CollectionSyncResultDto, IpcError> {
    sync_missing_collection_maps_with_lock(
        state.db_conn.clone(),
        &state.collection_sync_lock,
        &state.osu_direct,
        options.unwrap_or_default(),
        std::time::Duration::from_millis(150),
    )
    .await
}
