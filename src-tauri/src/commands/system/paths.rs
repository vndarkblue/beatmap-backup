use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::ClientSourceType;
use bb_core::models::system::{
    AppInfoDto, DetectedOsuPathsDto, PathValidationResultDto, PathValidationTarget,
    ProcessCheckResultDto,
};
use bb_fs::auto_detect::auto_detect_osu_paths;
use bb_fs::process::{ensure_osu_client_not_running, is_osu_process_running};
use bb_osu_db::lazer_realm::resolve_lazer_storage_dir;
use std::path::{Path, PathBuf};
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn get_app_info(state: State<'_, AppState>) -> Result<AppInfoDto, IpcError> {
    Ok(AppInfoDto {
        version: env!("CARGO_PKG_VERSION").to_string(),
        is_portable: state.paths.is_portable,
        distribution_type: state.paths.distribution_type(),
        data_dir: state.paths.data_dir.to_string_lossy().to_string(),
        logs_dir: state.paths.logs_dir.to_string_lossy().to_string(),
        temp_dir: state.paths.temp_dir.to_string_lossy().to_string(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn detect_osu_paths() -> Result<DetectedOsuPathsDto, IpcError> {
    let detected = tokio::task::spawn_blocking(auto_detect_osu_paths)
        .await
        .map_err(|e| IpcError::new(ErrorCode::IoError, e.to_string()))?;
    Ok(DetectedOsuPathsDto {
        stable_dir: detected.stable_dir.map(|p| p.to_string_lossy().to_string()),
        lazer_dir: detected.lazer_dir.map(|p| p.to_string_lossy().to_string()),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn check_osu_running(
    install_dir: Option<String>,
) -> Result<ProcessCheckResultDto, IpcError> {
    let target = install_dir.as_deref().map(Path::new);
    let res = is_osu_process_running(target).map_err(|e| e.into_ipc_error())?;

    Ok(ProcessCheckResultDto {
        running: res.running,
        process_name: res.process_name,
        process_id: res.process_id,
        executable_path: res.executable_path,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn validate_osu_path(
    target: PathValidationTarget,
    path: String,
) -> Result<PathValidationResultDto, IpcError> {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() {
        return Ok(PathValidationResultDto {
            valid: false,
            error: Some("Path cannot be empty".to_string()),
        });
    }

    tokio::task::spawn_blocking(move || {
        let dir_path = PathBuf::from(&trimmed);
        if target == PathValidationTarget::Download {
            if !dir_path.exists() {
                return Ok(PathValidationResultDto {
                    valid: false,
                    error: Some("Download path does not exist".to_string()),
                });
            }
            if !dir_path.is_dir() {
                return Ok(PathValidationResultDto {
                    valid: false,
                    error: Some("Download path is not a directory".to_string()),
                });
            }
            let is_readonly = dir_path
                .metadata()
                .map_or(true, |m| m.permissions().readonly());
            if is_readonly {
                return Ok(PathValidationResultDto {
                    valid: false,
                    error: Some("No write permission in download path".to_string()),
                });
            }
            return Ok(PathValidationResultDto {
                valid: true,
                error: None,
            });
        }

        if !dir_path.exists() {
            return Ok(PathValidationResultDto {
                valid: false,
                error: Some(format!("Directory does not exist: {trimmed}")),
            });
        }

        let proc_res = match target {
            PathValidationTarget::Stable => {
                ensure_osu_client_not_running(ClientSourceType::Stable, Some(&dir_path), None)
            }
            PathValidationTarget::Lazer => {
                ensure_osu_client_not_running(ClientSourceType::Lazer, None, Some(&dir_path))
            }
            PathValidationTarget::Download => Ok(()),
        };
        if proc_res.is_err() {
            return Ok(PathValidationResultDto {
                valid: false,
                error: Some("osu! is currently running. Please close osu! first.".to_string()),
            });
        }

        match target {
            PathValidationTarget::Stable => {
                let db_path = dir_path.join("osu!.db");
                if !db_path.is_file() {
                    return Ok(PathValidationResultDto {
                        valid: false,
                        error: Some(format!("osu!.db not found in {trimmed}")),
                    });
                }
            }
            PathValidationTarget::Lazer => {
                let resolved = resolve_lazer_storage_dir(&dir_path);
                let realm_path = resolved.join("client.realm");
                if !realm_path.is_file() {
                    return Ok(PathValidationResultDto {
                        valid: false,
                        error: Some(format!("client.realm not found in {trimmed}")),
                    });
                }
            }
            PathValidationTarget::Download => {}
        }

        Ok(PathValidationResultDto {
            valid: true,
            error: None,
        })
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
