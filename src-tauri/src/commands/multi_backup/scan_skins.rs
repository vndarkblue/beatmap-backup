use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::ClientSourceType;
use bb_core::models::skin::SkinRecord;
use bb_osu_db::lazer_realm::{filter_user_skins, SidecarRealmReader};
use bb_osu_db::LazerDatabaseReader;
use std::path::PathBuf;
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn scan_skins(
    state: State<'_, AppState>,
    client_type: ClientSourceType,
    client_path: String,
) -> Result<Vec<SkinRecord>, IpcError> {
    let path = PathBuf::from(&client_path);
    if !path.exists() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            format!("Client path not found: {client_path}"),
        ));
    }

    let db = state.db_conn.clone();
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
            ClientSourceType::Stable => {
                bb_fs::scan_stable_skins(&path).map_err(|e| e.into_ipc_error())?
            }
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
                let files_dir = realm_path.parent().map(|p| p.join("files"));
                let reader = SidecarRealmReader::new(&realm_path);
                let lazer_skins = reader.read_skins().map_err(|e| e.into_ipc_error())?;
                let user_skins = filter_user_skins(lazer_skins);
                let mut list = Vec::new();
                for s in user_skins {
                    let filenames: Vec<&str> =
                        s.files.iter().map(|f| f.filename.as_str()).collect();
                    let classification = bb_fs::classify_skin_files(&filenames);

                    let mut total_bytes = 0u64;
                    if let Some(ref dir) = files_dir {
                        for f in &s.files {
                            let hash = f.file_hash.to_ascii_lowercase();
                            if hash.len() >= 3 {
                                let file_path = dir.join(&hash[0..1]).join(&hash[0..2]).join(&hash);
                                if let Ok(meta) = std::fs::metadata(&file_path) {
                                    total_bytes += meta.len();
                                }
                            }
                        }
                    }

                    list.push(SkinRecord {
                        id: s.id,
                        name: s.name,
                        creator: s.creator,
                        source: ClientSourceType::Lazer,
                        classification,
                        file_count: s.files.len(),
                        total_bytes,
                        folder_or_hash_path: s.hash,
                        is_protected: s.protected,
                        delete_pending: s.delete_pending,
                    });
                }
                list
            }
        };

        {
            let mut conn = db.lock();
            let _ = bb_sqlite::clear_skins_by_source(&conn, client_type);
            if let Err(e) = bb_sqlite::upsert_skins(&mut conn, &records) {
                tracing::warn!("Failed to cache skins to SQLite: {e}");
            }
        }

        Ok(records)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
pub async fn get_cached_skins(state: State<'_, AppState>) -> Result<Vec<SkinRecord>, IpcError> {
    let db = state.db_conn.clone();
    tokio::task::spawn_blocking(move || {
        let conn = db.lock();
        bb_sqlite::get_all_skins(&conn).map_err(|e| e.into_ipc_error())
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
