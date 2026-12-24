use crate::error::FsError;
use serde::{Deserialize, Serialize};
use std::path::Path;
use sysinfo::{ProcessesToUpdate, System};

/// Target process names across operating systems.
const OSU_PROCESS_NAMES: &[&str] = &["osu!.exe", "osu!", "osu-lazer", "osu-lazer.exe"];

/// Diagnostic result of an osu! process check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessCheckResult {
    pub running: bool,
    pub process_name: Option<String>,
    pub process_id: Option<u32>,
    pub executable_path: Option<String>,
}

/// Checks whether an osu! process is currently active.
///
/// If `target_install_dir` is specified, matches whether the running osu! executable
/// resides within that directory. If the OS denies reading executable path (e.g. elevated),
/// it fails safe by reporting `running = true`.
///
/// # Errors
/// Returns `FsError::OsuProcessRunning` if invoked via guard, or returns diagnostic result.
pub fn is_osu_process_running(
    target_install_dir: Option<&Path>,
) -> Result<ProcessCheckResult, FsError> {
    let mut system = System::new();
    system.refresh_processes(ProcessesToUpdate::All, true);

    for (pid, process) in system.processes() {
        let name_os = process.name();
        let name_str = name_os.to_string_lossy();
        let name_lower = name_str.to_ascii_lowercase();

        let is_osu_match = OSU_PROCESS_NAMES
            .iter()
            .any(|&osu_name| name_lower == osu_name.to_ascii_lowercase());

        if is_osu_match {
            let pid_u32 = pid.as_u32();
            let exe_path_opt = process.exe();

            if let Some(target_dir) = target_install_dir {
                if let Some(exe_path) = exe_path_opt {
                    if let (Ok(target_canon), Ok(exe_canon)) = (
                        dunce::canonicalize(target_dir),
                        dunce::canonicalize(exe_path),
                    ) {
                        if exe_canon.starts_with(&target_canon) {
                            return Ok(ProcessCheckResult {
                                running: true,
                                process_name: Some(name_str.to_string()),
                                process_id: Some(pid_u32),
                                executable_path: Some(exe_path.to_string_lossy().to_string()),
                            });
                        }
                    }
                } else {
                    // Fail safe: couldn't inspect exe path, assume running
                    return Ok(ProcessCheckResult {
                        running: true,
                        process_name: Some(name_str.to_string()),
                        process_id: Some(pid_u32),
                        executable_path: None,
                    });
                }
            } else {
                return Ok(ProcessCheckResult {
                    running: true,
                    process_name: Some(name_str.to_string()),
                    process_id: Some(pid_u32),
                    executable_path: exe_path_opt.map(|p| p.to_string_lossy().to_string()),
                });
            }
        }
    }

    Ok(ProcessCheckResult {
        running: false,
        process_name: None,
        process_id: None,
        executable_path: None,
    })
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
    if !t_norm.is_empty() && (exe_norm == t_norm || exe_norm.starts_with(&format!("{t_norm}/"))) {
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
    client_kind: bb_core::models::backup::ClientSourceType,
    target_dir: Option<&Path>,
) -> bool {
    use bb_core::models::backup::ClientSourceType;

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

    // Stable classification: native Windows `osu!.exe` (non-Lazer) or Linux Wine wrapper running `osu!.exe`.
    let is_stable = if is_lazer {
        false
    } else if name_lower == "osu!.exe" {
        match target_dir {
            Some(t_dir) => match (proc_info.exe_path.as_deref(), exe_norm.as_deref()) {
                (Some(exe_p), Some(e_norm)) => exe_matches_target_dir(exe_p, e_norm, t_dir),
                _ => true, // Fail safe when OS denies exe inspection.
            },
            None => true,
        }
    } else if name_lower.starts_with("wine")
        || exe_norm.as_deref().is_some_and(|e| e.contains("/wine"))
    {
        cmd_norm
            .iter()
            .any(|c| (c.ends_with("/osu!.exe") || c == "osu!.exe") && !c.contains("/osulazer/"))
    } else {
        false
    };

    match client_kind {
        ClientSourceType::Stable => is_stable,
        ClientSourceType::Lazer => is_lazer,
        ClientSourceType::Hybrid => is_stable || is_lazer,
    }
}

/// Asserts that the requested osu! client (`Stable`, `Lazer`, or both for `Hybrid`) is not running (`FR-04`).
///
/// # Errors
/// Returns `FsError::OsuProcessRunning` if the target client is active.
pub fn ensure_osu_client_not_running(
    client_kind: bb_core::models::backup::ClientSourceType,
    stable_dir: Option<&Path>,
    lazer_dir: Option<&Path>,
) -> Result<(), FsError> {
    use bb_core::models::backup::ClientSourceType;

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
            return Err(FsError::OsuProcessRunning {
                process_name: obs.name,
            });
        }
    }

    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_process_check_runs_without_panic() {
        let res = is_osu_process_running(None);
        assert!(res.is_ok());
    }
}
