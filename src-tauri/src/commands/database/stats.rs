use super::dirty_tracker::{is_client_source_dirty, read_recorded_fingerprint};
use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::ClientSourceType;
use bb_core::models::filter::{DatabaseSourceInfo, LibraryStats};
use bb_fs::process::ensure_osu_client_not_running;
use bb_osu_db::lazer_realm::resolve_lazer_storage_dir;
use bb_osu_db::scores_db::read_stable_scores_db;
use bb_osu_db::stable_db::read_stable_db_header;
use bb_sqlite::{get_library_stats as sqlite_get_library_stats, get_meta, set_meta};
use std::path::{Path, PathBuf};
use tauri::State;

pub(super) fn count_dir_entries_matching<P: AsRef<Path>>(
    dir: P,
    is_file: bool,
    ext: Option<&str>,
) -> usize {
    let dir_path = dir.as_ref();
    let Ok(dir_meta) = std::fs::symlink_metadata(dir_path) else {
        return 0;
    };
    if is_symlink_or_reparse(&dir_meta) || !dir_meta.is_dir() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(dir_path) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| {
            let p = e.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                return false;
            };
            if is_symlink_or_reparse(&meta) {
                return false;
            }
            if is_file {
                if !meta.is_file() {
                    return false;
                }
                if let Some(expected_ext) = ext {
                    p.extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(|x| x.eq_ignore_ascii_case(expected_ext))
                } else {
                    true
                }
            } else {
                meta.is_dir()
            }
        })
        .count()
}

fn is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

struct SourceCounts {
    beatmap_count: Option<usize>,
    beatmapset_count: Option<usize>,
    skin_count: Option<usize>,
    score_count: Option<usize>,
    replay_count: Option<usize>,
    collection_count: Option<usize>,
    last_sync_time: Option<String>,
}

fn read_meta_usize(conn: &rusqlite::Connection, key: &str) -> Option<usize> {
    get_meta(conn, key)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<usize>().ok())
}

fn query_positive_count(conn: &rusqlite::Connection, sql: &str) -> Option<usize> {
    let cnt: Result<usize, rusqlite::Error> = conn.query_row(sql, [], |r| r.get(0));
    cnt.ok().filter(|&c| c > 0)
}

fn load_source_counts(conn: &rusqlite::Connection, prefix: &str) -> SourceCounts {
    let mut counts = SourceCounts {
        beatmap_count: read_meta_usize(conn, &format!("{prefix}_beatmap_count")),
        beatmapset_count: read_meta_usize(conn, &format!("{prefix}_beatmapset_count")),
        skin_count: read_meta_usize(conn, &format!("{prefix}_skin_count")),
        score_count: read_meta_usize(conn, &format!("{prefix}_score_count")),
        replay_count: read_meta_usize(conn, &format!("{prefix}_replay_count")),
        collection_count: read_meta_usize(conn, &format!("{prefix}_collection_count")),
        last_sync_time: get_meta(conn, &format!("{prefix}_last_sync_time"))
            .ok()
            .flatten(),
    };

    if counts.collection_count.is_none() {
        counts.collection_count = query_positive_count(
            conn,
            &format!(
                "SELECT COUNT(DISTINCT collection_name) FROM collection_catalog WHERE collection_source = '{prefix}'"
            ),
        );
    }
    if counts.skin_count.is_none() {
        counts.skin_count = query_positive_count(
            conn,
            &format!("SELECT COUNT(*) FROM skins WHERE source_client = '{prefix}'"),
        );
    }
    if counts.score_count.is_none() {
        counts.score_count = query_positive_count(
            conn,
            &format!("SELECT COUNT(*) FROM scores WHERE source_client = '{prefix}'"),
        );
    }
    if counts.replay_count.is_none() {
        counts.replay_count = query_positive_count(
            conn,
            &format!(
                "SELECT COUNT(*) FROM scores WHERE source_client = '{prefix}' AND file_path IS NOT NULL AND file_path != ''"
            ),
        );
    }

    counts
}

fn apply_stable_disk_fallbacks(
    conn: &rusqlite::Connection,
    stable_dir_str: &str,
    counts: &mut SourceCounts,
) {
    let stable_dir = PathBuf::from(stable_dir_str);
    let Ok(db_file) = bb_fs::resolve_case_insensitive_child(&stable_dir, "osu!.db") else {
        return;
    };
    if !db_file.exists() {
        return;
    }

    let osu_running =
        ensure_osu_client_not_running(ClientSourceType::Stable, Some(&stable_dir), None).is_err();
    if !osu_running {
        if counts.beatmap_count.is_none() || counts.beatmapset_count.is_none() {
            if let Ok(hdr) = read_stable_db_header(&db_file, false) {
                if hdr.num_beatmaps > 0 {
                    let maps_c = usize::try_from(hdr.num_beatmaps.max(0)).unwrap_or(0);
                    let sets_c = usize::try_from(hdr.folder_count.max(0)).unwrap_or(0);
                    counts.beatmap_count = Some(maps_c);
                    counts.beatmapset_count = Some(sets_c);
                    let _ = set_meta(conn, "stable_beatmap_count", &maps_c.to_string());
                    let _ = set_meta(conn, "stable_beatmapset_count", &sets_c.to_string());
                }
            }
        }

        if counts.score_count.is_none() {
            if let Ok(scores_db_file) =
                bb_fs::resolve_case_insensitive_child(&stable_dir, "scores.db")
            {
                if scores_db_file.exists() {
                    if let Ok(scores_db) = read_stable_scores_db(&scores_db_file, false) {
                        let sc = scores_db.total_scores_count();
                        if sc > 0 {
                            counts.score_count = Some(sc);
                            let _ = set_meta(conn, "stable_score_count", &sc.to_string());
                        }
                    }
                }
            }
        }
    }

    if counts.skin_count.is_none() {
        if let Ok(skins_dir) = bb_fs::resolve_case_insensitive_child(&stable_dir, "Skins") {
            let skins_c = count_dir_entries_matching(skins_dir, false, None);
            if skins_c > 0 {
                counts.skin_count = Some(skins_c);
                let _ = set_meta(conn, "stable_skin_count", &skins_c.to_string());
            }
        }
    }

    if counts.replay_count.is_none() {
        if let Ok(data_r_dir) = bb_fs::resolve_case_insensitive_child(&stable_dir, "Data/r") {
            let replays_c = count_dir_entries_matching(data_r_dir, true, Some("osr"));
            if replays_c > 0 {
                counts.replay_count = Some(replays_c);
                let _ = set_meta(conn, "stable_replay_count", &replays_c.to_string());
            }
        }
    }
}

fn apply_lazer_sqlite_fallbacks(conn: &rusqlite::Connection, counts: &mut SourceCounts) {
    if counts.beatmap_count.is_some() && counts.beatmapset_count.is_some() {
        return;
    }
    let lazer_stats: Result<(usize, usize), rusqlite::Error> = conn.query_row(
        "SELECT COUNT(DISTINCT beatmapsets.id), COUNT(beatmaps.md5)
         FROM beatmapsets
         LEFT JOIN beatmaps ON beatmaps.beatmapset_id = beatmapsets.id
         WHERE beatmapsets.lazer_uuid IS NOT NULL",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    );
    if let Ok((db_sets, db_maps)) = lazer_stats {
        if db_sets > 0 {
            let old_lazer_cnt = read_meta_usize(conn, "last_sync_lazer_count");
            let final_maps = old_lazer_cnt.unwrap_or(db_maps);
            counts.beatmapset_count = Some(db_sets);
            counts.beatmap_count = Some(final_maps);
            let _ = set_meta(conn, "lazer_beatmap_count", &final_maps.to_string());
            let _ = set_meta(conn, "lazer_beatmapset_count", &db_sets.to_string());
        }
    }
}

fn build_database_source_info(
    db_file: &Path,
    counts: SourceCounts,
    fallback_beatmap_count: usize,
    last_synced_mtime_ms: Option<u64>,
    last_synced_size_bytes: Option<u64>,
    is_dirty: bool,
) -> DatabaseSourceInfo {
    let file_exists = db_file.exists();
    let mut file_size_bytes = None;
    let mut file_mtime_ms = None;
    if let Ok(meta) = std::fs::metadata(db_file) {
        file_size_bytes = Some(meta.len());
        file_mtime_ms = meta.modified().ok().and_then(|t| {
            t.duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|d| u64::try_from(d.as_millis()).ok())
        });
    }
    DatabaseSourceInfo {
        configured: true,
        file_exists,
        file_path: Some(db_file.to_string_lossy().to_string()),
        file_size_bytes,
        file_mtime_ms,
        last_synced_mtime_ms,
        last_synced_size_bytes,
        is_dirty,
        beatmapset_count: counts.beatmapset_count.unwrap_or(0),
        beatmap_count: counts.beatmap_count.unwrap_or(fallback_beatmap_count),
        skin_count: counts.skin_count.unwrap_or(0),
        score_count: counts.score_count.unwrap_or(0),
        replay_count: counts.replay_count.unwrap_or(0),
        collection_count: counts.collection_count.unwrap_or(0),
        last_sync_time: counts.last_sync_time,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn get_library_stats(state: State<'_, AppState>) -> Result<LibraryStats, IpcError> {
    let db_conn = state.db_conn.clone();
    let data_dir = state.paths.data_dir.clone();
    let settings = state.settings.read().clone();

    tokio::task::spawn_blocking(move || {
        let conn = db_conn.lock();
        let mut lib_stats = sqlite_get_library_stats(&conn).map_err(|e| e.into_ipc_error())?;

        let mut stable_counts = load_source_counts(&conn, "stable");
        let mut lazer_counts = load_source_counts(&conn, "lazer");

        if let Some(ref stable_dir_str) = settings.osu_stable_dir {
            apply_stable_disk_fallbacks(&conn, stable_dir_str, &mut stable_counts);
        }
        apply_lazer_sqlite_fallbacks(&conn, &mut lazer_counts);

        let (stable_rec_mtime, stable_rec_size) = read_recorded_fingerprint(&conn, "stable");
        let stable_dirty = is_client_source_dirty(&conn, ClientSourceType::Stable, &settings);
        let (lazer_rec_mtime, lazer_rec_size) = read_recorded_fingerprint(&conn, "lazer");
        let lazer_dirty = is_client_source_dirty(&conn, ClientSourceType::Lazer, &settings);

        if lib_stats.total_skins == 0 {
            lib_stats.total_skins =
                stable_counts.skin_count.unwrap_or(0) + lazer_counts.skin_count.unwrap_or(0);
        }
        if lib_stats.total_scores == 0 {
            lib_stats.total_scores =
                stable_counts.score_count.unwrap_or(0) + lazer_counts.score_count.unwrap_or(0);
        }
        if lib_stats.total_replays == 0 {
            lib_stats.total_replays =
                stable_counts.replay_count.unwrap_or(0) + lazer_counts.replay_count.unwrap_or(0);
        }

        drop(conn);

        // On-disk database file size check (including WAL)
        let mut on_disk_size = 0u64;
        for name in ["beatmaps.db", "beatmaps.db-wal"] {
            if let Ok(meta) = std::fs::metadata(data_dir.join(name)) {
                on_disk_size += meta.len();
            }
        }
        if on_disk_size > 0 {
            lib_stats.database_size_bytes = on_disk_size;
        }

        if let Some(ref stable_dir_str) = settings.osu_stable_dir {
            let stable_root = PathBuf::from(stable_dir_str);
            let db_file = bb_fs::resolve_case_insensitive_child(&stable_root, "osu!.db")
                .unwrap_or_else(|_| stable_root.join("osu!.db"));
            lib_stats.stable_source = Some(build_database_source_info(
                &db_file,
                stable_counts,
                lib_stats.source_breakdown.osu_db,
                stable_rec_mtime,
                stable_rec_size,
                stable_dirty,
            ));
        }

        if let Some(ref lazer_dir_str) = settings.osu_lazer_dir {
            let resolved_dir = resolve_lazer_storage_dir(Path::new(lazer_dir_str));
            let realm_file = resolved_dir.join("client.realm");
            lib_stats.lazer_source = Some(build_database_source_info(
                &realm_file,
                lazer_counts,
                lib_stats.source_breakdown.lazer_db,
                lazer_rec_mtime,
                lazer_rec_size,
                lazer_dirty,
            ));
        }

        Ok(lib_stats)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
