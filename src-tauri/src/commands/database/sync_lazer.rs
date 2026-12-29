use super::dirty_tracker::record_client_sync_fingerprint;
use crate::commands::multi_backup::export_pipeline::ProcessGuardFn;
use crate::commands::multi_backup::scan_scores::{
    enrich_scores_from_beatmaps_table, lazer_scores_to_records,
};
use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{derive_local_beatmapset_db_id, ClientSourceType, LocalSetNamespace};
use bb_core::models::beatmap::{
    BeatmapRecord, BeatmapSetRecord, BeatmapSource, GameMode, SyncSummary,
};
use bb_core::models::settings::AppSettings;
use bb_core::status::{is_locally_modified_lazer_int, status_from_lazer_int};
use bb_fs::process::ensure_osu_client_not_running;
use bb_osu_db::lazer_realm::{
    resolve_lazer_storage_dir, LazerData, LazerDatabaseReader, SidecarRealmReader,
};
use bb_sqlite::{
    replace_scores_by_source, replace_source_collections, set_meta, upsert_beatmapsets,
};
use std::path::{Path, PathBuf};
use tauri::State;

/// Synchronizes osu!lazer (`client.realm` read-only via sidecar) into `conn`
/// and records the latest on-disk source fingerprint (`FR-05`).
///
/// # Errors
/// Returns `IpcError` if osu!lazer is running, `client.realm` is missing, or sync fails.
pub fn sync_lazer_into_connection(
    conn: &mut rusqlite::Connection,
    dir_path: &Path,
) -> Result<SyncSummary, IpcError> {
    ensure_osu_client_not_running(ClientSourceType::Lazer, None, Some(dir_path))
        .map_err(|e| e.into_ipc_error())?;
    let resolved_dir = resolve_lazer_storage_dir(dir_path);
    let realm_file = bb_fs::resolve_case_insensitive_child(&resolved_dir, "client.realm")
        .map_err(|e| e.into_ipc_error())?;
    if !realm_file.is_file() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            "client.realm file not found in specified directory",
        ));
    }

    let reader = SidecarRealmReader::new(&realm_file);
    let (summary, _) = sync_lazer_with_reader_inner(
        conn,
        dir_path,
        &reader,
        &ensure_osu_client_not_running,
        false,
    )?;
    Ok(summary)
}

/// Synchronizes osu!lazer (`client.realm` read-only via sidecar) into `conn` and returns
/// the raw [`LazerData`] payload so downstream export steps can reuse it without re-spawning the sidecar.
///
/// # Errors
/// Returns `IpcError` if osu!lazer is running, `client.realm` is missing, or sync fails.
pub fn sync_lazer_into_connection_with_data(
    conn: &mut rusqlite::Connection,
    dir_path: &Path,
) -> Result<(SyncSummary, LazerData), IpcError> {
    ensure_osu_client_not_running(ClientSourceType::Lazer, None, Some(dir_path))
        .map_err(|e| e.into_ipc_error())?;
    let resolved_dir = resolve_lazer_storage_dir(dir_path);
    let realm_file = bb_fs::resolve_case_insensitive_child(&resolved_dir, "client.realm")
        .map_err(|e| e.into_ipc_error())?;
    if !realm_file.is_file() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            "client.realm file not found in specified directory",
        ));
    }

    let reader = SidecarRealmReader::new(&realm_file);
    let (summary, data_opt) = sync_lazer_with_reader_inner(
        conn,
        dir_path,
        &reader,
        &ensure_osu_client_not_running,
        true,
    )?;
    Ok((summary, data_opt.unwrap_or_default()))
}

/// Synchronizes osu!lazer data into `conn` via an injected `LazerDatabaseReader` (testability seam).
///
/// # Errors
/// Returns `IpcError` on reader failure or SQLite persistence error.
#[allow(clippy::too_many_lines)]
pub fn sync_lazer_with_reader(
    conn: &mut rusqlite::Connection,
    dir_path: &Path,
    reader: &dyn LazerDatabaseReader,
) -> Result<SyncSummary, IpcError> {
    sync_lazer_with_reader_and_guard(conn, dir_path, reader, &|_, _, _| Ok(()))
}

/// Same as [`sync_lazer_with_reader`] with an injectable process guard (`TC-15`).
///
/// # Errors
/// Returns `IpcError` on process-guard violation, reader failure, or SQLite persistence error.
#[allow(clippy::too_many_lines)]
pub fn sync_lazer_with_reader_and_guard(
    conn: &mut rusqlite::Connection,
    dir_path: &Path,
    reader: &dyn LazerDatabaseReader,
    process_guard_fn: &ProcessGuardFn,
) -> Result<SyncSummary, IpcError> {
    let (summary, _) =
        sync_lazer_with_reader_inner(conn, dir_path, reader, process_guard_fn, false)?;
    Ok(summary)
}

#[allow(clippy::too_many_lines)]
fn sync_lazer_with_reader_inner(
    conn: &mut rusqlite::Connection,
    dir_path: &Path,
    reader: &dyn LazerDatabaseReader,
    process_guard_fn: &ProcessGuardFn,
    retain_data: bool,
) -> Result<(SyncSummary, Option<LazerData>), IpcError> {
    process_guard_fn(ClientSourceType::Lazer, None, Some(dir_path))
        .map_err(|e| e.into_ipc_error())?;
    let lazer_data = reader.read_all().map_err(|e| e.into_ipc_error())?;
    let retained_data = retain_data.then(|| lazer_data.clone());
    let resolved_dir = resolve_lazer_storage_dir(dir_path);

    let mut sets = Vec::new();
    let mut maps = Vec::new();

    for s in lazer_data.beatmap_sets {
        let set_id = if s.online_id > 0 {
            i64::from(s.online_id)
        } else {
            derive_local_beatmapset_db_id(LocalSetNamespace::LazerUuid, &s.id)
        };
        let disk_size_bytes = Some(bb_osu_db::sum_lazer_named_files_bytes(
            &resolved_dir,
            &s.files,
        ));
        let status = status_from_lazer_int(s.status);
        let first_bm = s.beatmaps.first();
        let title = first_bm.map_or_else(String::new, |b| b.title.clone());
        let title_unicode = first_bm.map_or_else(String::new, |b| b.title_unicode.clone());
        let artist = first_bm.map_or_else(String::new, |b| b.artist.clone());
        let artist_unicode = first_bm.map_or_else(String::new, |b| b.artist_unicode.clone());
        let creator = first_bm.map_or_else(String::new, |b| b.creator.clone());
        let source = first_bm.map_or_else(String::new, |b| b.source.clone());
        let tags = first_bm.map_or_else(String::new, |b| b.tags.clone());
        let bpm = first_bm.map_or(0.0, |b| b.bpm);

        sets.push(BeatmapSetRecord {
            id: set_id,
            title,
            title_unicode,
            artist,
            artist_unicode,
            creator,
            source,
            tags,
            status,
            bpm,
            folder_name: s.hash.clone(),
            audio_filename: String::new(),
            background_file: String::new(),
            preview_time: -1,
            has_video: false,
            has_storyboard: false,
            last_updated: String::new(),
            added_at: 0,
            data_source: BeatmapSource::LazerDb,
            lazer_uuid: Some(s.id),
            search_text: String::new(),
            disk_size_bytes,
        });

        for b in s.beatmaps {
            let b_status = status_from_lazer_int(b.status);
            let mode = match b.ruleset_id {
                1 => GameMode::Taiko,
                2 => GameMode::Catch,
                3 => GameMode::Mania,
                _ => GameMode::Osu,
            };

            maps.push(BeatmapRecord {
                md5: b.md5.clone(),
                id: i64::from(b.online_id),
                beatmapset_id: set_id,
                version: b.difficulty_name.clone(),
                mode,
                stars: b.star_rating,
                ar: f64::from(b.approach_rate),
                cs: f64::from(b.circle_size),
                hp: f64::from(b.drain_rate),
                od: f64::from(b.overall_difficulty),
                bpm: b.bpm,
                min_bpm: 0.0,
                max_bpm: 0.0,
                total_length: (b.length / 1000.0).round() as i64,
                hit_length: 0,
                total_duration_ms: Some(b.length.round() as i64),
                playable_duration_ms: None,
                drain_duration_ms: None,
                circles: 0,
                sliders: 0,
                spinners: 0,
                max_combo: None,
                osu_filename: b.hash.clone(),
                status: b_status,
                played: false,
                last_played: 0,
                highest_grade: None,
                data_source: BeatmapSource::LazerDb,
                is_locally_modified: is_locally_modified_lazer_int(b.status),
            });
        }
    }

    let sets_count = sets.len();
    let maps_count = maps.len();
    let skin_records = bb_osu_db::build_lazer_skin_records(&resolved_dir, lazer_data.skins)
        .map_err(|e| e.into_ipc_error())?;
    let skins_count = skin_records.len();
    let mut score_records = lazer_scores_to_records(lazer_data.scores);
    let scores_count = score_records.len();
    let replays_count = score_records.iter().filter(|s| s.has_replay_file).count();
    let colls_count = lazer_data.collections.len();

    let upsert_res = upsert_beatmapsets(conn, &sets, &maps).map_err(|e| e.into_ipc_error())?;
    enrich_scores_from_beatmaps_table(conn, &mut score_records)?;
    replace_scores_by_source(conn, ClientSourceType::Lazer, &score_records)
        .map_err(|e| e.into_ipc_error())?;
    bb_sqlite::replace_skins_by_source(conn, ClientSourceType::Lazer, &skin_records)
        .map_err(|e| e.into_ipc_error())?;

    let collections: Vec<_> = lazer_data
        .collections
        .into_iter()
        .map(|c| (c.name, c.beatmap_md5_hashes))
        .collect();
    let collections_synced =
        replace_source_collections(conn, "lazer", &collections).map_err(|e| e.into_ipc_error())?;

    let now_str = chrono::Utc::now().to_rfc3339();
    let _ = set_meta(conn, "lazer_beatmap_count", &maps_count.to_string());
    let _ = set_meta(conn, "lazer_beatmapset_count", &sets_count.to_string());
    let _ = set_meta(conn, "lazer_skin_count", &skins_count.to_string());
    let _ = set_meta(conn, "lazer_score_count", &scores_count.to_string());
    let _ = set_meta(conn, "lazer_replay_count", &replays_count.to_string());
    let _ = set_meta(conn, "lazer_collection_count", &colls_count.to_string());
    let _ = set_meta(conn, "lazer_last_sync_time", &now_str);
    let _ = set_meta(conn, "last_sync_time", &now_str);

    let fp_settings = AppSettings {
        osu_lazer_dir: Some(dir_path.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    record_client_sync_fingerprint(conn, ClientSourceType::Lazer, &fp_settings)?;

    Ok((
        SyncSummary {
            sets_inserted: upsert_res.sets_inserted,
            sets_updated: upsert_res.sets_updated,
            beatmaps_inserted: upsert_res.beatmaps_inserted,
            beatmaps_updated: upsert_res.beatmaps_updated,
            collections_synced,
        },
        retained_data,
    ))
}

#[tauri::command]
#[specta::specta]
pub async fn sync_lazer_db(
    state: State<'_, AppState>,
    lazer_dir: String,
) -> Result<SyncSummary, IpcError> {
    let dir_path = PathBuf::from(&lazer_dir);
    if !dir_path.exists() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            format!("osu!lazer directory not found: {lazer_dir}"),
        ));
    }

    ensure_osu_client_not_running(ClientSourceType::Lazer, None, Some(&dir_path))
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
        sync_lazer_into_connection(&mut conn, &dir_path)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
