use bb_core::models::system::AppDistributionType;
use std::fs;
use std::path::{Path, PathBuf};

/// Application directories resolved according to Portable vs Installed execution mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub is_portable: bool,
    pub data_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub temp_dir: PathBuf,
}

impl AppPaths {
    /// Ensures that all required application directories exist on disk.
    ///
    /// # Errors
    /// Returns `std::io::Error` if directory creation fails.
    pub fn ensure_directories_exist(&self) -> Result<(), std::io::Error> {
        fs::create_dir_all(&self.data_dir)?;
        fs::create_dir_all(&self.logs_dir)?;
        fs::create_dir_all(&self.temp_dir)?;
        Ok(())
    }

    /// Determines the distribution type based on target OS and portable flag.
    #[must_use]
    pub fn distribution_type(&self) -> AppDistributionType {
        if cfg!(target_os = "linux") {
            if std::env::var("APPIMAGE").is_ok() {
                AppDistributionType::LinuxAppimage
            } else {
                AppDistributionType::LinuxOther
            }
        } else if self.is_portable {
            AppDistributionType::WinPortable
        } else {
            AppDistributionType::WinInstaller
        }
    }
}

/// Resolves application data directories based on executable location and portable markers.
///
/// If `custom_installed_data_dir` is provided (e.g. from Tauri `app.path().app_data_dir()`),
/// it will be used when not in portable mode; otherwise falls back to system APPDATA.
#[must_use]
pub fn resolve_app_data_dir(
    exe_path: Option<&Path>,
    custom_installed_data_dir: Option<PathBuf>,
) -> AppPaths {
    let current_exe = exe_path
        .map(Path::to_path_buf)
        .or_else(|| std::env::current_exe().ok());

    let is_portable = current_exe
        .as_ref()
        .is_some_and(|exe| check_is_portable(exe));

    if is_portable {
        let exe_dir = current_exe
            .as_ref()
            .and_then(|p| p.parent())
            .unwrap_or_else(|| Path::new("."));
        let data_dir = exe_dir.join("data");
        AppPaths {
            is_portable: true,
            logs_dir: data_dir.join("logs"),
            temp_dir: data_dir.join("temp"),
            data_dir,
        }
    } else {
        let data_dir = custom_installed_data_dir.unwrap_or_else(default_system_app_data_dir);
        AppPaths {
            is_portable: false,
            logs_dir: data_dir.join("logs"),
            temp_dir: data_dir.join("temp"),
            data_dir,
        }
    }
}

/// Checks if executable is in portable mode:
/// - A sibling directory named `data` exists next to executable
/// - A marker file named `.portable` exists next to executable
/// - The executable filename contains `"portable"` (case-insensitive)
#[must_use]
pub fn check_is_portable(exe_path: &Path) -> bool {
    let Some(parent) = exe_path.parent() else {
        return false;
    };

    if parent.join("data").is_dir() {
        return true;
    }

    if parent.join(".portable").is_file() {
        return true;
    }

    if let Some(name) = exe_path.file_name().and_then(|n| n.to_str()) {
        if name.to_ascii_lowercase().contains("portable") {
            return true;
        }
    }

    false
}

fn default_system_app_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("osu-beatmap-backup");
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("osu-beatmap-backup");
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            return PathBuf::from(xdg).join("osu-beatmap-backup");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("osu-beatmap-backup");
        }
    }

    PathBuf::from("data")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_portable_detection_by_marker_file() {
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join("app.exe");
        fs::write(&exe, b"").unwrap();

        assert!(!check_is_portable(&exe));

        let marker = temp.path().join(".portable");
        fs::write(&marker, b"").unwrap();
        assert!(check_is_portable(&exe));
    }

    #[test]
    fn test_portable_detection_by_data_dir() {
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join("app.exe");
        fs::write(&exe, b"").unwrap();

        let data_dir = temp.path().join("data");
        fs::create_dir(&data_dir).unwrap();
        assert!(check_is_portable(&exe));
    }

    #[test]
    fn test_portable_detection_by_name() {
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join("osu-backup-portable.exe");
        fs::write(&exe, b"").unwrap();
        assert!(check_is_portable(&exe));
    }

    #[test]
    fn test_distribution_type_resolution() {
        let portable_paths = AppPaths {
            is_portable: true,
            data_dir: PathBuf::from("data"),
            logs_dir: PathBuf::from("data/logs"),
            temp_dir: PathBuf::from("data/temp"),
        };
        let installed_paths = AppPaths {
            is_portable: false,
            data_dir: PathBuf::from("data"),
            logs_dir: PathBuf::from("data/logs"),
            temp_dir: PathBuf::from("data/temp"),
        };

        if cfg!(windows) {
            assert_eq!(
                portable_paths.distribution_type(),
                AppDistributionType::WinPortable
            );
            assert_eq!(
                installed_paths.distribution_type(),
                AppDistributionType::WinInstaller
            );
        }
    }
}
