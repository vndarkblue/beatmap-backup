use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::ClientSourceType;
use bb_core::models::score::ScoreRecord;
use bb_fs::path_guards::sanitize_archive_filename;
use bb_osu_db::lazer_realm::SidecarRealmReader;
use bb_osu_db::scores_db::read_stable_scores_db;
use bb_osu_db::LazerDatabaseReader;
use std::path::{Path, PathBuf};
use tauri::State;

pub(super) fn scan_stable_scores_from_disk(
    path: &Path,
    strict_process_check: bool,
) -> Result<Vec<ScoreRecord>, IpcError> {
    let scores_path = if path.is_file() {
        path.to_path_buf()
    } else {
        path.join("scores.db")
    };
    if !scores_path.is_file() {
        return Ok(Vec::new());
    }

    let db = read_stable_scores_db(&scores_path, strict_process_check)
        .map_err(|e| e.into_ipc_error())?;
    let data_r = if path.is_file() {
        path.parent()
            .unwrap_or_else(|| Path::new("."))
            .join("Data")
            .join("r")
    } else {
        path.join("Data").join("r")
    };

    let mut records = Vec::new();
    for (beatmap_md5, entries) in db.scores_by_beatmap {
        for entry in entries {
            // osu!stable names replays in Data/r as {beatmap_md5}-{file_time}.osr
            // where file_time = date_ticks - 504_911_232_000_000_000
            let file_time = entry.date_ticks.saturating_sub(504_911_232_000_000_000);
            let file_time_path = data_r.join(format!("{beatmap_md5}-{file_time}.osr"));
            let ticks_path = data_r.join(format!("{beatmap_md5}-{}.osr", entry.date_ticks));
            let hash_path = if entry.replay_hash.is_empty() {
                None
            } else {
                Some(data_r.join(format!("{}.osr", entry.replay_hash)))
            };
            let id_path = if entry.online_score_id > 0 {
                Some(data_r.join(format!("{}.osr", entry.online_score_id)))
            } else {
                None
            };

            let found_file = if file_time_path.is_file() {
                Some(format!("Data/r/{beatmap_md5}-{file_time}.osr"))
            } else if ticks_path.is_file() {
                Some(format!("Data/r/{beatmap_md5}-{}.osr", entry.date_ticks))
            } else if hash_path.as_ref().is_some_and(|p| p.is_file()) {
                Some(format!("Data/r/{}.osr", entry.replay_hash))
            } else if id_path.as_ref().is_some_and(|p| p.is_file()) {
                Some(format!("Data/r/{}.osr", entry.online_score_id))
            } else {
                None
            };

            let has_replay = found_file.is_some();

            let date_str = if entry.date_ticks > 621_355_968_000_000_000 {
                let secs = (entry.date_ticks - 621_355_968_000_000_000) / 10_000_000;
                chrono::DateTime::from_timestamp(secs, 0)
                    .map_or_else(String::new, |dt| dt.format("%Y-%m-%d").to_string())
            } else {
                String::new()
            };

            records.push(ScoreRecord {
                id: if entry.replay_hash.is_empty() {
                    format!("{beatmap_md5}_{}", entry.date_ticks)
                } else {
                    entry.replay_hash.clone()
                },
                beatmap_md5: beatmap_md5.clone(),
                beatmap_online_id: 0,
                beatmap_set_id: 0,
                ruleset_id: entry.play_mode,
                player_name: entry.player_name,
                total_score: i64::from(entry.total_score),
                max_combo: i32::from(entry.max_combo),
                accuracy: 100.0,
                rank: "A".to_string(),
                date: date_str,
                date_ticks: entry.date_ticks,
                mods: entry.mods,
                mods_json: None,
                replay_hash: entry.replay_hash,
                has_replay_file: has_replay,
                replay_file_path: found_file,
                is_lazer_score: false,
                source: ClientSourceType::Stable,
            });
        }
    }
    Ok(records)
}

#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_lines)]
pub async fn scan_scores(
    state: State<'_, AppState>,
    client_type: ClientSourceType,
    client_path: String,
) -> Result<Vec<ScoreRecord>, IpcError> {
    let path = PathBuf::from(&client_path);
    if !path.exists() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            format!("Client path not found: {client_path}"),
        ));
    }

    let db_conn = state.db_conn.clone();
    tokio::task::spawn_blocking(move || {
        let check_dir = if path.is_file() {
            path.parent()
        } else {
            Some(path.as_path())
        };
        let (stable_check, lazer_check) = match client_type {
            ClientSourceType::Stable => (check_dir, None),
            ClientSourceType::Lazer => (None, check_dir),
            ClientSourceType::Hybrid => (check_dir, check_dir),
        };
        bb_fs::process::ensure_osu_client_not_running(client_type, stable_check, lazer_check)
            .map_err(|e| e.into_ipc_error())?;

        let records = match client_type {
            ClientSourceType::Stable => scan_stable_scores_from_disk(&path, true)?,
            ClientSourceType::Lazer | ClientSourceType::Hybrid => {
                let realm_path = if path.is_file() {
                    path
                } else {
                    path.join("client.realm")
                };
                if !realm_path.is_file() {
                    return Err(IpcError::new(
                        ErrorCode::FileNotFound,
                        format!("client.realm not found at {}", realm_path.display()),
                    ));
                }
                let reader = SidecarRealmReader::new(&realm_path);
                let lazer_scores = reader.read_scores().map_err(|e| e.into_ipc_error())?;
                let mut records = Vec::new();
                for s in lazer_scores {
                    let replay_file = s
                        .files
                        .iter()
                        .find(|f| {
                            f.filename == "replay.osr"
                                || std::path::Path::new(&f.filename)
                                    .extension()
                                    .is_some_and(|ext| ext.eq_ignore_ascii_case("osr"))
                        })
                        .or_else(|| s.files.first());
                    let has_replay = replay_file.is_some();
                    let replay_path = replay_file.map(|f| f.file_hash.clone());

                    records.push(ScoreRecord {
                        id: s.id,
                        beatmap_md5: s.beatmap_md5,
                        beatmap_online_id: s.beatmap_online_id,
                        beatmap_set_id: 0,
                        ruleset_id: u8::try_from(s.ruleset_id).unwrap_or(0),
                        player_name: s.user_name,
                        total_score: s.total_score,
                        max_combo: s.max_combo,
                        accuracy: s.accuracy,
                        rank: s.rank,
                        date: s.date,
                        date_ticks: 0,
                        mods: 0,
                        mods_json: Some(s.mods_json),
                        replay_hash: s.hash,
                        has_replay_file: has_replay,
                        replay_file_path: replay_path,
                        is_lazer_score: true,
                        source: ClientSourceType::Lazer,
                    });
                }
                records
            }
        };

        {
            let mut conn = db_conn.lock();
            if let Err(e) = bb_sqlite::upsert_scores(&mut conn, &records) {
                tracing::warn!("Failed to cache scores to SQLite: {e}");
            }
        }

        Ok(records)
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
