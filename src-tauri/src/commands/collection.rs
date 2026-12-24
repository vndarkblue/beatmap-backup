use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::collection::{
    CollectionInfo, CollectionInput, CollectionSource, CollectionSyncResultDto,
};
use bb_downloader::{DownloadError, OsuDirectClient};
use bb_fs::process::is_osu_process_running;
use bb_osu_db::collection_db::{
    write_stable_collections, StableCollection, StableCollectionDatabase,
};
use bb_sqlite::{resolve_missing_collection_maps, sync_collection_cache};
use std::path::PathBuf;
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
        let mut name_stmt = conn
            .prepare("SELECT DISTINCT collection_name FROM collection_map_cache WHERE collection_source = ? ORDER BY collection_name ASC")
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

        let names: Vec<String> = name_stmt
            .query_map([&source_str], |r| r.get(0))
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?
            .filter_map(Result::ok)
            .collect();

        let mut results = Vec::new();

        for name in names {
            // 1. Fetch MD5s
            let mut md5_stmt = conn
                .prepare("SELECT md5 FROM collection_map_cache WHERE collection_name = ? AND collection_source = ?")
                .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

            let md5_list: Vec<String> = md5_stmt
                .query_map([&name, &source_str], |r| r.get(0))
                .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?
                .filter_map(Result::ok)
                .collect();

            let beatmap_count = md5_list.len();

            // 2. Fetch distinct set count
            let placeholders = vec!["?"; md5_list.len()].join(", ");
            let set_sql = format!(
                "SELECT COUNT(DISTINCT beatmapset_id) FROM beatmaps WHERE md5 IN ({placeholders})"
            );
            let mut set_stmt = conn
                .prepare(&set_sql)
                .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

            let beatmapset_count: usize = set_stmt
                .query_row(
                    rusqlite::params_from_iter(md5_list.iter()),
                    |r| r.get(0),
                )
                .unwrap_or(0);

            // 3. Resolve missing maps
            let missing_maps = resolve_missing_collection_maps(&conn, &name, &source_str)
                .unwrap_or_default();

            results.push(CollectionInfo {
                name,
                source,
                beatmap_count,
                beatmapset_count,
                missing_count: missing_maps.len(),
                md5_list,
            });
        }

        Ok(results)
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
        let _ = conn.execute(
            "DELETE FROM collection_map_cache WHERE collection_source = 'stable'",
            [],
        );

        for c in collections {
            let _ = sync_collection_cache(&mut conn, &c.name, "stable", &c.md5_list);
        }

        Ok(())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
pub async fn sync_missing_collection_maps(
    state: State<'_, AppState>,
) -> Result<CollectionSyncResultDto, IpcError> {
    let db_conn = state.db_conn.clone();
    let missing_md5s: Vec<String> = tokio::task::spawn_blocking(move || {
        let conn = db_conn.lock();
        let mut stmt = conn
            .prepare(
                r"
                SELECT DISTINCT c.md5
                FROM collection_map_cache c
                LEFT JOIN beatmaps b ON b.md5 = c.md5
                WHERE b.md5 IS NULL
                ORDER BY c.md5 ASC
                ",
            )
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

        let list = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?
            .filter_map(Result::ok)
            .collect();
        Ok::<Vec<String>, IpcError>(list)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))??;

    let missing_local_count = missing_md5s.len();
    if missing_md5s.is_empty() {
        return Ok(CollectionSyncResultDto::default());
    }

    let client = OsuDirectClient::new();
    let mut resolved_count = 0usize;
    let mut not_found_count = 0usize;
    let mut failed_count = 0usize;
    let mut rate_limited = false;
    let mut retry_after_ms = None;

    for md5 in missing_md5s.into_iter().take(50) {
        match client.resolve_md5(&md5).await {
            Ok(Some(_)) => {
                resolved_count += 1;
            }
            Ok(None) => {
                not_found_count += 1;
            }
            Err(DownloadError::RateLimited {
                retry_after_ms: ms, ..
            }) => {
                rate_limited = true;
                retry_after_ms = Some(ms);
                break;
            }
            Err(_) => {
                failed_count += 1;
            }
        }
    }

    Ok(CollectionSyncResultDto {
        resolved_count,
        not_found_count,
        failed_count,
        missing_local_count,
        rate_limited,
        retry_after_ms,
    })
}
