use crate::error::IntoIpcError;
use crate::events::{InspectProgressEvent, RestoreProgressEvent, RestoreProgressPayload};
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::ClientSourceType;
use bb_core::models::restore::{
    LazerStagingResult, RestoreExecutionOptions, RestoreInspectionResult, RestoreResult,
};
use bb_osu_db::InstalledBeatmapsCache;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tauri::State;
use tauri_specta::Event;

fn load_cached_installed_for_client(
    conn: &rusqlite::Connection,
    target_client: ClientSourceType,
) -> InstalledBeatmapsCache {
    let mut cache = InstalledBeatmapsCache::default();
    let where_clause = match target_client {
        ClientSourceType::Stable => "WHERE s.data_source IN ('osu_db', 'local_scan')",
        ClientSourceType::Lazer => "WHERE s.lazer_uuid IS NOT NULL OR s.data_source = 'lazer_db'",
        ClientSourceType::Hybrid => "",
    };

    let sql_sets = format!("SELECT s.id FROM beatmapsets s {where_clause}");
    if let Ok(mut stmt) = conn.prepare(&sql_sets) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, i64>(0)) {
            for id in rows.flatten() {
                if id > 0 {
                    cache.set_ids.insert(id);
                }
            }
        }
    }

    let sql_md5s = format!(
        "SELECT b.md5 FROM beatmaps b JOIN beatmapsets s ON s.id = b.beatmapset_id {where_clause}"
    );
    if let Ok(mut stmt) = conn.prepare(&sql_md5s) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for md5 in rows.flatten() {
                if !md5.is_empty() {
                    cache.md5s.insert(md5.to_ascii_lowercase());
                }
            }
        }
    }

    cache
}

fn extract_leading_osz_set_id(path: &Path) -> Option<i32> {
    let stem = path.file_stem()?.to_str()?;
    let digits: String = stem.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i32>().ok().filter(|&id| id > 0)
}

#[tauri::command]
#[specta::specta]
pub async fn inspect_restore_bundle(
    window: tauri::Window,
    state: State<'_, AppState>,
    bundle_path: String,
    target_client: ClientSourceType,
    target_path: String,
) -> Result<RestoreInspectionResult, IpcError> {
    let db_conn = state.db_conn.clone();
    tokio::task::spawn_blocking(move || {
        let cache = {
            let conn = db_conn.lock();
            load_cached_installed_for_client(&conn, target_client)
        };
        let win = window.clone();
        bb_osu_db::inspect_restore_bundle_logic_with_cache(
            Path::new(&bundle_path),
            target_client,
            Path::new(&target_path),
            Some(&cache),
            Some(&mut |payload| {
                let _ = InspectProgressEvent(payload).emit(&win);
            }),
        )
        .map_err(|e| e.into_ipc_error())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
pub async fn execute_restore_stable(
    window: tauri::Window,
    state: State<'_, AppState>,
    bundle_path: String,
    stable_path: String,
    mut options: RestoreExecutionOptions,
) -> Result<RestoreResult, IpcError> {
    if options.restore_beatmaps
        && options
            .downloaded_osz_dir
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
    {
        options.downloaded_osz_dir = Some(
            state
                .downloader
                .get_dest_dir()
                .to_string_lossy()
                .to_string(),
        );
    }

    tokio::task::spawn_blocking(move || {
        bb_osu_db::restore_stable_installation(
            Path::new(&bundle_path),
            Path::new(&stable_path),
            &options,
            |stage, cur, tot| {
                let payload = RestoreProgressPayload {
                    step: if stage == "beatmaps" { 1 } else { 2 },
                    stage: stage.to_string(),
                    current: cur,
                    total: tot,
                    item_name: format!("{stage} {cur}/{tot}"),
                    message: format!("Restoring {stage}..."),
                };
                let _ = RestoreProgressEvent(payload).emit(&window);
            },
        )
        .map_err(|e| e.into_ipc_error())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_lines)]
pub async fn stage_restore_lazer(
    window: tauri::Window,
    state: State<'_, AppState>,
    bundle_path: String,
    staging_path: String,
    options: RestoreExecutionOptions,
) -> Result<LazerStagingResult, IpcError> {
    let default_dl_dir = state.downloader.get_dest_dir();
    tokio::task::spawn_blocking(move || {
        let b_path = Path::new(&bundle_path);
        let s_path = Path::new(&staging_path);
        let loaded_manifest = bb_osu_db::load_manifest(b_path).ok().map(|(m, _)| m);

        if options.restore_collections {
            if let Some(ref manifest) = loaded_manifest {
                if !manifest.collections.is_empty() {
                    let staging_coll_dir = s_path.join("Collections");
                    let _ = std::fs::create_dir_all(&staging_coll_dir);
                    let target_coll_db_path = staging_coll_dir.join("collection.db");
                    let stable_db = bb_osu_db::collection_db::StableCollectionDatabase {
                        version: 20_250_108,
                        collections: manifest
                            .collections
                            .iter()
                            .map(|c| bb_osu_db::collection_db::StableCollection {
                                name: c.name.clone(),
                                beatmap_md5s: c.md5_list.clone(),
                            })
                            .collect(),
                    };
                    let _ = bb_osu_db::collection_db::write_stable_collections(
                        &target_coll_db_path,
                        &stable_db,
                        false,
                    );
                }
            }
        }

        let mut res = bb_fs::stage_lazer_restore(b_path, s_path, &options, |stage, cur, tot| {
            let payload = RestoreProgressPayload {
                step: 1,
                stage: stage.to_string(),
                current: cur,
                total: tot,
                item_name: format!("{stage} {cur}/{tot}"),
                message: format!("Staging {stage} for osu!lazer..."),
            };
            let _ = RestoreProgressEvent(payload).emit(&window);
        })
        .map_err(|e| e.into_ipc_error())?;

        // Also stage matching .osz archives downloaded from mirrors during Step 1
        if options.restore_beatmaps {
            if let Some(ref manifest) = loaded_manifest {
                let mut expected_set_ids: HashSet<i32> = manifest
                    .sets
                    .iter()
                    .filter(|s| s.id > 0)
                    .map(|s| s.id)
                    .collect();
                for pin in &manifest.pinned_dependencies {
                    if pin.beatmap_set_id > 0 {
                        expected_set_ids.insert(pin.beatmap_set_id);
                    }
                }

                let dl_dir = options
                    .downloaded_osz_dir
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map_or_else(|| default_dl_dir.clone(), PathBuf::from);

                if !expected_set_ids.is_empty() && dl_dir.is_dir() {
                    let staging_beatmaps = s_path.join("Beatmaps");
                    let _ = std::fs::create_dir_all(&staging_beatmaps);
                    let mut existing_staged: HashSet<String> =
                        res.staged_beatmaps.iter().cloned().collect();

                    if let Ok(entries) = std::fs::read_dir(&dl_dir) {
                        for entry in entries.flatten() {
                            let src = entry.path();
                            if !src.is_file()
                                || !src
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .is_some_and(|e| e.eq_ignore_ascii_case("osz"))
                            {
                                continue;
                            }
                            let Some(id) = extract_leading_osz_set_id(&src) else {
                                continue;
                            };
                            if !expected_set_ids.contains(&id) {
                                continue;
                            }
                            if let Some(file_name) = src.file_name().and_then(|n| n.to_str()) {
                                let safe_name =
                                    bb_fs::path_guards::sanitize_archive_filename(file_name);
                                let dest = staging_beatmaps.join(safe_name);
                                let src_canon =
                                    dunce::canonicalize(&src).unwrap_or_else(|_| src.clone());
                                let dest_canon =
                                    dunce::canonicalize(&dest).unwrap_or_else(|_| dest.clone());
                                if src_canon != dest_canon && std::fs::copy(&src, &dest).is_err() {
                                    continue;
                                }
                                let dest_str = dest.to_string_lossy().to_string();
                                if existing_staged.insert(dest_str.clone()) {
                                    res.staged_beatmaps.push(dest_str);
                                }
                            }
                        }
                    }
                }
            }
        }

        let staging_coll_file = s_path.join("Collections").join("collection.db");
        if res.staged_collection_path.is_none() && staging_coll_file.is_file() {
            res.staged_collection_path = Some(staging_coll_file.to_string_lossy().to_string());
        }
        res.total_files = res.staged_beatmaps.len()
            + res.staged_skins.len()
            + res.staged_replays.len()
            + usize::from(res.staged_collection_path.is_some());

        Ok(res)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
pub async fn trigger_lazer_import(
    lazer_executable_path: String,
    file_paths: Vec<String>,
) -> Result<usize, IpcError> {
    tokio::task::spawn_blocking(move || {
        let mut exe_path = PathBuf::from(&lazer_executable_path);
        if !exe_path.is_file() {
            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                let fallback_exe = Path::new(&local_app_data)
                    .join("osulazer")
                    .join("current")
                    .join("osu!.exe");
                if fallback_exe.is_file() {
                    exe_path = fallback_exe;
                }
            }
        }
        let paths: Vec<PathBuf> = file_paths.iter().map(PathBuf::from).collect();
        bb_fs::dispatch_lazer_cli_import(&exe_path, &paths).map_err(|e| e.into_ipc_error())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
