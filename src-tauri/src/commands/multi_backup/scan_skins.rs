use super::export_pipeline::ProcessGuardFn;
use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::ClientSourceType;
use bb_core::models::skin::SkinRecord;
use bb_osu_db::lazer_realm::{
    resolve_lazer_storage_dir, scan_lazer_skins_with_reader, SidecarRealmReader,
};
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
    let db = state.db_conn.clone();
    tokio::task::spawn_blocking(move || {
        let mut conn = db.lock();
        scan_skins_with_lazer_reader(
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

/// Window-independent skin scanner with injectable Lazer reader and process guard (`FR-03`, `TC-09`, `TC-15`).
///
/// Only accepts `ClientSourceType::Stable` or `ClientSourceType::Lazer`; rejects `Hybrid` with `ErrorCode::InternalError`.
///
/// # Errors
/// Returns `IpcError` on Tier-1 errors (process running, missing path/realm, sidecar or SQLite failure), preserving prior cache.
pub fn scan_skins_with_lazer_reader(
    conn: &mut rusqlite::Connection,
    client_type: ClientSourceType,
    client_path: &std::path::Path,
    lazer_reader_override: Option<&dyn LazerDatabaseReader>,
    process_guard_fn: &ProcessGuardFn,
) -> Result<Vec<SkinRecord>, IpcError> {
    if client_type == ClientSourceType::Hybrid {
        return Err(IpcError::new(
            ErrorCode::InternalError,
            "scan_skins requires Stable or Lazer client_type, not Hybrid",
        ));
    }

    if !client_path.exists() {
        return Err(IpcError::new(
            ErrorCode::FileNotFound,
            format!("Client path not found: {}", client_path.display()),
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
        ClientSourceType::Hybrid => unreachable!(),
    };
    process_guard_fn(client_type, stable_check, lazer_check).map_err(|e| e.into_ipc_error())?;

    let records = match client_type {
        ClientSourceType::Stable => {
            bb_fs::scan_stable_skins(client_path).map_err(|e| e.into_ipc_error())?
        }
        ClientSourceType::Lazer => {
            if let Some(reader) = lazer_reader_override {
                scan_lazer_skins_with_reader(client_path, reader).map_err(|e| e.into_ipc_error())?
            } else {
                let (lazer_base, realm_path) = if client_path.is_file() {
                    let parent = client_path.parent().unwrap_or(client_path);
                    (parent.to_path_buf(), client_path.to_path_buf())
                } else {
                    let resolved = resolve_lazer_storage_dir(client_path);
                    (resolved.clone(), resolved.join("client.realm"))
                };
                if !realm_path.is_file() {
                    return Err(IpcError::new(
                        ErrorCode::FileNotFound,
                        format!("client.realm not found at {}", realm_path.display()),
                    ));
                }
                let reader = SidecarRealmReader::new(&realm_path);
                scan_lazer_skins_with_reader(&lazer_base, &reader)
                    .map_err(|e| e.into_ipc_error())?
            }
        }
        ClientSourceType::Hybrid => unreachable!(),
    };

    bb_sqlite::replace_skins_by_source(conn, client_type, &records)
        .map_err(|e| e.into_ipc_error())?;

    Ok(records)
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
