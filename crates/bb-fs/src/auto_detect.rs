use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedOsuPaths {
    pub stable_dir: Option<PathBuf>,
    pub lazer_dir: Option<PathBuf>,
}

/// Automatically searches standard locations and the Windows Registry for osu! installations.
#[must_use]
pub fn auto_detect_osu_paths() -> DetectedOsuPaths {
    DetectedOsuPaths {
        stable_dir: detect_osu_stable_dir(),
        lazer_dir: detect_osu_lazer_dir(),
    }
}

/// Discovers osu!stable directory using Windows Registry and default folder locations.
#[must_use]
pub fn detect_osu_stable_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        // 1. Try Windows Registry HKCU\Software\osu!
        if let Ok(path) = query_registry_stable_path() {
            if is_valid_stable_dir(&path) {
                return Some(path);
            }
        }
    }

    // 2. Try %LOCALAPPDATA%\osu! (default installer location)
    if let Ok(local_appdata) = std::env::var("LOCALAPPDATA") {
        let path = PathBuf::from(local_appdata).join("osu!");
        if is_valid_stable_dir(&path) {
            return Some(path);
        }
    }

    // 3. Common fallback drive locations
    for drive in &["C:\\osu!", "D:\\osu!", "E:\\osu!"] {
        let path = PathBuf::from(drive);
        if is_valid_stable_dir(&path) {
            return Some(path);
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let wine_paths = [
                PathBuf::from(&home)
                    .join(".wine")
                    .join("drive_c")
                    .join("osu!"),
                PathBuf::from(&home)
                    .join(".local")
                    .join("share")
                    .join("osu-wine")
                    .join("osu!"),
            ];
            for p in &wine_paths {
                if is_valid_stable_dir(p) {
                    return Some(p.clone());
                }
            }
        }
    }

    None
}

/// Discovers osu!lazer directory and parses `storage.ini` if present.
#[must_use]
pub fn detect_osu_lazer_dir() -> Option<PathBuf> {
    let base_lazer_dir = get_default_lazer_data_dir()?;
    if !base_lazer_dir.exists() {
        return None;
    }

    // Check storage.ini redirect
    let storage_ini = base_lazer_dir.join("storage.ini");
    if storage_ini.is_file() {
        if let Some(redirected) = resolve_storage_ini(&storage_ini) {
            if is_valid_lazer_dir(&redirected) {
                return Some(redirected);
            }
        }
    }

    if is_valid_lazer_dir(&base_lazer_dir) {
        return Some(base_lazer_dir);
    }

    None
}

/// Parses `<lazer_root>/storage.ini` for custom `FullPath` overrides.
#[must_use]
pub fn resolve_storage_ini(ini_path: &Path) -> Option<PathBuf> {
    let content = fs::read_to_string(ini_path).ok()?;
    parse_lazer_storage_ini_content(&content).filter(|p| p.exists())
}

fn is_valid_stable_dir(path: &Path) -> bool {
    path.is_dir() && (path.join("osu!.db").is_file() || path.join("osu!.exe").is_file())
}

fn is_valid_lazer_dir(path: &Path) -> bool {
    path.is_dir() && (path.join("client.realm").is_file() || path.join("storage.ini").is_file())
}

/// Pure helper resolving the default osu!lazer data directory on Linux (`FR-07`).
/// Prioritizes `$XDG_DATA_HOME/osu` (standard on Arch Linux / XDG setups), then Flatpak, then `~/.local/share/osu`.
#[must_use]
pub fn resolve_linux_lazer_data_dir(
    xdg_data_home: Option<&Path>,
    home_dir: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(xdg) = xdg_data_home.filter(|p| !p.as_os_str().is_empty()) {
        return Some(xdg.join("osu"));
    }

    if let Some(home) = home_dir.filter(|p| !p.as_os_str().is_empty()) {
        let flatpak_dir = home
            .join(".var")
            .join("app")
            .join("sh.ppy.osu")
            .join("data")
            .join("osu");
        if flatpak_dir.exists() {
            return Some(flatpak_dir);
        }
        return Some(home.join(".local").join("share").join("osu"));
    }

    None
}

fn get_default_lazer_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return Some(PathBuf::from(appdata).join("osu"));
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return Some(
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("osu"),
            );
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
        let home = std::env::var_os("HOME").map(PathBuf::from);
        return resolve_linux_lazer_data_dir(xdg.as_deref(), home.as_deref());
    }

    #[allow(unreachable_code)]
    None
}

#[cfg(windows)]
fn query_registry_stable_path() -> Result<PathBuf, ()> {
    use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
    use winreg::RegKey;

    // 1. HKCU\Software\osu! -> osupath
    let user_reg = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(osu_key) = user_reg.open_subkey("Software\\osu!") {
        if let Ok(path_str) = osu_key.get_value::<String, _>("osupath") {
            let path = PathBuf::from(path_str);
            if path.exists() {
                return Ok(path);
            }
        }
    }

    // 2. HKCR\osu!\shell\open\command -> "path\to\osu!.exe" "%1"
    let classes_reg = RegKey::predef(HKEY_CLASSES_ROOT);
    if let Ok(cmd_key) = classes_reg.open_subkey("osu!\\shell\\open\\command") {
        if let Ok(cmd_str) = cmd_key.get_value::<String, _>("") {
            let trimmed = cmd_str.trim().trim_matches('"');
            let exe_str = trimmed.split('"').next().unwrap_or(trimmed);
            let exe_path = PathBuf::from(exe_str);
            if let Some(parent) = exe_path.parent() {
                if parent.exists() {
                    return Ok(parent.to_path_buf());
                }
            }
        }
    }

    Err(())
}

/// Parses `storage.ini` content for `FullPath`, stripping UTF-8 BOM, whitespace, and surrounding quotes (`FR-01`).
#[must_use]
pub fn parse_lazer_storage_ini_content(content: &str) -> Option<PathBuf> {
    let without_bom = content.strip_prefix('\u{feff}').unwrap_or(content);
    for line in without_bom.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with(';')
            || trimmed.starts_with('[')
        {
            continue;
        }
        if let Some((raw_key, raw_val)) = trimmed.split_once('=') {
            if raw_key.trim().eq_ignore_ascii_case("FullPath") {
                let mut val = raw_val.trim();
                if val.len() >= 2
                    && ((val.starts_with('"') && val.ends_with('"'))
                        || (val.starts_with('\'') && val.ends_with('\'')))
                {
                    val = val[1..val.len() - 1].trim();
                }
                if !val.is_empty() {
                    return Some(PathBuf::from(val));
                }
            }
        }
    }
    None
}

/// Resolves the actual osu!lazer storage directory by reading `<lazer_dir>/storage.ini`,
/// falling back to `lazer_dir` if absent, malformed, or pointing to a non-existent path (`FR-01`).
#[must_use]
pub fn resolve_lazer_storage_dir(lazer_dir: &Path) -> PathBuf {
    let ini_path = lazer_dir.join("storage.ini");
    if ini_path.is_file() {
        if let Some(target) = resolve_storage_ini(&ini_path) {
            return target;
        }
    }
    lazer_dir.to_path_buf()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_storage_ini_parsing() {
        let temp = tempfile::tempdir().unwrap();
        let target_dir = temp.path().join("custom_lazer_storage");
        fs::create_dir_all(&target_dir).unwrap();

        let ini_file = temp.path().join("storage.ini");
        let ini_content = format!(
            "[Storage]\nFullPath = {}\nSaveFormat = Realm\n",
            target_dir.to_string_lossy()
        );
        fs::write(&ini_file, ini_content).unwrap();

        let resolved = resolve_storage_ini(&ini_file);
        assert_eq!(resolved, Some(target_dir));
    }
}
