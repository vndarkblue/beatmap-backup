use super::query_helpers::{append_collection_where_clause, append_source_where_clause};
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{BackupEstimateDto, BackupEstimateOptions};
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn estimate_backup(
    state: State<'_, AppState>,
    options: BackupEstimateOptions,
) -> Result<BackupEstimateDto, IpcError> {
    let db_conn = state.db_conn.clone();
    let settings = state.settings.read().clone();

    tokio::task::spawn_blocking(move || {
        let conn = db_conn.lock();
        let mut where_clauses = Vec::new();
        let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();

        if !append_source_where_clause(
            Some(options.stable),
            Some(options.lazer),
            &mut where_clauses,
        ) {
            return Ok(BackupEstimateDto::default());
        }

        if options.backup_by_collection {
            if let Some(ref keys) = options.selected_collections {
                if !append_collection_where_clause(keys, &mut where_clauses, &mut params_vec) {
                    return Ok(BackupEstimateDto::default());
                }
            }
        }

        let where_sql = if where_clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", where_clauses.join(" AND "))
        };

        let sql = format!(
            "SELECT s.id, EXISTS (SELECT 1 FROM beatmaps b WHERE b.beatmapset_id = s.id AND b.id <= 0), (SELECT COUNT(*) FROM beatmaps b WHERE b.beatmapset_id = s.id) FROM beatmapsets s {where_sql}"
        );
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

        let rows = stmt
            .query_map(rusqlite::params_from_iter(params_vec.iter()), |r| {
                let id: i64 = r.get(0)?;
                let has_local_diff: bool = r.get(1)?;
                let diff_count: i64 = r.get(2)?;
                Ok((id, has_local_diff, diff_count.max(0) as u64))
            })
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

        let mut online_count = 0usize;
        let mut online_diff_count = 0u64;
        let mut local_count = 0usize;

        for row in rows.flatten() {
            let (id, has_local_diff, diff_count) = row;
            if id > 0 {
                online_count += 1;
                online_diff_count += diff_count;
            }
            if id <= 0 || has_local_diff {
                local_count += 1;
            }
        }

        let _ = settings;
        let mut online_bytes = 0u64;
        let mut local_bytes = 0u64;
        if options.backup_online_ids {
            online_bytes = (online_count as u64) * 240 + online_diff_count * 240 + 512;
        }
        if options.backup_local_beatmaps {
            local_bytes = (local_count as u64) * 12 * 1024 * 1024;
        }
        let estimated_bytes = online_bytes + local_bytes;

        Ok(BackupEstimateDto {
            count: online_count,
            local_count,
            estimated_bytes,
            online_bytes: Some(online_bytes),
            local_bytes: Some(local_bytes),
        })
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
