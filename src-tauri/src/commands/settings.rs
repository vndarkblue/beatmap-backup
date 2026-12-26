use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::settings::{AppSettings, PublicAppSettings, SettingsPatch};
use keyring::Entry;
use tauri::State;

const KEYRING_SERVICE: &str = "osu-beatmap-backup";
const KEYRING_USER: &str = "beatconnect_api_key";

#[tauri::command]
#[specta::specta]
pub async fn get_settings(state: State<'_, AppState>) -> Result<PublicAppSettings, IpcError> {
    let s = state.settings.read().clone();
    let has_key = state.downloader.has_beatconnect_token();

    Ok(PublicAppSettings {
        theme: s.theme,
        locale: s.locale,
        osu_stable_dir: s.osu_stable_dir,
        osu_lazer_dir: s.osu_lazer_dir,
        download_directory: s.download_directory,
        mirrors: s.mirrors,
        auto_import_to_osu: s.auto_import_to_osu,
        no_video_default: s.no_video_default,
        max_parallel_downloads: s.max_parallel_downloads,
        wait_for_downloads_on_pause: s.wait_for_downloads_on_pause,
        remove_from_stable: s.remove_from_stable,
        remove_from_lazer: s.remove_from_lazer,
        skin_conflict_policy: s.skin_conflict_policy,
        smart_score_merge: s.smart_score_merge,
        collection_merge_mode: s.collection_merge_mode,
        check_updates: s.check_updates,
        has_beatconnect_api_key: has_key,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn update_settings(
    state: State<'_, AppState>,
    patch: SettingsPatch,
) -> Result<PublicAppSettings, IpcError> {
    {
        let mut s = state.settings.write();
        if let Some(theme) = patch.theme {
            s.theme = theme;
        }
        if let Some(locale) = patch.locale {
            s.locale = locale;
        }
        if let Some(stable) = patch.osu_stable_dir {
            s.osu_stable_dir = stable;
        }
        if let Some(lazer) = patch.osu_lazer_dir {
            s.osu_lazer_dir = lazer;
        }
        if let Some(dl_dir) = patch.download_directory {
            s.download_directory.clone_from(&dl_dir);
            let next_dir = dl_dir.map_or_else(
                || state.paths.data_dir.join("Downloads"),
                std::path::PathBuf::from,
            );
            state.downloader.set_dest_dir(next_dir);
        }
        if let Some(mirrors) = patch.mirrors {
            s.mirrors.clone_from(&mirrors);
            let mirror_ids: Vec<_> = mirrors
                .into_iter()
                .filter(|m| m.enabled)
                .map(|m| m.id)
                .collect();
            state.downloader.set_mirrors(mirror_ids);
        }
        if let Some(auto_import) = patch.auto_import_to_osu {
            s.auto_import_to_osu = auto_import;
        }
        if let Some(no_video) = patch.no_video_default {
            s.no_video_default = no_video;
            state.downloader.set_no_video(no_video);
        }
        if let Some(threads) = patch.max_parallel_downloads {
            s.max_parallel_downloads = threads;
            state.downloader.set_max_parallel_downloads(threads);
        }
        if let Some(wait) = patch.wait_for_downloads_on_pause {
            s.wait_for_downloads_on_pause = wait;
            state.downloader.set_wait_for_downloads_on_pause(wait);
        }
        if let Some(rem_stable) = patch.remove_from_stable {
            s.remove_from_stable = rem_stable;
        }
        if let Some(rem_lazer) = patch.remove_from_lazer {
            s.remove_from_lazer = rem_lazer;
        }
        if let Some(skin_policy) = patch.skin_conflict_policy {
            s.skin_conflict_policy = skin_policy;
        }
        if let Some(score_merge) = patch.smart_score_merge {
            s.smart_score_merge = score_merge;
        }
        if let Some(coll_mode) = patch.collection_merge_mode {
            s.collection_merge_mode = coll_mode;
        }
        if let Some(updates) = patch.check_updates {
            s.check_updates = updates;
        }
    }

    state.persist_settings().map_err(|e| e.into_ipc_error())?;
    get_settings(state).await
}

#[tauri::command]
#[specta::specta]
pub async fn reset_settings(state: State<'_, AppState>) -> Result<PublicAppSettings, IpcError> {
    let default_settings = AppSettings::default();
    let default_dl_dir = state.paths.data_dir.join("Downloads");
    let default_mirror_ids: Vec<_> = default_settings
        .mirrors
        .iter()
        .filter(|m| m.enabled)
        .map(|m| m.id)
        .collect();
    let default_no_video = default_settings.no_video_default;
    let default_threads = default_settings.max_parallel_downloads;
    let default_wait = default_settings.wait_for_downloads_on_pause;

    {
        let mut s = state.settings.write();
        *s = default_settings;
    }

    state.downloader.clear_all();
    state.downloader.set_dest_dir(default_dl_dir);
    state.downloader.set_mirrors(default_mirror_ids);
    state.downloader.set_no_video(default_no_video);
    state.downloader.set_max_parallel_downloads(default_threads);
    state
        .downloader
        .set_wait_for_downloads_on_pause(default_wait);
    state.downloader.set_beatconnect_token(None);

    if let Ok(entry) = Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        let _ = entry.delete_credential();
    }

    let settings_path = state.paths.data_dir.join("settings.json");
    if let Err(e) = std::fs::remove_file(&settings_path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.into_ipc_error());
        }
    }

    let db_conn = state.db_conn.clone();
    tokio::task::spawn_blocking(move || -> Result<(), IpcError> {
        let conn = db_conn.lock();
        conn.execute_batch(
            "DELETE FROM scores;
             DELETE FROM skins;
             DELETE FROM collection_map_cache;
             DELETE FROM collection_catalog;
             DELETE FROM md5_resolution_cache;
             DELETE FROM beatmaps;
             DELETE FROM beatmapsets;
             DELETE FROM meta WHERE key != 'schema_version';
             VACUUM;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )
        .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        Ok(())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))??;

    get_settings(state).await
}

#[tauri::command]
#[specta::specta]
pub async fn set_beatconnect_token(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<(), IpcError> {
    let entry = Entry::new(KEYRING_SERVICE, KEYRING_USER).map_err(|e| e.into_ipc_error())?;

    match token {
        Some(ref t) if !t.trim().is_empty() => {
            entry
                .set_password(t.trim())
                .map_err(|e| e.into_ipc_error())?;
            state
                .downloader
                .set_beatconnect_token(Some(t.trim().to_string()));
        }
        _ => {
            let _ = entry.delete_credential();
            state.downloader.set_beatconnect_token(None);
        }
    }

    Ok(())
}
