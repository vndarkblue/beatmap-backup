use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{
    ClientSourceType, DependencyPinReason, ScoreBackupPreviewDto, ScoreBackupPreviewOptions,
};
use bb_core::models::score::ScoreRecord;
use bb_core::models::settings::AppSettings;
use bb_core::score_calc::{
    calculate_stable_accuracy, calculate_stable_rank, iso_date_to_ticks, ticks_to_rfc3339,
};
use bb_fs::path_guards::sanitize_archive_filename;
use bb_osu_db::lazer_realm::{resolve_lazer_storage_dir, LazerScore, SidecarRealmReader};
use bb_osu_db::scores_db::read_stable_scores_db;
use bb_osu_db::LazerDatabaseReader;
use rusqlite::OptionalExtension;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::State;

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

fn collect_case_insensitive_osr_map(dir: Option<&Path>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(dir_path) = dir else {
        return map;
    };
    let Ok(dir_meta) = std::fs::symlink_metadata(dir_path) else {
        return map;
    };
    if is_symlink_or_reparse(&dir_meta) || !dir_meta.is_dir() {
        return map;
    }
    let Ok(entries) = std::fs::read_dir(dir_path) else {
        return map;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if is_symlink_or_reparse(&meta) || !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if Path::new(&name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("osr"))
        {
            map.insert(name.to_ascii_lowercase(), name);
        }
    }
    map
}

pub fn scan_stable_scores_from_disk(
    path: &Path,
    strict_process_check: bool,
) -> Result<Vec<ScoreRecord>, IpcError> {
    let (scores_path, data_r_dir) = if path.is_file() {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let data_r = bb_fs::resolve_case_insensitive_child(parent, "Data/r").ok();
        (path.to_path_buf(), data_r)
    } else {
        let scores = bb_fs::resolve_case_insensitive_child(path, "scores.db")
            .map_err(|e| e.into_ipc_error())?;
        let data_r = bb_fs::resolve_case_insensitive_child(path, "Data/r").ok();
        (scores, data_r)
    };
    if !scores_path.is_file() {
        return Ok(Vec::new());
    }

    let db = read_stable_scores_db(&scores_path, strict_process_check)
        .map_err(|e| e.into_ipc_error())?;
    let data_r_files = collect_case_insensitive_osr_map(data_r_dir.as_deref());

    let mut records = Vec::new();
    for (beatmap_md5, entries) in db.scores_by_beatmap {
        for entry in entries {
            // osu!stable names replays in Data/r as {beatmap_md5}-{file_time}.osr
            // where file_time = date_ticks - 504_911_232_000_000_000
            let file_time = entry.date_ticks.saturating_sub(504_911_232_000_000_000);
            let mut candidates = vec![
                format!("{beatmap_md5}-{file_time}.osr"),
                format!("{beatmap_md5}-{}.osr", entry.date_ticks),
            ];
            if !entry.replay_hash.is_empty() {
                candidates.push(format!("{}.osr", entry.replay_hash));
            }
            if entry.online_score_id > 0 {
                candidates.push(format!("{}.osr", entry.online_score_id));
            }

            let found_file = candidates
                .iter()
                .find_map(|cand| data_r_files.get(&cand.to_ascii_lowercase()))
                .map(|actual_name| format!("Data/r/{actual_name}"));

            let has_replay = found_file.is_some();
            let accuracy = calculate_stable_accuracy(
                entry.play_mode,
                entry.c300,
                entry.c100,
                entry.c50,
                entry.geki,
                entry.katu,
                entry.miss,
                entry.mods,
            );
            let rank = calculate_stable_rank(
                entry.play_mode,
                accuracy,
                entry.c300,
                entry.c100,
                entry.c50,
                entry.geki,
                entry.katu,
                entry.miss,
                entry.mods,
            )
            .to_string();
            let date = ticks_to_rfc3339(entry.date_ticks);
            let hp_graph = (!entry.hp_graph.is_empty()).then_some(entry.hp_graph);

            records.push(ScoreRecord {
                id: if entry.replay_hash.is_empty() {
                    format!("{beatmap_md5}_{}", entry.date_ticks)
                } else {
                    entry.replay_hash.clone()
                },
                beatmap_md5: beatmap_md5.clone(),
                beatmap_online_id: 0,
                beatmap_set_id: 0,
                beatmap_set_uuid: None,
                ruleset_id: entry.play_mode,
                player_name: entry.player_name,
                total_score: i64::from(entry.total_score),
                max_combo: i32::from(entry.max_combo),
                accuracy,
                rank,
                date,
                date_ticks: entry.date_ticks,
                mods: entry.mods,
                mods_json: None,
                replay_hash: entry.replay_hash,
                has_replay_file: has_replay,
                replay_file_path: found_file,
                is_lazer_score: false,
                source: ClientSourceType::Stable,
                c300: entry.c300,
                c100: entry.c100,
                c50: entry.c50,
                geki: entry.geki,
                katu: entry.katu,
                miss: entry.miss,
                perfect: entry.perfect,
                online_score_id: entry.online_score_id,
                additional_mods: entry.additional_mods,
                score_version: Some(entry.version),
                hp_graph,
            });
        }
    }
    Ok(records)
}

/// Enriches scanned scores with `(id, beatmapset_id)` from the local `beatmaps` SQLite table.
///
/// # Errors
/// Returns `IpcError` on SQLite query failure.
pub fn enrich_scores_from_beatmaps_table(
    conn: &rusqlite::Connection,
    records: &mut [ScoreRecord],
) -> Result<(), IpcError> {
    if records.is_empty() {
        return Ok(());
    }
    let mut stmt = conn
        .prepare("SELECT id, beatmapset_id FROM beatmaps WHERE LOWER(md5) = LOWER(?1) LIMIT 1")
        .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

    for record in records {
        let found: Option<(i64, i64)> = stmt
            .query_row([&record.beatmap_md5], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        if let Some((bm_id, set_id)) = found {
            if bm_id > 0 && record.beatmap_online_id <= 0 {
                record.beatmap_online_id = i32::try_from(bm_id).unwrap_or(0);
            }
            if set_id > 0 && record.beatmap_set_id <= 0 {
                record.beatmap_set_id = i32::try_from(set_id).unwrap_or(0);
            }
        }
    }
    Ok(())
}

pub(crate) fn lazer_scores_to_records(lazer_scores: Vec<LazerScore>) -> Vec<ScoreRecord> {
    lazer_scores
        .into_iter()
        .filter(|s| !s.delete_pending)
        .map(|s| {
            let replay_file = s
                .files
                .iter()
                .find(|f| {
                    f.filename == "replay.osr"
                        || Path::new(&f.filename)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("osr"))
                })
                .or_else(|| s.files.first());
            let has_replay = replay_file.is_some();
            let replay_path = replay_file.map(|f| f.file_hash.clone());
            let online_score_id = if s.online_id > 0 {
                s.online_id
            } else if s.legacy_online_id > 0 {
                s.legacy_online_id
            } else {
                0
            };
            let date_ticks = iso_date_to_ticks(&s.date);
            let beatmap_set_uuid =
                (!s.beatmap_set_uuid.trim().is_empty()).then_some(s.beatmap_set_uuid);

            ScoreRecord {
                id: s.id,
                beatmap_md5: s.beatmap_md5,
                beatmap_online_id: s.beatmap_online_id,
                beatmap_set_id: s.beatmap_set_id,
                beatmap_set_uuid,
                ruleset_id: u8::try_from(s.ruleset_id.clamp(0, 255)).unwrap_or(0),
                player_name: s.user_name,
                total_score: s.total_score,
                max_combo: s.max_combo,
                accuracy: s.accuracy,
                rank: s.rank,
                date: s.date,
                date_ticks,
                mods: 0,
                mods_json: Some(s.mods_json),
                replay_hash: s.hash,
                has_replay_file: has_replay,
                replay_file_path: replay_path,
                is_lazer_score: true,
                source: ClientSourceType::Lazer,
                c300: 0,
                c100: 0,
                c50: 0,
                geki: 0,
                katu: 0,
                miss: 0,
                perfect: false,
                online_score_id,
                additional_mods: None,
                score_version: None,
                hp_graph: None,
            }
        })
        .collect()
}

/// Scans one Stable or Lazer source for scores, enriches with `beatmaps` metadata,
/// and atomically replaces that source's cached rows in `scores`.
///
/// # Errors
/// Returns `IpcError` for `Hybrid`, process-guard violation, missing/corrupt source, or SQLite failure.
pub fn scan_scores_with_lazer_reader(
    conn: &mut rusqlite::Connection,
    client_type: ClientSourceType,
    client_path: &Path,
    reader: Option<&dyn LazerDatabaseReader>,
    guard: &super::ProcessGuardFn,
) -> Result<Vec<ScoreRecord>, IpcError> {
    if client_type == ClientSourceType::Hybrid {
        return Err(IpcError::new(
            ErrorCode::InternalError,
            "scan_scores requires Stable or Lazer source, not Hybrid".to_string(),
        ));
    }

    let check_dir = if client_path.is_file() {
        client_path.parent()
    } else {
        Some(client_path)
    };
    let (stable_check, lazer_check) = match client_type {
        ClientSourceType::Stable => (check_dir, None),
        ClientSourceType::Lazer => (None, check_dir),
        ClientSourceType::Hybrid => (None, None),
    };
    guard(client_type, stable_check, lazer_check).map_err(|e| e.into_ipc_error())?;

    let mut records = match client_type {
        ClientSourceType::Stable => scan_stable_scores_from_disk(client_path, false)?,
        ClientSourceType::Lazer => {
            let lazer_scores = if let Some(injected) = reader {
                injected.read_scores().map_err(|e| e.into_ipc_error())?
            } else {
                let realm_path = if client_path.is_file() {
                    client_path.to_path_buf()
                } else {
                    let resolved_dir = resolve_lazer_storage_dir(client_path);
                    bb_fs::resolve_case_insensitive_child(&resolved_dir, "client.realm")
                        .map_err(|e| e.into_ipc_error())?
                };
                if !realm_path.is_file() {
                    return Err(IpcError::new(
                        ErrorCode::FileNotFound,
                        format!("client.realm not found at {}", realm_path.display()),
                    ));
                }
                let sidecar = SidecarRealmReader::new(&realm_path);
                sidecar.read_scores().map_err(|e| e.into_ipc_error())?
            };
            lazer_scores_to_records(lazer_scores)
        }
        ClientSourceType::Hybrid => Vec::new(),
    };

    enrich_scores_from_beatmaps_table(conn, &mut records)?;
    bb_sqlite::replace_scores_by_source(conn, client_type, &records)
        .map_err(|e| e.into_ipc_error())?;

    Ok(records)
}

#[tauri::command]
#[specta::specta]
pub async fn scan_scores(
    state: State<'_, AppState>,
    client_type: ClientSourceType,
    client_path: String,
) -> Result<Vec<ScoreRecord>, IpcError> {
    if client_type == ClientSourceType::Hybrid {
        return Err(IpcError::new(
            ErrorCode::InternalError,
            "scan_scores requires Stable or Lazer source, not Hybrid".to_string(),
        ));
    }

    let path = PathBuf::from(&client_path);
    if !path.exists() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            format!("Client path not found: {client_path}"),
        ));
    }

    let db_conn = state.db_conn.clone();
    tokio::task::spawn_blocking(move || {
        let mut conn = db_conn.lock();
        scan_scores_with_lazer_reader(
            &mut conn,
            client_type,
            &path,
            None,
            &bb_fs::process::ensure_osu_client_not_running,
        )
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

pub(super) fn format_replay_export_filename(
    player: &str,
    artist: Option<&str>,
    title: Option<&str>,
    diff: Option<&str>,
    date: &str,
    ruleset_id: u8,
    fallback_id: &str,
) -> String {
    let mode_str = match ruleset_id {
        1 => "Taiko",
        2 => "Catch",
        3 => "OsuMania",
        _ => "Osu",
    };

    let p = if player.trim().is_empty() {
        "Player"
    } else {
        player.trim()
    };

    let song_part = match (
        artist.filter(|a| !a.trim().is_empty()),
        title.filter(|t| !t.trim().is_empty()),
    ) {
        (Some(a), Some(t)) => format!("{} - {}", a.trim(), t.trim()),
        (None, Some(t)) => t.trim().to_string(),
        (Some(a), None) => a.trim().to_string(),
        (None, None) => String::new(),
    };

    let diff_part = diff
        .filter(|d| !d.trim().is_empty())
        .map_or_else(String::new, |d| format!(" [{}]", d.trim()));

    let date_clean = if date.len() >= 10 {
        &date[..10]
    } else {
        date.trim()
    };

    let date_mode = if date_clean.is_empty() {
        format!(" {mode_str}")
    } else {
        format!(" ({date_clean}) {mode_str}")
    };

    let raw_stem = if song_part.is_empty() {
        if diff_part.is_empty() {
            fallback_id.to_string()
        } else {
            format!("{p}{diff_part}{date_mode}")
        }
    } else {
        format!("{p} - {song_part}{diff_part}{date_mode}")
    };

    let safe_stem = sanitize_archive_filename(&raw_stem);
    format!("{safe_stem}.osr")
}

/// Computes scoped score, replay, and Chốt chặn 1 dependency pin counts and byte estimates.
///
/// # Errors
/// Returns `IpcError` on SQLite query failure.
pub fn compute_score_backup_preview(
    conn: &rusqlite::Connection,
    settings: &AppSettings,
    options: &ScoreBackupPreviewOptions,
) -> Result<ScoreBackupPreviewDto, IpcError> {
    let rows = bb_sqlite::query_replay_dependencies_for_backup(
        conn,
        options.source_client,
        options.selected_set_ids.as_deref(),
        options.include_orphaned_and_exported_replays,
    )
    .map_err(|e| e.into_ipc_error())?;

    let score_count = rows.len();
    let replay_count = rows
        .iter()
        .filter(|r| r.file_path.as_deref().is_some_and(|p| !p.trim().is_empty()))
        .count();

    let candidates: Vec<bb_core::dependency::ReplayDependencyCandidate> =
        rows.into_iter().map(Into::into).collect();
    let plan = bb_core::dependency::plan_chot_chan_1(&candidates);

    let pinned_beatmap_count = plan
        .pinned_dependencies
        .iter()
        .filter(|p| {
            matches!(
                p.reason,
                DependencyPinReason::TrainerDiff
                    | DependencyPinReason::LocallyEdited
                    | DependencyPinReason::OutdatedOnline
            )
        })
        .count();
    let pinned_set_count = plan.sets_to_package_locally.len();

    let stable_songs_root = settings
        .osu_stable_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(|dir| bb_fs::resolve_case_insensitive_child(Path::new(dir), "Songs").ok());

    let mut stmt = conn
        .prepare("SELECT disk_size_bytes, folder_name, data_source FROM beatmapsets WHERE id = ?1")
        .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

    let mut pinned_estimated_bytes = 0u64;
    for local_set in &plan.sets_to_package_locally {
        let row_opt: Option<(Option<i64>, String, String)> = stmt
            .query_row([local_set.set_id], |r| {
                Ok((
                    r.get(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                ))
            })
            .optional()
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

        let bytes = if let Some((disk_size, db_folder, data_source)) = row_opt {
            if let Some(sz) = disk_size.and_then(|v| u64::try_from(v).ok()) {
                sz
            } else {
                let folder = if db_folder.trim().is_empty() {
                    local_set.folder_name.as_deref().unwrap_or("")
                } else {
                    db_folder.as_str()
                };
                let is_stable = local_set.source_client == ClientSourceType::Stable
                    || data_source == "osu_db"
                    || data_source == "local_scan";
                if is_stable && !folder.trim().is_empty() {
                    stable_songs_root
                        .as_deref()
                        .and_then(|root| bb_fs::resolve_case_insensitive_child(root, folder).ok())
                        .filter(|p| p.is_dir())
                        .map_or(0, |p| bb_fs::sum_directory_files_bytes(&p))
                } else {
                    0
                }
            }
        } else if local_set.source_client == ClientSourceType::Stable {
            if let Some(folder) = local_set
                .folder_name
                .as_deref()
                .filter(|f| !f.trim().is_empty())
            {
                stable_songs_root
                    .as_deref()
                    .and_then(|root| bb_fs::resolve_case_insensitive_child(root, folder).ok())
                    .filter(|p| p.is_dir())
                    .map_or(0, |p| bb_fs::sum_directory_files_bytes(&p))
            } else {
                0
            }
        } else {
            0
        };
        pinned_estimated_bytes = pinned_estimated_bytes.saturating_add(bytes);
    }

    Ok(ScoreBackupPreviewDto {
        score_count,
        replay_count,
        pinned_beatmap_count,
        pinned_set_count,
        pinned_estimated_bytes,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn preview_score_backup_scope(
    state: State<'_, AppState>,
    options: ScoreBackupPreviewOptions,
) -> Result<ScoreBackupPreviewDto, IpcError> {
    let db_conn = state.db_conn.clone();
    let settings = state.settings.read().clone();

    tokio::task::spawn_blocking(move || {
        let conn = db_conn.lock();
        compute_score_backup_preview(&conn, &settings, &options)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
