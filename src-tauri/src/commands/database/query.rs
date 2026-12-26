use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::filter::{BeatmapFilterQuery, PaginatedBeatmapSets, PaginatedBeatmaps};
use bb_sqlite::{filter_beatmaps as sqlite_filter_beatmaps, filter_beatmapsets as sqlite_filter};
use tauri::State;

/// Queries all matching unique beatmapset IDs without pagination limits (`FR-02`).
///
/// # Errors
/// Returns `IpcError` on SQLite query failure.
pub fn query_all_filtered_beatmapset_ids(
    conn: &rusqlite::Connection,
    query: &BeatmapFilterQuery,
) -> Result<Vec<i64>, IpcError> {
    bb_sqlite::get_filtered_beatmapset_ids(conn, query).map_err(|e| e.into_ipc_error())
}

#[tauri::command]
#[specta::specta]
pub async fn get_filtered_beatmapset_ids(
    state: State<'_, AppState>,
    query: BeatmapFilterQuery,
) -> Result<Vec<i64>, IpcError> {
    let db_conn = state.db_conn.clone();
    tokio::task::spawn_blocking(move || {
        let conn = db_conn.lock();
        query_all_filtered_beatmapset_ids(&conn, &query)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
pub async fn filter_beatmaps(
    state: State<'_, AppState>,
    query: BeatmapFilterQuery,
) -> Result<PaginatedBeatmaps, IpcError> {
    let db_conn = state.db_conn.clone();
    tokio::task::spawn_blocking(move || {
        let conn = db_conn.lock();
        sqlite_filter_beatmaps(&conn, &query).map_err(|e| e.into_ipc_error())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
pub async fn filter_beatmapsets(
    state: State<'_, AppState>,
    query: BeatmapFilterQuery,
) -> Result<PaginatedBeatmapSets, IpcError> {
    let db_conn = state.db_conn.clone();
    tokio::task::spawn_blocking(move || {
        let conn = db_conn.lock();
        sqlite_filter(&conn, &query).map_err(|e| e.into_ipc_error())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
pub async fn clear_database(state: State<'_, AppState>) -> Result<(), IpcError> {
    let db_conn = state.db_conn.clone();
    tokio::task::spawn_blocking(move || {
        let conn = db_conn.lock();
        conn.execute_batch(
            "DELETE FROM scores;
             DELETE FROM skins;
             DELETE FROM collection_map_cache;
             DELETE FROM collection_catalog;
             DELETE FROM md5_resolution_cache;
             DELETE FROM beatmaps;
             DELETE FROM beatmapsets;
             DELETE FROM meta WHERE key != 'schema_version';
             VACUUM;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )
        .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        Ok(())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
