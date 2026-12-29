mod beatmaps;
mod collections;
mod replays_scores;
mod skins;

use super::manifest::{load_manifest, UnifiedManifest};
use crate::error::OsuDbError;
use crate::local_scan::scan_songs_dir;
use crate::stable_db::read_stable_db;
use bb_core::dependency::plan_chot_chan_2;
use bb_core::models::restore::{RestoreExecutionOptions, RestoreResult};
use bb_fs::is_structured_bundle;
use bb_fs::path_guards::resolve_safe_child_path;
use beatmaps::restore_beatmaps_step;
use collections::merge_collections_db_step;
use replays_scores::{merge_scores_db_step, restore_replays_step};
pub use skins::classify_osk_archive_for_stable;
use skins::restore_skins_step;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

fn is_symlink_or_reparse_meta(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

fn resolve_stable_subdir(stable_root: &Path, rel: &str) -> Result<PathBuf, OsuDbError> {
    let resolved = bb_fs::resolve_case_insensitive_child(stable_root, rel)
        .map_err(bb_fs::FsError::PathGuard)?;
    if let Ok(meta) = std::fs::symlink_metadata(&resolved) {
        if is_symlink_or_reparse_meta(&meta) {
            return Err(OsuDbError::Fs(bb_fs::FsError::PathGuard(
                bb_fs::PathGuardError::PathTraversalAttempt,
            )));
        }
    }
    Ok(resolved)
}

enum BundledOszMd5s<'a> {
    NotBundled,
    DummyNonZip,
    ZipMd5s(&'a HashSet<String>),
}

fn load_bundled_osz_md5s<'a>(
    cache: &'a mut HashMap<String, Option<HashSet<String>>>,
    bundle_dir: &Path,
    rel_osz: &str,
) -> BundledOszMd5s<'a> {
    let Some(osz_abs) = resolve_safe_child_path(bundle_dir, rel_osz)
        .ok()
        .filter(|p| p.is_file())
        .or_else(|| {
            resolve_safe_child_path(&bundle_dir.join("beatmaps"), rel_osz)
                .ok()
                .filter(|p| p.is_file())
        })
    else {
        return BundledOszMd5s::NotBundled;
    };
    if !cache.contains_key(rel_osz) {
        let parsed = crate::osz_metadata::collect_osz_osu_md5s(&osz_abs).ok();
        cache.insert(rel_osz.to_string(), parsed);
    }
    match cache.get(rel_osz).and_then(Option::as_ref) {
        Some(md5s) => BundledOszMd5s::ZipMd5s(md5s),
        None => BundledOszMd5s::DummyNonZip,
    }
}

fn collect_target_installed_md5s(
    stable_root: &Path,
    songs_dir: &Path,
    bundle_dir: &Path,
    manifest: &UnifiedManifest,
    options: &RestoreExecutionOptions,
    beatmaps_restored: usize,
    newly_extracted_folders: &[PathBuf],
) -> HashSet<String> {
    let mut target_installed_md5s = HashSet::new();
    let osu_db_path = bb_fs::resolve_case_insensitive_child(stable_root, "osu!.db")
        .unwrap_or_else(|_| stable_root.join("osu!.db"));
    if osu_db_path.is_file()
        && std::fs::symlink_metadata(&osu_db_path).is_ok_and(|m| !is_symlink_or_reparse_meta(&m))
    {
        if let Ok(db) = read_stable_db(&osu_db_path, false) {
            for bm in db.beatmaps {
                target_installed_md5s.insert(bm.md5.to_ascii_lowercase());
            }
        }
    }

    if target_installed_md5s.is_empty() && songs_dir.is_dir() {
        if let Ok(scanned_sets) = scan_songs_dir(songs_dir) {
            for set in scanned_sets {
                for bm in set.beatmaps {
                    target_installed_md5s.insert(bm.md5.to_ascii_lowercase());
                }
            }
        }
    }

    for folder in newly_extracted_folders {
        if let Ok(Some(set)) = crate::local_scan::scan_folder(folder) {
            for bm in set.beatmaps {
                target_installed_md5s.insert(bm.md5.to_ascii_lowercase());
            }
        }
    }

    if options.restore_beatmaps && beatmaps_restored > 0 {
        let drifted_or_unbundled_md5s: HashSet<String> = manifest
            .pinned_dependencies
            .iter()
            .filter(|pin| {
                pin.reason != bb_core::models::backup::DependencyPinReason::CleanOnline
                    && pin.bundled_osz_file.is_none()
            })
            .map(|pin| pin.beatmap_md5.to_ascii_lowercase())
            .collect();

        let mut osz_md5_cache: HashMap<String, Option<HashSet<String>>> = HashMap::new();

        for set in &manifest.sets {
            let bundled = set
                .bundled_osz_file
                .as_deref()
                .map_or(BundledOszMd5s::NotBundled, |rel| {
                    load_bundled_osz_md5s(&mut osz_md5_cache, bundle_dir, rel)
                });
            match bundled {
                BundledOszMd5s::ZipMd5s(real_md5s) => {
                    for md5 in real_md5s {
                        target_installed_md5s.insert(md5.to_ascii_lowercase());
                    }
                }
                BundledOszMd5s::DummyNonZip => {
                    for bm in &set.beatmaps {
                        let md5_lower = bm.md5.to_ascii_lowercase();
                        if !md5_lower.is_empty() && !drifted_or_unbundled_md5s.contains(&md5_lower)
                        {
                            target_installed_md5s.insert(md5_lower);
                        }
                    }
                }
                BundledOszMd5s::NotBundled => {}
            }
        }
        for pin in &manifest.pinned_dependencies {
            if pin.beatmap_md5.is_empty() {
                continue;
            }
            let md5_lower = pin.beatmap_md5.to_ascii_lowercase();
            let bundled = pin
                .bundled_osz_file
                .as_deref()
                .map_or(BundledOszMd5s::NotBundled, |rel| {
                    load_bundled_osz_md5s(&mut osz_md5_cache, bundle_dir, rel)
                });
            match bundled {
                BundledOszMd5s::ZipMd5s(real_md5s) if real_md5s.contains(&md5_lower) => {
                    target_installed_md5s.insert(md5_lower);
                }
                BundledOszMd5s::DummyNonZip => {
                    target_installed_md5s.insert(md5_lower);
                }
                _ => {}
            }
        }
    }

    target_installed_md5s
}

/// Executes 1-click automated restoration to an osu!stable installation directory.
///
/// Steps:
/// 1. Process Locking Guard: Enforces `is_osu_process_running == false`.
/// 2. Reads Manifest (v1, v2, or v3).
/// 3. Restores Beatmaps (bundled & mirror-downloaded) into `<stable_root>/Songs/`.
/// 4. Restores Skins into `<stable_root>/Skins/` (respecting `SkinConflictPolicy` and skipping `LazerOnly`).
/// 5. Executes Chốt chặn 2 Replay Dependency Pinning: places verified replays into `<stable_root>/Data/r/`,
///    and quarantines unresolved replays into `<stable_root>/Orphaned_Replays/` with diagnostic JSON report.
/// 6. Merges Scores into `<stable_root>/scores.db` with smart deduplication and `.bak` backup.
/// 7. Merges Collections into `<stable_root>/collection.db` with specified `CollectionMergeMode` and `.bak` backup.
///
/// # Errors
/// Returns `OsuDbError` if osu! is running or disk/database operations fail.
pub fn restore_stable_installation<F>(
    bundle_path: &Path,
    stable_root: &Path,
    options: &RestoreExecutionOptions,
    progress_fn: F,
) -> Result<RestoreResult, OsuDbError>
where
    F: FnMut(&str, usize, usize),
{
    restore_stable_installation_with_guard(
        bundle_path,
        stable_root,
        options,
        |dir| {
            bb_fs::ensure_osu_client_not_running(
                bb_core::models::backup::ClientSourceType::Stable,
                Some(dir).filter(|p| !p.as_os_str().is_empty()),
                None,
            )
        },
        progress_fn,
    )
}

/// Same as [`restore_stable_installation`] with an injectable process guard for deterministic testing (`TC-15`).
///
/// # Errors
/// Returns `OsuDbError` if the process guard rejects or disk/database operations fail.
#[allow(clippy::too_many_lines)]
pub fn restore_stable_installation_with_guard<F, G>(
    bundle_path: &Path,
    stable_root: &Path,
    options: &RestoreExecutionOptions,
    process_guard_fn: G,
    mut progress_fn: F,
) -> Result<RestoreResult, OsuDbError>
where
    F: FnMut(&str, usize, usize),
    G: FnOnce(&Path) -> Result<(), bb_fs::FsError>,
{
    process_guard_fn(stable_root)?;

    let (manifest, bundle_dir) = match load_manifest(bundle_path) {
        Ok(loaded) => loaded,
        Err(OsuDbError::Io(ref io_err))
            if io_err.kind() == std::io::ErrorKind::NotFound
                && bundle_path.is_dir()
                && [
                    "skins",
                    "Skins",
                    "beatmaps",
                    "Beatmaps",
                    "replays",
                    "Replays",
                    "collections",
                    "Collections",
                ]
                .iter()
                .any(|d| bundle_path.join(d).is_dir()) =>
        {
            (
                UnifiedManifest {
                    format_version: 3,
                    source_client: bb_core::models::backup::ClientSourceType::Hybrid,
                    created_at: String::new(),
                    sets: Vec::new(),
                    collections: Vec::new(),
                    skins: Vec::new(),
                    scores: Vec::new(),
                    pinned_dependencies: Vec::new(),
                    metadata: bb_core::models::backup::BackupSummaryMetadata::default(),
                },
                bundle_path.to_path_buf(),
            )
        }
        Err(err) => return Err(err),
    };
    let songs_dir = resolve_stable_subdir(stable_root, "Songs")?;
    let skins_dir = resolve_stable_subdir(stable_root, "Skins")?;
    let data_r_dir = resolve_stable_subdir(stable_root, "Data/r")?;
    let orphaned_dir = stable_root.join("Orphaned_Replays");
    let structured_bundle = is_structured_bundle(bundle_path);

    let mut backups_created = Vec::new();

    let (beatmaps_restored, newly_extracted_folders) = if options.restore_beatmaps {
        restore_beatmaps_step(
            bundle_path,
            &bundle_dir,
            &songs_dir,
            &manifest,
            options,
            &mut progress_fn,
        )?
    } else {
        (0, Vec::new())
    };

    let (skins_restored, skins_skipped) = if options.restore_skins {
        restore_skins_step(
            &bundle_dir,
            &skins_dir,
            structured_bundle,
            &manifest,
            options,
            &mut progress_fn,
        )?
    } else {
        (0, 0)
    };

    let target_installed_md5s = collect_target_installed_md5s(
        stable_root,
        &songs_dir,
        &bundle_dir,
        &manifest,
        options,
        beatmaps_restored,
        &newly_extracted_folders,
    );

    let empty_online_resolutions = HashMap::new();
    let now_iso = chrono::Utc::now().to_rfc3339();
    let chot_chan_plan = plan_chot_chan_2(
        &manifest.scores,
        &target_installed_md5s,
        &empty_online_resolutions,
        Some(&manifest.pinned_dependencies),
        &now_iso,
    );

    let (replays_restored, replays_quarantined, orphaned_report_path) =
        restore_replays_step(&bundle_dir, &data_r_dir, &orphaned_dir, &chot_chan_plan)?;

    let (scores_restored, scores_deduplicated) = if options.restore_scores {
        let (restored, dedup, bak) = merge_scores_db_step(
            stable_root,
            &bundle_dir,
            &data_r_dir,
            &chot_chan_plan,
            options,
        )?;
        backups_created.push(bak);
        (restored, dedup)
    } else {
        (0, 0)
    };

    let collections_restored = if options.restore_collections {
        let (restored, bak) = merge_collections_db_step(stable_root, &manifest, options)?;
        backups_created.push(bak);
        progress_fn("collections", restored, manifest.collections.len().max(1));
        restored
    } else {
        0
    };

    Ok(RestoreResult {
        beatmaps_restored,
        skins_restored,
        skins_skipped,
        scores_restored,
        scores_deduplicated,
        replays_restored,
        replays_quarantined,
        collections_restored,
        backups_created,
        orphaned_report_path,
    })
}
