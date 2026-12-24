use crate::error::IntoIpcError;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::system::{ShellOpenRequest, ShellOpenTarget};
use bb_fs::path_guards::{guard_external_url, guard_shell_open_path};
use std::path::Path;
use std::process::Command;

#[tauri::command]
#[specta::specta]
pub async fn open_in_shell(request: ShellOpenRequest) -> Result<(), IpcError> {
    if let ShellOpenTarget::Folder(ref folder_str) = request.target {
        let path = Path::new(folder_str);
        if !path.exists() {
            if let Some(parent) = path.parent() {
                if parent.exists() && parent.is_dir() {
                    let _ = std::fs::create_dir_all(path);
                }
            }
        }
    }

    let (program, args) = build_shell_open_command(&request.target, std::env::consts::OS)?;
    Command::new(program)
        .args(args)
        .spawn()
        .map_err(|e| IpcError::new(ErrorCode::IoError, e.to_string()))?;

    Ok(())
}

/// Builds the OS-specific shell command `(program, args)` to safely open a folder, reveal an item, or launch a guarded URL (`FR-07`).
///
/// # Errors
/// Returns `IpcError` if `guard_shell_open_path` or `guard_external_url` rejects the target or if `target_os` is unsupported.
pub fn build_shell_open_command(
    target: &ShellOpenTarget,
    target_os: &str,
) -> Result<(String, Vec<String>), IpcError> {
    match target {
        ShellOpenTarget::Folder(folder_str) => {
            guard_shell_open_path(Path::new(folder_str)).map_err(|e| e.into_ipc_error())?;
            let prog = match target_os {
                "windows" => "explorer",
                "macos" => "open",
                "linux" => "xdg-open",
                other => {
                    return Err(IpcError::new(
                        ErrorCode::InternalError,
                        format!("Unsupported OS for open_in_shell: {other}"),
                    ));
                }
            };
            Ok((prog.to_string(), vec![folder_str.clone()]))
        }
        ShellOpenTarget::Item(item_str) => {
            let path = Path::new(item_str);
            guard_shell_open_path(path).map_err(|e| e.into_ipc_error())?;
            match target_os {
                "windows" => Ok(("explorer".to_string(), vec![format!("/select,{item_str}")])),
                "macos" => Ok(("open".to_string(), vec!["-R".to_string(), item_str.clone()])),
                "linux" => {
                    let parent = path
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or(path)
                        .to_string_lossy()
                        .to_string();
                    Ok(("xdg-open".to_string(), vec![parent]))
                }
                other => Err(IpcError::new(
                    ErrorCode::InternalError,
                    format!("Unsupported OS for open_in_shell: {other}"),
                )),
            }
        }
        ShellOpenTarget::Url(url_str) => {
            guard_external_url(url_str).map_err(|e| e.into_ipc_error())?;
            match target_os {
                "windows" => Ok((
                    "cmd".to_string(),
                    vec![
                        "/c".to_string(),
                        "start".to_string(),
                        String::new(),
                        url_str.clone(),
                    ],
                )),
                "macos" => Ok(("open".to_string(), vec![url_str.clone()])),
                "linux" => Ok(("xdg-open".to_string(), vec![url_str.clone()])),
                other => Err(IpcError::new(
                    ErrorCode::InternalError,
                    format!("Unsupported OS for open_in_shell: {other}"),
                )),
            }
        }
    }
}

#[tauri::command]
#[specta::specta]
pub async fn select_directory(title: Option<String>) -> Result<Option<String>, IpcError> {
    tokio::task::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new();
        if let Some(t) = title {
            dialog = dialog.set_title(&t);
        }
        let res = dialog.pick_folder();
        Ok(res.map(|p| p.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::IoError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
pub async fn select_backup_file() -> Result<Option<String>, IpcError> {
    tokio::task::spawn_blocking(move || {
        let res = rfd::FileDialog::new()
            .set_title("Select Beatmap Backup File")
            .add_filter("Beatmap Backup (*.bbak, *.json)", &["bbak", "json"])
            .pick_file();
        Ok(res.map(|p| p.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::IoError, e.to_string()))?
}

#[tauri::command]
#[specta::specta]
pub async fn select_save_backup_file(
    default_name: Option<String>,
) -> Result<Option<String>, IpcError> {
    tokio::task::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save Beatmap Backup")
            .add_filter("Beatmap Backup (*.bbak)", &["bbak"]);
        if let Some(name) = default_name {
            dialog = dialog.set_file_name(&name);
        }
        let res = dialog.save_file();
        Ok(res.map(|p| p.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::IoError, e.to_string()))?
}
