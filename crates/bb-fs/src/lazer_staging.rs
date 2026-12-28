use crate::error::{FsError, PathGuardError};
use bb_core::models::restore::{LazerStagingResult, RestoreExecutionOptions};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const SOURCE_SUBDIRS: [&str; 3] = ["stable", "lazer", "hybrid"];

fn collect_files_with_ext(
    dir: &Path,
    ext: &str,
    seen_canon: &mut HashSet<PathBuf>,
    out: &mut Vec<PathBuf>,
) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext))
            {
                let canon = dunce::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if seen_canon.insert(canon) {
                    out.push(path);
                }
            }
        }
    }
}

fn collect_bundle_category_files(
    bundle_root: &Path,
    bundle_is_dir: bool,
    category_dirs: &[&str],
    ext: &str,
) -> Vec<PathBuf> {
    let mut candidate_files = Vec::new();
    let mut seen_canon = HashSet::new();
    for dir_name in category_dirs {
        let dir = bundle_root.join(dir_name);
        if dir.is_dir() {
            collect_files_with_ext(&dir, ext, &mut seen_canon, &mut candidate_files);
            for source_sub in SOURCE_SUBDIRS {
                let sub_dir = dir.join(source_sub);
                if sub_dir.is_dir() {
                    collect_files_with_ext(&sub_dir, ext, &mut seen_canon, &mut candidate_files);
                }
            }
        }
    }
    if candidate_files.is_empty() && bundle_is_dir {
        collect_files_with_ext(bundle_root, ext, &mut seen_canon, &mut candidate_files);
    }
    candidate_files.sort();
    candidate_files
}

fn allocate_unique_staging_path(
    staging_dir: &Path,
    file_name: &str,
    used_lower: &mut HashSet<String>,
) -> PathBuf {
    let safe_name = crate::path_guards::sanitize_archive_filename(file_name);
    let (stem, ext) = match safe_name.rfind('.') {
        Some(dot_idx) if dot_idx > 0 => (&safe_name[..dot_idx], &safe_name[dot_idx..]),
        _ => (safe_name.as_str(), ""),
    };

    let mut chosen = safe_name.clone();
    if used_lower.contains(&chosen.to_lowercase()) || staging_dir.join(&chosen).exists() {
        for suffix in 2u32.. {
            let candidate = format!("{stem} ({suffix}){ext}");
            if !used_lower.contains(&candidate.to_lowercase())
                && !staging_dir.join(&candidate).exists()
            {
                chosen = candidate;
                break;
            }
        }
    }
    used_lower.insert(chosen.to_lowercase());
    staging_dir.join(chosen)
}

/// Returns `true` if `bundle_path` points to a structured backup directory bundle
/// (either a directory, or a `manifest.bbak` file alongside standard asset subdirectories).
#[must_use]
pub fn is_structured_bundle(bundle_path: &Path) -> bool {
    const ASSET_DIRS: [&str; 8] = [
        "beatmaps",
        "Beatmaps",
        "skins",
        "Skins",
        "replays",
        "Replays",
        "collections",
        "Collections",
    ];
    if bundle_path.is_dir() {
        return true;
    }
    let is_manifest_file = bundle_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("manifest.bbak"));
    if !is_manifest_file {
        return false;
    }
    let Some(parent) = bundle_path.parent() else {
        return false;
    };
    ASSET_DIRS.iter().any(|dir| parent.join(dir).is_dir())
}

/// Stages files from a backup bundle into a structured staging directory for osu!lazer import.
///
/// Directory structure created:
/// - `<staging_path>/Beatmaps/*.osz`
/// - `<staging_path>/Skins/*.osk`
/// - `<staging_path>/Replays/*.osr`
/// - `<staging_path>/Collections/collection.db`
///
/// Enforces the **Realm Read-Only Invariant**: never touches or modifies `client.realm`.
///
/// # Errors
/// Returns `FsError` if filesystem operations fail.
#[allow(clippy::too_many_lines)]
pub fn stage_lazer_restore<F>(
    bundle_path: &Path,
    staging_path: &Path,
    options: &RestoreExecutionOptions,
    mut progress_fn: F,
) -> Result<LazerStagingResult, FsError>
where
    F: FnMut(&str, usize, usize),
{
    let bundle_is_dir = bundle_path.is_dir();
    let structured_bundle = is_structured_bundle(bundle_path);
    let bundle_root = if bundle_is_dir {
        bundle_path
    } else {
        bundle_path.parent().unwrap_or_else(|| Path::new("."))
    };

    let staging_beatmaps = staging_path.join("Beatmaps");
    let staging_skins = staging_path.join("Skins");
    let staging_replays = staging_path.join("Replays");
    let staging_collections = staging_path.join("Collections");

    fs::create_dir_all(&staging_beatmaps)?;
    fs::create_dir_all(&staging_skins)?;
    fs::create_dir_all(&staging_replays)?;
    fs::create_dir_all(&staging_collections)?;

    let mut staged_beatmaps = Vec::new();
    let mut staged_skins = Vec::new();
    let mut staged_replays = Vec::new();
    let mut staged_collection_path = None;

    // 1. Stage Beatmaps (.osz) from structured bundle only (never scan parent dir of standalone .bbak)
    if options.restore_beatmaps && structured_bundle {
        let candidate_files = collect_bundle_category_files(
            bundle_root,
            bundle_is_dir,
            &["beatmaps", "Beatmaps"],
            "osz",
        );
        let mut used_lower = HashSet::new();
        let total = candidate_files.len();
        for (idx, src_path) in candidate_files.iter().enumerate() {
            if let Some(file_name) = src_path.file_name().and_then(|n| n.to_str()) {
                let dest =
                    allocate_unique_staging_path(&staging_beatmaps, file_name, &mut used_lower);
                fs::copy(src_path, &dest)?;
                staged_beatmaps.push(dest.to_string_lossy().to_string());
                progress_fn("beatmaps", idx + 1, total);
            }
        }
    }

    // 2. Stage Skins (.osk)
    if options.restore_skins && structured_bundle {
        let candidate_files =
            collect_bundle_category_files(bundle_root, bundle_is_dir, &["skins", "Skins"], "osk");
        let mut used_lower = HashSet::new();
        let total = candidate_files.len();
        for (idx, src_path) in candidate_files.iter().enumerate() {
            if let Some(file_name) = src_path.file_name().and_then(|n| n.to_str()) {
                let dest = allocate_unique_staging_path(&staging_skins, file_name, &mut used_lower);
                fs::copy(src_path, &dest)?;
                staged_skins.push(dest.to_string_lossy().to_string());
                progress_fn("skins", idx + 1, total);
            }
        }
    }

    // 3. Stage Replays (.osr)
    if options.restore_scores && structured_bundle {
        let candidate_files = collect_bundle_category_files(
            bundle_root,
            bundle_is_dir,
            &["replays", "Replays"],
            "osr",
        );
        let mut used_lower = HashSet::new();
        let total = candidate_files.len();
        for (idx, src_path) in candidate_files.iter().enumerate() {
            if let Some(file_name) = src_path.file_name().and_then(|n| n.to_str()) {
                let dest =
                    allocate_unique_staging_path(&staging_replays, file_name, &mut used_lower);
                fs::copy(src_path, &dest)?;
                staged_replays.push(dest.to_string_lossy().to_string());
                progress_fn("replays", idx + 1, total);
            }
        }
    }

    // 4. Stage Collections (collection.db)
    if options.restore_collections && structured_bundle {
        let mut collection_candidates = vec![
            bundle_root.join("collections").join("collection.db"),
            bundle_root.join("Collections").join("collection.db"),
        ];
        if bundle_is_dir {
            collection_candidates.push(bundle_root.join("collection.db"));
        }

        for cand in &collection_candidates {
            if cand.is_file() {
                let dest = staging_collections.join("collection.db");
                fs::copy(cand, &dest)?;
                staged_collection_path = Some(dest.to_string_lossy().to_string());
                progress_fn("collections", 1, 1);
                break;
            }
        }
    }

    let total_files = staged_beatmaps.len()
        + staged_skins.len()
        + staged_replays.len()
        + usize::from(staged_collection_path.is_some());

    Ok(LazerStagingResult {
        staging_dir: staging_path.to_string_lossy().to_string(),
        staged_beatmaps,
        staged_skins,
        staged_replays,
        staged_collection_path,
        total_files,
    })
}

/// Dispatches a batch of files to osu!lazer via its command-line import interface.
///
/// Spawns `lazer_executable_path "<file_path>"` for each item with a 150ms delay between dispatches.
///
/// On Windows, sets `CREATE_NO_WINDOW` (`0x08000000`) to prevent flashing console windows.
///
/// # Errors
/// Returns `FsError` if executable path is invalid, unauthorized, or process spawning fails.
pub fn dispatch_lazer_cli_import(
    lazer_executable_path: &Path,
    file_paths: &[PathBuf],
) -> Result<usize, FsError> {
    if !lazer_executable_path.is_file() {
        return Err(FsError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "osu!lazer executable not found: {}",
                lazer_executable_path.display()
            ),
        )));
    }

    let file_name = lazer_executable_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| FsError::InvalidExecutable("Empty or invalid executable name".to_string()))?
        .to_ascii_lowercase();

    let allowed_executables = ["osu!.exe", "osu.exe", "osu-lazer.exe", "osu!", "osu-lazer"];
    let is_authorized =
        allowed_executables.contains(&file_name.as_str()) || file_name.ends_with(".appimage");
    if !is_authorized {
        return Err(FsError::InvalidExecutable(format!(
            "Binary '{file_name}' is not an authorized osu! executable"
        )));
    }

    let allowed_extensions = ["osz", "osk", "osr", "db"];
    for p in file_paths {
        if !p.is_file() {
            return Err(FsError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("Staged import file does not exist: {}", p.display()),
            )));
        }

        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map_or_else(String::new, str::to_ascii_lowercase);

        if !allowed_extensions.contains(&ext.as_str()) {
            return Err(FsError::PathGuard(PathGuardError::DisallowedFileType));
        }
    }

    let mut count = 0;
    for chunk in file_paths.chunks(50) {
        let mut cmd = std::process::Command::new(lazer_executable_path);
        for p in chunk {
            cmd.arg(p);
        }

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let _child = cmd.spawn().map_err(|e| {
            FsError::LazerImportFailed(format!("Failed to spawn osu!lazer process: {e}"))
        })?;

        count += chunk.len();
        std::thread::sleep(std::time::Duration::from_millis(200));
    }

    Ok(count)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_stage_lazer_restore_full() {
        let temp_bundle = tempdir().unwrap();
        let bundle_dir = temp_bundle.path();

        let beatmaps_dir = bundle_dir.join("beatmaps");
        let skins_dir = bundle_dir.join("skins");
        let replays_dir = bundle_dir.join("replays");
        let coll_dir = bundle_dir.join("collections");
        fs::create_dir_all(&beatmaps_dir).unwrap();
        fs::create_dir_all(&skins_dir).unwrap();
        fs::create_dir_all(&replays_dir).unwrap();
        fs::create_dir_all(&coll_dir).unwrap();

        fs::write(beatmaps_dir.join("map1.osz"), b"dummy_osz_1").unwrap();
        fs::write(beatmaps_dir.join("map2.osz"), b"dummy_osz_2").unwrap();
        fs::write(skins_dir.join("skin1.osk"), b"dummy_osk").unwrap();
        fs::write(replays_dir.join("replay1.osr"), b"dummy_osr").unwrap();
        fs::write(coll_dir.join("collection.db"), b"dummy_coll").unwrap();

        let temp_staging = tempdir().unwrap();
        let staging_path = temp_staging.path();

        let options = RestoreExecutionOptions {
            restore_beatmaps: true,
            restore_skins: true,
            restore_scores: true,
            restore_collections: true,
            ..Default::default()
        };

        let mut progress_events = Vec::new();
        let result = stage_lazer_restore(bundle_dir, staging_path, &options, |stage, cur, tot| {
            progress_events.push((stage.to_string(), cur, tot));
        })
        .unwrap();

        assert_eq!(result.staged_beatmaps.len(), 2);
        assert_eq!(result.staged_skins.len(), 1);
        assert_eq!(result.staged_replays.len(), 1);
        assert!(result.staged_collection_path.is_some());
        assert_eq!(result.total_files, 5);

        // Verify Realm invariant: client.realm is NOT created or touched
        assert!(!staging_path.join("client.realm").exists());
        assert!(staging_path.join("Beatmaps").join("map1.osz").exists());
        assert!(staging_path.join("Skins").join("skin1.osk").exists());
        assert!(staging_path.join("Replays").join("replay1.osr").exists());
        assert!(staging_path
            .join("Collections")
            .join("collection.db")
            .exists());
    }

    #[test]
    fn test_dispatch_lazer_cli_import_validation() {
        let temp = tempdir().unwrap();
        let invalid_exe = temp.path().join("malicious.exe");
        fs::write(&invalid_exe, b"").unwrap();

        let dummy_osz = temp.path().join("map.osz");
        fs::write(&dummy_osz, b"").unwrap();

        let res = dispatch_lazer_cli_import(&invalid_exe, std::slice::from_ref(&dummy_osz));
        assert!(matches!(res, Err(FsError::InvalidExecutable(_))));

        let valid_named_exe = temp.path().join("osu!.exe");
        fs::write(&valid_named_exe, b"").unwrap();

        let invalid_ext_file = temp.path().join("script.bat");
        fs::write(&invalid_ext_file, b"").unwrap();

        let res2 = dispatch_lazer_cli_import(&valid_named_exe, &[invalid_ext_file]);
        assert!(matches!(
            res2,
            Err(FsError::PathGuard(PathGuardError::DisallowedFileType))
        ));
    }

    #[test]
    fn test_stage_lazer_standalone_bbak_ignores_sibling_files() {
        let temp_dir = tempdir().unwrap();
        let downloads_dir = temp_dir.path().join("Downloads");
        fs::create_dir_all(&downloads_dir).unwrap();

        let single_bbak = downloads_dir.join("backup.bbak");
        fs::write(&single_bbak, b"{}").unwrap();
        fs::write(downloads_dir.join("stray.osz"), b"osz").unwrap();
        fs::write(downloads_dir.join("stray.osk"), b"osk").unwrap();
        fs::write(downloads_dir.join("stray.osr"), b"osr").unwrap();

        let staging_dir = temp_dir.path().join("Staging");
        let options = RestoreExecutionOptions {
            restore_beatmaps: true,
            restore_skins: true,
            restore_scores: true,
            restore_collections: true,
            ..Default::default()
        };

        let res = stage_lazer_restore(&single_bbak, &staging_dir, &options, |_, _, _| {}).unwrap();
        assert_eq!(res.total_files, 0);
        assert_eq!(res.staged_beatmaps.len(), 0);
        assert_eq!(res.staged_skins.len(), 0);
        assert_eq!(res.staged_replays.len(), 0);
        assert!(res.staged_collection_path.is_none());
    }
}
