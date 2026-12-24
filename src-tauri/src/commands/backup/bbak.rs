use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{BbakPreview, BbakSetItem};
use bb_core::status::BeatmapStatus;
use std::collections::HashSet;
use std::path::PathBuf;
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn inspect_bbak(
    state: State<'_, AppState>,
    file_path: String,
) -> Result<BbakPreview, IpcError> {
    let path = PathBuf::from(&file_path);
    if !path.exists() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            format!("File not found: {file_path}"),
        ));
    }

    let db_conn = state.db_conn.clone();

    tokio::task::spawn_blocking(move || {
        let (manifest, _) = bb_osu_db::load_manifest(&path).map_err(|e| {
            IpcError::new(
                ErrorCode::InvalidMetadata,
                format!("Invalid .bbak file: {e}"),
            )
        })?;

        let conn = db_conn.lock();
        let mut stmt = conn
            .prepare("SELECT id FROM beatmapsets")
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

        let installed_ids: HashSet<i64> = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?
            .filter_map(Result::ok)
            .collect();

        let mut installed_count = 0;
        let mut missing_set_ids = Vec::new();
        let mut preview_sets = Vec::with_capacity(manifest.sets.len());

        for s in &manifest.sets {
            let set_id = i64::from(s.id);
            if installed_ids.contains(&set_id) {
                installed_count += 1;
            } else if set_id > 0 {
                missing_set_ids.push(set_id);
            }
            preview_sets.push(BbakSetItem {
                id: set_id,
                title: s.title.clone(),
                artist: s.artist.clone(),
                creator: s.creator.clone(),
                status: BeatmapStatus::Ranked,
                beatmap_count: s.beatmaps.len(),
            });
        }

        Ok(BbakPreview {
            version: manifest.format_version,
            total_sets: preview_sets.len(),
            total_collections: manifest.collections.len(),
            installed_count,
            missing_count: missing_set_ids.len(),
            missing_set_ids,
            sets: preview_sets,
        })
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
