use super::query_helpers::{
    append_collection_where_clause, append_source_where_clause,
    resolve_collection_missing_online_set_ids,
};
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{BackupEstimateDto, BackupEstimateOptions};
use bb_core::models::settings::AppSettings;
use std::collections::HashSet;
use std::path::Path;
use tauri::State;

fn build_estimate_where_clause(
    options: &BackupEstimateOptions,
) -> Option<(String, Vec<rusqlite::types::Value>)> {
    let mut where_clauses = Vec::new();
    let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();

    if !append_source_where_clause(
        Some(options.stable),
        Some(options.lazer),
        &mut where_clauses,
    ) {
        return None;
    }

    if let Some(ref set_ids) = options.selected_set_ids {
        if set_ids.is_empty() {
            return None;
        }
        let placeholders = vec!["?"; set_ids.len()].join(", ");
        where_clauses.push(format!("s.id IN ({placeholders})"));
        for id in set_ids {
            params_vec.push(rusqlite::types::Value::Integer(*id));
        }
    }

    if options.backup_by_collection {
        if let Some(ref keys) = options.selected_collections {
            if !append_collection_where_clause(keys, &mut where_clauses, &mut params_vec) {
                return None;
            }
        }
    }

    let where_sql = if where_clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", where_clauses.join(" AND "))
    };
    Some((where_sql, params_vec))
}

fn resolve_row_disk_bytes(
    disk_size: Option<u64>,
    data_source: &str,
    folder_name: &str,
    stable_songs_root: Option<&Path>,
) -> u64 {
    disk_size.unwrap_or_else(|| {
        let is_stable = data_source == "osu_db" || data_source == "local_scan";
        if is_stable && !folder_name.trim().is_empty() {
            stable_songs_root
                .and_then(|root| bb_fs::resolve_case_insensitive_child(root, folder_name).ok())
                .filter(|p| p.is_dir())
                .map_or(0, |p| bb_fs::sum_directory_files_bytes(&p))
        } else {
            0
        }
    })
}

/// Pure backup estimator detached from `tauri::State` for direct integration testing (`FR-04`).
///
/// Uses real on-disk byte counts stored in `beatmapsets.disk_size_bytes` (with case-insensitive
/// Stable `Songs/` fallback when `NULL`; Lazer `NULL` returns `0` without spawning the `.NET` sidecar).
///
/// # Errors
/// Returns `IpcError` on SQLite query failure.
pub fn compute_backup_estimate(
    conn: &rusqlite::Connection,
    settings: &AppSettings,
    options: &BackupEstimateOptions,
) -> Result<BackupEstimateDto, IpcError> {
    let Some((where_sql, params_vec)) = build_estimate_where_clause(options) else {
        return Ok(BackupEstimateDto::default());
    };

    let sql = format!(
        "SELECT s.id, \
                EXISTS (SELECT 1 FROM beatmaps b WHERE b.beatmapset_id = s.id AND b.id <= 0), \
                (SELECT COUNT(*) FROM beatmaps b WHERE b.beatmapset_id = s.id), \
                s.disk_size_bytes, \
                s.folder_name, \
                s.data_source \
         FROM beatmapsets s {where_sql}"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

    let rows = stmt
        .query_map(rusqlite::params_from_iter(params_vec.iter()), |r| {
            let id: i64 = r.get(0)?;
            let has_local_diff: bool = r.get(1)?;
            let diff_count: i64 = r.get(2)?;
            let disk_size: Option<i64> = r.get(3)?;
            let folder_name: String = r.get::<_, Option<String>>(4)?.unwrap_or_default();
            let data_source: String = r.get::<_, Option<String>>(5)?.unwrap_or_default();
            Ok((
                id,
                has_local_diff,
                u64::try_from(diff_count.max(0)).unwrap_or(0),
                disk_size.and_then(|v| u64::try_from(v).ok()),
                folder_name,
                data_source,
            ))
        })
        .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

    let stable_songs_root = settings
        .osu_stable_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(|dir| bb_fs::resolve_case_insensitive_child(Path::new(dir), "Songs").ok());

    let mut online_count = 0usize;
    let mut online_diff_count = 0u64;
    let mut local_count = 0usize;
    let mut local_bytes = 0u64;
    let mut included_ids = HashSet::new();
    let include_osz = options.backup_local_beatmaps || options.package_all_beatmaps;

    for row in rows {
        let (id, has_local_diff, diff_count, disk_size, folder_name, data_source) =
            row.map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        if id > 0 {
            included_ids.insert(id);
            online_count += 1;
            online_diff_count += diff_count;
        }
        let is_offline_set = id <= 0 || has_local_diff;
        let should_count_osz = options.package_all_beatmaps || is_offline_set;

        if should_count_osz {
            local_count += 1;
            if include_osz {
                let bytes = resolve_row_disk_bytes(
                    disk_size,
                    &data_source,
                    &folder_name,
                    stable_songs_root.as_deref(),
                );
                local_bytes = local_bytes.saturating_add(bytes);
            }
        }
    }

    if options.backup_by_collection && options.backup_online_ids {
        let extra = resolve_collection_missing_online_set_ids(
            conn,
            Some(options.stable),
            Some(options.lazer),
            options.selected_collections.as_deref(),
            &included_ids,
        )?;
        online_count += extra.len();
    }

    let online_bytes = if options.backup_online_ids {
        (online_count as u64) * 240 + online_diff_count * 240 + 512
    } else {
        0
    };
    let final_local_bytes = if include_osz { local_bytes } else { 0 };
    let estimated_bytes = online_bytes.saturating_add(final_local_bytes);

    Ok(BackupEstimateDto {
        count: online_count,
        local_count,
        estimated_bytes,
        online_bytes: Some(online_bytes),
        local_bytes: Some(final_local_bytes),
    })
}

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
        compute_backup_estimate(&conn, &settings, &options)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
