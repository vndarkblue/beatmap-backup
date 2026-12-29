use crate::error::FsError;
use bb_core::models::backup::ClientSourceType;
use serde::{Deserialize, Serialize};
use std::path::Path;
use sysinfo::{ProcessesToUpdate, System};

/// Diagnostic result of an osu! process check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessCheckResult {
    pub running: bool,
    pub process_name: Option<String>,
    pub process_id: Option<u32>,
    pub executable_path: Option<String>,
}

fn detect_target_client_kind(dir: &Path) -> ClientSourceType {
    let is_lazer_dir = crate::path_guards::resolve_case_insensitive_child(dir, "client.realm")
        .is_ok_and(|p| p.is_file())
        || crate::path_guards::resolve_case_insensitive_child(dir, "storage.ini")
            .is_ok_and(|p| p.is_file());
    if is_lazer_dir {
        ClientSourceType::Lazer
    } else {
        ClientSourceType::Stable
    }
}

/// Checks whether an osu! process is currently active.
///
/// If `target_install_dir` is specified (and non-empty), detects whether it is an
/// osu!lazer data directory (`client.realm` or `storage.ini`) or an osu!stable directory
/// and checks the matching client type. If `target_install_dir` is `None` or empty,
/// checks both Stable and Lazer (`Hybrid`).
///
/// # Errors
/// Returns `FsError` if process inspection fails.
pub fn is_osu_process_running(
    target_install_dir: Option<&Path>,
) -> Result<ProcessCheckResult, FsError> {
    let target_install_dir = target_install_dir.filter(|p| !p.as_os_str().is_empty());
    match target_install_dir {
        None => find_running_osu_client(ClientSourceType::Hybrid, None, None),
        Some(dir) => match detect_target_client_kind(dir) {
            ClientSourceType::Lazer => {
                find_running_osu_client(ClientSourceType::Lazer, None, Some(dir))
            }
            ClientSourceType::Stable | ClientSourceType::Hybrid => {
                find_running_osu_client(ClientSourceType::Stable, Some(dir), None)
            }
        },
    }
}

/// Convenience guard asserting that osu! is not running.
///
/// # Errors
/// Returns `FsError::OsuProcessRunning` if an instance is detected.
pub fn ensure_osu_not_running(target_install_dir: Option<&Path>) -> Result<(), FsError> {
    let check = is_osu_process_running(target_install_dir)?;
    if check.running {
        let name = check.process_name.unwrap_or_else(|| "osu!".to_string());
        return Err(FsError::OsuProcessRunning { process_name: name });
    }
    Ok(())
}

/// Snapshot of an observed OS process for deterministic cross-platform osu! client classification (`FR-04`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedProcess {
    pub pid: u32,
    pub name: String,
    pub exe_path: Option<std::path::PathBuf>,
    pub cmdline: Vec<String>,
}

fn exe_matches_target_dir(exe_path: &Path, exe_norm: &str, target_dir: &Path) -> bool {
    let t_norm = target_dir
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase();
    if t_norm.is_empty() {
        return true;
    }
    if exe_norm == t_norm || exe_norm.starts_with(&format!("{t_norm}/")) {
        return true;
    }
    if let (Ok(target_canon), Ok(exe_canon)) = (
        dunce::canonicalize(target_dir),
        dunce::canonicalize(exe_path),
    ) {
        return exe_canon.starts_with(&target_canon);
    }
    false
}

/// Pure classifier checking whether an observed process belongs to a running osu! client (`FR-04`).
#[must_use]
pub fn matches_running_osu_client(
    proc_info: &ObservedProcess,
    client_kind: ClientSourceType,
    target_dir: Option<&Path>,
) -> bool {
    let target_dir = target_dir.filter(|p| !p.as_os_str().is_empty());
    let name_lower = proc_info.name.to_ascii_lowercase();
    let exe_norm = proc_info
        .exe_path
        .as_ref()
        .map(|p| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase());
    let cmd_norm: Vec<String> = proc_info
        .cmdline
        .iter()
        .map(|s| s.replace('\\', "/").to_ascii_lowercase())
        .collect();

    // Negative guard: never match our own sidecar reader or app binary.
    let is_excluded = |s: &str| {
        s.contains("lazer-realm-reader") || s.contains("osu-backup") || s.contains("beatmap-backup")
    };
    if is_excluded(&name_lower)
        || exe_norm.as_deref().is_some_and(is_excluded)
        || cmd_norm.iter().any(|c| is_excluded(c))
    {
        return false;
    }

    // Lazer classification: Windows Local\osulazer, Linux AUR source (`dotnet .../osu!.dll`),
    // AUR binary (`/opt/osu-lazer/osu!`), AppImage (`/.mount_osu...`), Flatpak (`/app/bin/osu!`).
    let is_lazer = name_lower == "osu-lazer"
        || name_lower == "osu-lazer.exe"
        || name_lower == "osu!"
        || (name_lower == "osu!.exe"
            && (exe_norm
                .as_deref()
                .is_some_and(|e| e.contains("/osulazer/") || e.contains("osu.game"))
                || cmd_norm
                    .iter()
                    .any(|c| c.contains("/osulazer/") || c.contains("osu.game"))))
        || ((name_lower == "dotnet" || name_lower == "dotnet.exe")
            && cmd_norm.iter().any(|c| {
                c.ends_with("/osu!.dll")
                    || c == "osu!.dll"
                    || c.ends_with("/osu.game.dll")
                    || c.contains("/osu-lazer/")
            }))
        || exe_norm.as_deref().is_some_and(|e| {
            e.contains("/osu-lazer/") || e.contains("/.mount_osu") || e.ends_with("/app/bin/osu!")
        })
        || cmd_norm.iter().any(|c| {
            c.contains("osu.appimage") || c.contains("sh.ppy.osu") || c.contains("/osu-lazer/")
        });

    // Stable classification: Linux Wine wrapper running `osu!.exe` (checked BEFORE native `osu!.exe`
    // because Wine can set `comm == "osu!.exe"` while `exe_path` points to `/usr/bin/wine64-preloader`),
    // or native Windows `osu!.exe` (non-Lazer).
    let is_wine =
        name_lower.starts_with("wine") || exe_norm.as_deref().is_some_and(|e| e.contains("/wine"));
    let is_stable = if is_lazer {
        false
    } else if is_wine {
        name_lower == "osu!.exe"
            || cmd_norm
                .iter()
                .any(|c| (c.ends_with("/osu!.exe") || c == "osu!.exe") && !c.contains("/osulazer/"))
    } else if name_lower == "osu!.exe" {
        match target_dir {
            Some(t_dir) => match (proc_info.exe_path.as_deref(), exe_norm.as_deref()) {
                (Some(exe_p), Some(e_norm)) => exe_matches_target_dir(exe_p, e_norm, t_dir),
                _ => true, // Fail safe when OS denies exe inspection.
            },
            None => true,
        }
    } else {
        false
    };

    match client_kind {
        ClientSourceType::Stable => is_stable,
        ClientSourceType::Lazer => is_lazer,
        ClientSourceType::Hybrid => is_stable || is_lazer,
    }
}

/// Scans active OS processes and returns the first running osu! client matching `client_kind` (`FR-04`).
///
/// # Errors
/// Returns `FsError` if process inspection fails.
pub fn find_running_osu_client(
    client_kind: ClientSourceType,
    stable_dir: Option<&Path>,
    lazer_dir: Option<&Path>,
) -> Result<ProcessCheckResult, FsError> {
    let stable_dir = stable_dir.filter(|p| !p.as_os_str().is_empty());
    let lazer_dir = lazer_dir.filter(|p| !p.as_os_str().is_empty());

    let mut system = System::new();
    system.refresh_processes(ProcessesToUpdate::All, true);
    let self_pid = std::process::id();

    for (pid, process) in system.processes() {
        let pid_u32 = pid.as_u32();
        if pid_u32 == self_pid {
            continue;
        }

        let obs = ObservedProcess {
            pid: pid_u32,
            name: process.name().to_string_lossy().to_string(),
            exe_path: process.exe().map(Path::to_path_buf),
            cmdline: process
                .cmd()
                .iter()
                .map(|s| s.to_string_lossy().to_string())
                .collect(),
        };

        let matched = match client_kind {
            ClientSourceType::Stable => {
                matches_running_osu_client(&obs, ClientSourceType::Stable, stable_dir)
            }
            ClientSourceType::Lazer => {
                matches_running_osu_client(&obs, ClientSourceType::Lazer, lazer_dir)
            }
            ClientSourceType::Hybrid => {
                matches_running_osu_client(&obs, ClientSourceType::Stable, stable_dir)
                    || matches_running_osu_client(&obs, ClientSourceType::Lazer, lazer_dir)
            }
        };

        if matched {
            return Ok(ProcessCheckResult {
                running: true,
                process_name: Some(obs.name),
                process_id: Some(obs.pid),
                executable_path: obs.exe_path.map(|p| p.to_string_lossy().into_owned()),
            });
        }
    }

    Ok(ProcessCheckResult {
        running: false,
        process_name: None,
        process_id: None,
        executable_path: None,
    })
}

/// Asserts that the requested osu! client (`Stable`, `Lazer`, or both for `Hybrid`) is not running (`FR-04`).
///
/// # Errors
/// Returns `FsError::OsuProcessRunning` if the target client is active.
pub fn ensure_osu_client_not_running(
    client_kind: ClientSourceType,
    stable_dir: Option<&Path>,
    lazer_dir: Option<&Path>,
) -> Result<(), FsError> {
    let check = find_running_osu_client(client_kind, stable_dir, lazer_dir)?;
    if check.running {
        let name = check.process_name.unwrap_or_else(|| "osu!".to_string());
        return Err(FsError::OsuProcessRunning { process_name: name });
    }

    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_process_check_runs_without_panic() {
        let res = is_osu_process_running(None);
        assert!(res.is_ok());
    }

    #[test]
    fn test_wine_comm_osu_exe_matches_stable_even_with_target_dir() {
        let proc_info = ObservedProcess {
            pid: 4242,
            name: "osu!.exe".to_string(),
            exe_path: Some(PathBuf::from("/usr/bin/wine64-preloader")),
            cmdline: vec![],
        };
        assert!(matches_running_osu_client(
            &proc_info,
            ClientSourceType::Stable,
            Some(Path::new("/home/player/osu-stable"))
        ));
        assert!(matches_running_osu_client(
            &proc_info,
            ClientSourceType::Hybrid,
            Some(Path::new("/home/player/osu-stable"))
        ));
        assert!(!matches_running_osu_client(
            &proc_info,
            ClientSourceType::Lazer,
            Some(Path::new("/home/player/osu-stable"))
        ));
    }

    #[test]
    fn test_empty_target_dir_fails_safe_and_matches_stable() {
        let exe_path = Path::new(r"D:\Other\osu!\osu!.exe");
        assert!(exe_matches_target_dir(
            exe_path,
            "d:/other/osu!/osu!.exe",
            Path::new("")
        ));

        let proc_info = ObservedProcess {
            pid: 123,
            name: "osu!.exe".to_string(),
            exe_path: Some(exe_path.to_path_buf()),
            cmdline: vec![r"D:\Other\osu!\osu!.exe".to_string()],
        };
        assert!(matches_running_osu_client(
            &proc_info,
            ClientSourceType::Stable,
            Some(Path::new(""))
        ));
        assert!(is_osu_process_running(Some(Path::new(""))).is_ok());
    }

    #[test]
    fn test_detect_target_client_kind_for_lazer_markers_case_insensitive() {
        let temp = tempfile::tempdir().unwrap();

        let stable_dir = temp.path().join("stable_dir");
        std::fs::create_dir_all(&stable_dir).unwrap();
        std::fs::write(stable_dir.join("osu!.db"), b"db").unwrap();
        assert_eq!(
            detect_target_client_kind(&stable_dir),
            ClientSourceType::Stable
        );
        assert!(is_osu_process_running(Some(&stable_dir)).is_ok());

        let lazer_realm_dir = temp.path().join("lazer_realm_dir");
        std::fs::create_dir_all(&lazer_realm_dir).unwrap();
        std::fs::write(lazer_realm_dir.join("Client.Realm"), b"realm").unwrap();
        assert_eq!(
            detect_target_client_kind(&lazer_realm_dir),
            ClientSourceType::Lazer
        );
        assert!(is_osu_process_running(Some(&lazer_realm_dir)).is_ok());

        let lazer_ini_dir = temp.path().join("lazer_ini_dir");
        std::fs::create_dir_all(&lazer_ini_dir).unwrap();
        std::fs::write(lazer_ini_dir.join("STORAGE.INI"), b"FullPath = D:\\lazer").unwrap();
        assert_eq!(
            detect_target_client_kind(&lazer_ini_dir),
            ClientSourceType::Lazer
        );
        assert!(is_osu_process_running(Some(&lazer_ini_dir)).is_ok());
    }
}
