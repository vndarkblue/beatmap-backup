use crate::error::OsuDbError;
use crate::restore::manifest::{
    collect_bundle_beatmap_osz, collect_downloaded_matching_osz, UnifiedManifest,
};
use bb_core::models::restore::RestoreExecutionOptions;
use bb_fs::packaging::extract_osz;
use bb_fs::path_guards::sanitize_archive_filename;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn restore_beatmaps_step<F>(
    bundle_path: &Path,
    bundle_dir: &Path,
    songs_dir: &Path,
    manifest: &UnifiedManifest,
    options: &RestoreExecutionOptions,
    progress_fn: &mut F,
) -> Result<(usize, Vec<PathBuf>), OsuDbError>
where
    F: FnMut(&str, usize, usize),
{
    fs::create_dir_all(songs_dir)?;
    let mut osz_candidates = collect_bundle_beatmap_osz(bundle_path, bundle_dir);
    let mut seen_paths: HashSet<PathBuf> = osz_candidates
        .iter()
        .map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
        .collect();

    if let Some(ref dl_dir_str) = options.downloaded_osz_dir {
        let trimmed = dl_dir_str.trim();
        if !trimmed.is_empty() {
            for p in collect_downloaded_matching_osz(Path::new(trimmed), manifest) {
                let canon = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
                if seen_paths.insert(canon) {
                    osz_candidates.push(p);
                }
            }
        }
    }

    let canonical_songs = fs::canonicalize(songs_dir).unwrap_or_else(|_| songs_dir.to_path_buf());
    let total = osz_candidates.len();
    let mut beatmaps_restored = 0;
    let mut newly_extracted_folders = Vec::new();

    for (idx, osz_path) in osz_candidates.iter().enumerate() {
        let folder_stem = osz_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Beatmap");
        let safe_folder = sanitize_archive_filename(folder_stem);
        let dest_folder = songs_dir.join(&safe_folder);

        let extracted = if extract_osz(osz_path, &dest_folder).is_ok() {
            newly_extracted_folders.push(dest_folder);
            if osz_path.parent().is_some_and(|parent| {
                fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf()) == canonical_songs
            }) {
                let _ = fs::remove_file(osz_path);
            }
            true
        } else if let Some(file_name) = osz_path.file_name() {
            let dest = songs_dir.join(file_name);
            if fs::canonicalize(osz_path).ok() == fs::canonicalize(&dest).ok() && dest.exists() {
                true
            } else {
                fs::copy(osz_path, &dest).is_ok()
            }
        } else {
            false
        };

        if extracted {
            beatmaps_restored += 1;
            progress_fn("beatmaps", idx + 1, total);
        }
    }

    Ok((beatmaps_restored, newly_extracted_folders))
}
