use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{derive_local_beatmapset_db_id, LocalSetNamespace};
use bb_core::models::beatmap::{BeatmapRecord, BeatmapSetRecord, BeatmapSource, SyncSummary};
use bb_core::status::BeatmapStatus;
use bb_osu_db::local_scan::scan_songs_dir;
use bb_sqlite::upsert_beatmapsets;
use std::path::{Path, PathBuf};
use tauri::State;

/// Scans a local `Songs/` directory and upserts discovered beatmapsets into `conn` (testability seam).
///
/// # Errors
/// Returns `IpcError` on directory scan or SQLite persistence failure.
#[allow(clippy::too_many_lines)]
pub fn scan_local_songs_into_connection(
    conn: &mut rusqlite::Connection,
    songs_dir: &Path,
) -> Result<SyncSummary, IpcError> {
    let scanned = scan_songs_dir(songs_dir).map_err(|e| e.into_ipc_error())?;

    let mut sets = Vec::new();
    let mut maps = Vec::new();

    for s in scanned {
        let set_id = if s.set_id > 0 {
            i64::from(s.set_id)
        } else {
            derive_local_beatmapset_db_id(LocalSetNamespace::StableFolder, &s.folder_name)
        };
        let disk_size_bytes = s
            .folder_path
            .is_dir()
            .then(|| bb_fs::sum_directory_files_bytes(&s.folder_path));
        let first_bm = s.beatmaps.first();
        let title = first_bm.map_or_else(String::new, |b| b.metadata.title.clone());
        let title_unicode = first_bm.map_or_else(String::new, |b| b.metadata.title_unicode.clone());
        let artist = first_bm.map_or_else(String::new, |b| b.metadata.artist.clone());
        let artist_unicode =
            first_bm.map_or_else(String::new, |b| b.metadata.artist_unicode.clone());
        let creator = first_bm.map_or_else(String::new, |b| b.metadata.creator.clone());
        let bpm = first_bm.map_or(0.0, |b| b.metadata.bpm_stats.main_bpm);
        let source = first_bm.map_or_else(String::new, |b| b.metadata.source.clone());
        let tags = first_bm.map_or_else(String::new, |b| b.metadata.tags.clone());

        sets.push(BeatmapSetRecord {
            id: set_id,
            title,
            title_unicode,
            artist,
            artist_unicode,
            creator,
            source,
            tags,
            status: BeatmapStatus::Unranked,
            bpm,
            folder_name: s.folder_name.clone(),
            audio_filename: String::new(),
            background_file: String::new(),
            preview_time: -1,
            has_video: false,
            has_storyboard: false,
            last_updated: String::new(),
            added_at: 0,
            data_source: BeatmapSource::LocalScan,
            lazer_uuid: None,
            search_text: String::new(),
            disk_size_bytes,
        });

        for b in s.beatmaps {
            maps.push(BeatmapRecord {
                md5: b.md5.clone(),
                id: i64::from(b.metadata.beatmap_id),
                beatmapset_id: set_id,
                version: b.metadata.version.clone(),
                mode: b.metadata.mode,
                stars: 0.0,
                ar: f64::from(b.metadata.ar),
                cs: f64::from(b.metadata.cs),
                hp: f64::from(b.metadata.hp),
                od: f64::from(b.metadata.od),
                bpm: b.metadata.bpm_stats.main_bpm,
                min_bpm: b.metadata.bpm_stats.min_bpm,
                max_bpm: b.metadata.bpm_stats.max_bpm,
                total_length: i64::from(b.metadata.total_time_ms / 1000),
                hit_length: i64::from(b.metadata.drain_time_sec),
                total_duration_ms: Some(i64::from(b.metadata.total_time_ms)),
                playable_duration_ms: None,
                drain_duration_ms: Some(i64::from(b.metadata.drain_time_sec * 1000)),
                circles: b.metadata.circles,
                sliders: b.metadata.sliders,
                spinners: b.metadata.spinners,
                max_combo: None,
                osu_filename: b.filename.clone(),
                status: BeatmapStatus::Unranked,
                played: false,
                last_played: 0,
                highest_grade: None,
                data_source: BeatmapSource::LocalScan,
                is_locally_modified: false,
            });
        }
    }

    let upsert_res = upsert_beatmapsets(conn, &sets, &maps).map_err(|e| e.into_ipc_error())?;

    let now_str = chrono::Utc::now().to_rfc3339();
    let _ = conn.execute(
        "INSERT INTO meta (key, value) VALUES ('last_sync_time', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![now_str],
    );

    Ok(SyncSummary {
        sets_inserted: upsert_res.sets_inserted,
        sets_updated: upsert_res.sets_updated,
        beatmaps_inserted: upsert_res.beatmaps_inserted,
        beatmaps_updated: upsert_res.beatmaps_updated,
        collections_synced: 0,
    })
}

#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_lines)]
pub async fn scan_local_songs(
    state: State<'_, AppState>,
    songs_dir: String,
) -> Result<SyncSummary, IpcError> {
    let dir_path = PathBuf::from(&songs_dir);
    if !dir_path.exists() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            format!("Songs directory not found: {songs_dir}"),
        ));
    }

    let _lock = state.sync_lock.try_lock().map_err(|_| {
        IpcError::new(
            ErrorCode::InternalError,
            "Another database sync is already in progress.",
        )
    })?;

    let db_conn = state.db_conn.clone();

    tokio::task::spawn_blocking(move || {
        let mut conn = db_conn.lock();
        scan_local_songs_into_connection(&mut conn, &dir_path)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
