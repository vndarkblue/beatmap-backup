use super::dirty_tracker::record_client_sync_fingerprint;
use super::stats::count_dir_entries_matching;
use crate::commands::multi_backup::export_pipeline::ProcessGuardFn;
use crate::commands::multi_backup::scan_scores::{
    enrich_scores_from_beatmaps_table, scan_stable_scores_from_disk,
};
use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{derive_local_beatmapset_db_id, ClientSourceType, LocalSetNamespace};
use bb_core::models::beatmap::{
    BeatmapRecord, BeatmapSetRecord, BeatmapSource, GameMode, SyncSummary,
};
use bb_core::models::settings::AppSettings;
use bb_core::status::{is_locally_modified_stable_byte, status_from_stable_byte};
use bb_fs::process::ensure_osu_client_not_running;
use bb_osu_db::collection_db::read_stable_collections;
use bb_osu_db::stable_db::read_stable_db;
use bb_sqlite::{
    replace_scores_by_source, replace_source_collections, set_meta, upsert_beatmapsets,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::State;

/// Synchronizes osu!stable (`osu!.db`, `collection.db`, `scores.db` counts) into `conn`
/// and records the latest on-disk source fingerprint (`FR-05`).
/// Caller must ensure osu!stable is not running.
#[allow(clippy::too_many_lines)]
pub fn sync_stable_into_connection(
    conn: &mut rusqlite::Connection,
    dir_path: &Path,
) -> Result<SyncSummary, IpcError> {
    ensure_osu_client_not_running(ClientSourceType::Stable, Some(dir_path), None)
        .map_err(|e| e.into_ipc_error())?;
    let db_file = bb_fs::resolve_case_insensitive_child(dir_path, "osu!.db")
        .map_err(|e| e.into_ipc_error())?;
    if !db_file.exists() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            "osu!.db file not found in specified directory",
        ));
    }

    let stable_db = read_stable_db(&db_file, false).map_err(|e| e.into_ipc_error())?;
    ingest_stable_db_into_connection(conn, dir_path, stable_db)
}

/// Ingests an already-parsed `StableDatabase` into `conn` (testability seam detached from binary reader).
///
/// # Errors
/// Returns `IpcError` on SQLite upsert or metadata persistence failure.
#[allow(clippy::too_many_lines)]
pub fn ingest_stable_db_into_connection(
    conn: &mut rusqlite::Connection,
    dir_path: &Path,
    stable_db: bb_osu_db::stable_db::StableDatabase,
) -> Result<SyncSummary, IpcError> {
    ingest_stable_db_with_guard(conn, dir_path, stable_db, &ensure_osu_client_not_running)
}

/// Same as [`ingest_stable_db_into_connection`] with an injectable process guard (`TC-15`).
///
/// # Errors
/// Returns `IpcError` on process-guard violation, SQLite upsert, or metadata persistence failure.
#[allow(clippy::too_many_lines)]
pub fn ingest_stable_db_with_guard(
    conn: &mut rusqlite::Connection,
    dir_path: &Path,
    stable_db: bb_osu_db::stable_db::StableDatabase,
    process_guard_fn: &ProcessGuardFn,
) -> Result<SyncSummary, IpcError> {
    process_guard_fn(ClientSourceType::Stable, Some(dir_path), None)
        .map_err(|e| e.into_ipc_error())?;
    let mut sets_map: HashMap<i64, BeatmapSetRecord> = HashMap::new();
    let mut maps: Vec<BeatmapRecord> = Vec::new();
    let songs_root = bb_fs::resolve_case_insensitive_child(dir_path, "Songs").ok();

    for b in stable_db.beatmaps {
        let status = status_from_stable_byte(b.submission_status);
        let set_id = if b.mapset_id > 0 {
            i64::from(b.mapset_id)
        } else {
            let local_key = if b.folder_name.trim().is_empty() {
                b.md5.as_str()
            } else {
                b.folder_name.as_str()
            };
            derive_local_beatmapset_db_id(LocalSetNamespace::StableFolder, local_key)
        };

        sets_map.entry(set_id).or_insert_with(|| {
            let disk_size_bytes = if b.folder_name.trim().is_empty() {
                None
            } else {
                songs_root.as_deref().and_then(|root| {
                    bb_fs::resolve_case_insensitive_child(root, &b.folder_name)
                        .ok()
                        .filter(|p| p.is_dir())
                        .map(|p| bb_fs::sum_directory_files_bytes(&p))
                })
            };

            BeatmapSetRecord {
                id: set_id,
                title: b.title_roman.clone(),
                title_unicode: b.title_unicode.clone(),
                artist: b.artist_roman.clone(),
                artist_unicode: b.artist_unicode.clone(),
                creator: b.creator.clone(),
                source: b.source.clone(),
                tags: b.tags.clone(),
                status,
                bpm: b.bpm_stats.main_bpm,
                folder_name: b.folder_name.clone(),
                audio_filename: b.audio_file_name.clone(),
                background_file: String::new(),
                preview_time: i64::from(b.preview_time_ms),
                has_video: !b.disable_video,
                has_storyboard: !b.disable_storyboard,
                last_updated: String::new(),
                added_at: 0,
                data_source: BeatmapSource::OsuDb,
                lazer_uuid: None,
                search_text: String::new(),
                disk_size_bytes,
            }
        });

        maps.push(BeatmapRecord {
            md5: b.md5.clone(),
            id: i64::from(b.map_id),
            beatmapset_id: set_id,
            version: b.diff_name.clone(),
            mode: GameMode::from_u8(b.play_mode),
            stars: b.star_rating,
            ar: f64::from(b.ar),
            cs: f64::from(b.cs),
            hp: f64::from(b.hp),
            od: f64::from(b.od),
            bpm: b.bpm_stats.main_bpm,
            min_bpm: b.bpm_stats.min_bpm,
            max_bpm: b.bpm_stats.max_bpm,
            total_length: i64::from(b.total_time_ms / 1000),
            hit_length: i64::from(b.drain_time_sec),
            total_duration_ms: Some(i64::from(b.total_time_ms)),
            playable_duration_ms: None,
            drain_duration_ms: Some(i64::from(b.drain_time_sec * 1000)),
            circles: i32::from(b.circles),
            sliders: i32::from(b.sliders),
            spinners: i32::from(b.spinners),
            max_combo: None,
            osu_filename: b.osu_file_name.clone(),
            status,
            played: !b.unplayed,
            last_played: b.last_played,
            highest_grade: None,
            data_source: BeatmapSource::OsuDb,
            is_locally_modified: is_locally_modified_stable_byte(b.submission_status),
        });
    }

    let sets: Vec<BeatmapSetRecord> = sets_map.into_values().collect();
    let sets_count = sets.len();
    let maps_count = maps.len();

    let upsert_res = upsert_beatmapsets(conn, &sets, &maps).map_err(|e| e.into_ipc_error())?;

    let coll_file = bb_fs::resolve_case_insensitive_child(dir_path, "collection.db").ok();
    let collection_data = if let Some(coll_path) = coll_file.filter(|p| p.exists()) {
        match read_stable_collections(&coll_path, false) {
            Ok(db) => Some(
                db.collections
                    .into_iter()
                    .map(|c| (c.name, c.beatmap_md5s))
                    .collect::<Vec<_>>(),
            ),
            Err(error) => {
                tracing::warn!("Could not read Stable collections: {error}");
                None
            }
        }
    } else {
        Some(Vec::new())
    };
    let collections_synced = if let Some(cols) = collection_data {
        let count =
            replace_source_collections(conn, "stable", &cols).map_err(|e| e.into_ipc_error())?;
        let _ = set_meta(conn, "stable_collection_count", &count.to_string());
        count
    } else {
        0
    };
    let skin_records = bb_fs::scan_stable_skins(dir_path).map_err(|e| e.into_ipc_error())?;
    bb_sqlite::replace_skins_by_source(conn, ClientSourceType::Stable, &skin_records)
        .map_err(|e| e.into_ipc_error())?;
    let skins_count = skin_records.len();
    let data_r_dir = bb_fs::resolve_case_insensitive_child(dir_path, "Data/r").ok();
    let replays_count = data_r_dir
        .as_deref()
        .map_or(0, |d| count_dir_entries_matching(d, true, Some("osr")));

    let scores_db_file = bb_fs::resolve_case_insensitive_child(dir_path, "scores.db").ok();
    let scores_count = if let Some(scores_path) = scores_db_file.filter(|p| p.is_file()) {
        match scan_stable_scores_from_disk(&scores_path, false) {
            Ok(mut score_records) => {
                enrich_scores_from_beatmaps_table(conn, &mut score_records)?;
                let count = score_records.len();
                replace_scores_by_source(conn, ClientSourceType::Stable, &score_records)
                    .map_err(|e| e.into_ipc_error())?;
                Some(count)
            }
            Err(err) => {
                tracing::warn!("Could not read Stable scores.db: {err}");
                None
            }
        }
    } else {
        replace_scores_by_source(conn, ClientSourceType::Stable, &[])
            .map_err(|e| e.into_ipc_error())?;
        Some(0)
    };

    let now_str = chrono::Utc::now().to_rfc3339();
    let _ = set_meta(conn, "stable_beatmap_count", &maps_count.to_string());
    let _ = set_meta(conn, "stable_beatmapset_count", &sets_count.to_string());
    let _ = set_meta(conn, "stable_skin_count", &skins_count.to_string());
    if let Some(sc) = scores_count {
        let _ = set_meta(conn, "stable_score_count", &sc.to_string());
    }
    let _ = set_meta(conn, "stable_replay_count", &replays_count.to_string());
    let _ = set_meta(conn, "stable_last_sync_time", &now_str);
    let _ = set_meta(conn, "last_sync_time", &now_str);

    let fp_settings = AppSettings {
        osu_stable_dir: Some(dir_path.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    record_client_sync_fingerprint(conn, ClientSourceType::Stable, &fp_settings)?;

    Ok(SyncSummary {
        sets_inserted: upsert_res.sets_inserted,
        sets_updated: upsert_res.sets_updated,
        beatmaps_inserted: upsert_res.beatmaps_inserted,
        beatmaps_updated: upsert_res.beatmaps_updated,
        collections_synced,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn sync_osu_db(
    state: State<'_, AppState>,
    osu_dir: String,
) -> Result<SyncSummary, IpcError> {
    let dir_path = PathBuf::from(&osu_dir);
    if !dir_path.exists() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            format!("osu!stable directory not found: {osu_dir}"),
        ));
    }

    ensure_osu_client_not_running(ClientSourceType::Stable, Some(&dir_path), None)
        .map_err(|e| e.into_ipc_error())?;

    let _lock = state.sync_lock.try_lock().map_err(|_| {
        IpcError::new(
            ErrorCode::InternalError,
            "Another database sync is already in progress.",
        )
    })?;

    let db_conn = state.db_conn.clone();

    tokio::task::spawn_blocking(move || {
        let mut conn = db_conn.lock();
        sync_stable_into_connection(&mut conn, &dir_path)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
