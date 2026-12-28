use crate::error::OsuDbError;
use crate::restore::manifest::UnifiedManifest;
use bb_core::models::backup::ClientSourceType;
use bb_core::models::restore::{RestoreExecutionOptions, SkinConflictPolicy};
use bb_core::models::skin::SkinClassification;
use bb_fs::packaging::extract_osk;
use bb_fs::path_guards::{resolve_safe_child_path, sanitize_archive_filename};
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Classifies a `.osk` archive by inspecting root entries and optional `skininfo.json` (`FR-04`).
///
/// # Errors
/// Returns `OsuDbError` if the archive cannot be opened or read.
pub fn classify_osk_archive_for_stable(osk_path: &Path) -> Result<SkinClassification, OsuDbError> {
    let file = fs::File::open(osk_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut entries: Vec<String> = Vec::new();
    let mut skininfo_outcome = bb_fs::SkinInfoParseOutcome::NotPresent;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let rel = entry
            .name()
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_string();
        if rel.is_empty() || bb_fs::is_os_junk_entry(&rel) {
            continue;
        }
        if bb_fs::is_root_skininfo_json(&rel) {
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            skininfo_outcome = bb_fs::parse_skininfo_json_bytes(&buf);
        }
        entries.push(rel);
    }

    let refs: Vec<&str> = entries.iter().map(String::as_str).collect();
    Ok(bb_fs::classify_skin_entries(&refs, skininfo_outcome))
}

fn is_existing_path_symlink_or_reparse(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_symlink() || (meta.file_attributes() & 0x0400) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn allocate_stable_skin_dir_name(
    base_name: &str,
    source: Option<ClientSourceType>,
    conflict_policy: SkinConflictPolicy,
    pre_existing_dirs: &HashSet<String>,
    restored_in_this_run: &mut HashSet<String>,
) -> Option<String> {
    let base_lower = base_name.to_ascii_lowercase();
    if !restored_in_this_run.contains(&base_lower) {
        restored_in_this_run.insert(base_lower.clone());
        if pre_existing_dirs.contains(&base_lower) && conflict_policy == SkinConflictPolicy::Skip {
            return None;
        }
        return Some(base_name.to_string());
    }

    // Collision with a skin already restored in this run — disambiguate instead of overwriting
    if let Some(src_tag) = match source {
        Some(ClientSourceType::Lazer) => Some("lazer"),
        Some(ClientSourceType::Stable) => Some("stable"),
        _ => None,
    } {
        let cand = format!("{base_name} ({src_tag})");
        let cand_lower = cand.to_ascii_lowercase();
        if !restored_in_this_run.contains(&cand_lower) && !pre_existing_dirs.contains(&cand_lower) {
            restored_in_this_run.insert(cand_lower);
            return Some(cand);
        }
    }

    for suffix in 2u32.. {
        let cand = format!("{base_name} ({suffix})");
        let cand_lower = cand.to_ascii_lowercase();
        if !restored_in_this_run.contains(&cand_lower) && !pre_existing_dirs.contains(&cand_lower) {
            restored_in_this_run.insert(cand_lower);
            return Some(cand);
        }
    }

    None
}

fn collect_fallback_osk_files(skins_bundle_dir: &Path) -> Vec<(PathBuf, Option<ClientSourceType>)> {
    let mut results = Vec::new();
    let mut seen_canon = HashSet::new();

    let subdirs: [(&str, Option<ClientSourceType>); 3] = [
        ("stable", Some(ClientSourceType::Stable)),
        ("lazer", Some(ClientSourceType::Lazer)),
        ("", None),
    ];

    for (sub, source) in subdirs {
        let dir = if sub.is_empty() {
            skins_bundle_dir.to_path_buf()
        } else {
            skins_bundle_dir.join(sub)
        };
        if !dir.is_dir() {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&dir) {
            let mut local: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("osk"))
                })
                .collect();
            local.sort();
            for p in local {
                let canon = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
                if seen_canon.insert(canon) {
                    results.push((p, source));
                }
            }
        }
    }

    results
}

#[allow(clippy::too_many_lines)]
pub(super) fn restore_skins_step<F>(
    bundle_dir: &Path,
    skins_dir: &Path,
    structured_bundle: bool,
    manifest: &UnifiedManifest,
    options: &RestoreExecutionOptions,
    progress_fn: &mut F,
) -> Result<(usize, usize), OsuDbError>
where
    F: FnMut(&str, usize, usize),
{
    fs::create_dir_all(skins_dir)?;
    let mut pre_existing_dirs: HashSet<String> = HashSet::new();
    if let Ok(entries) = fs::read_dir(skins_dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                pre_existing_dirs.insert(name.to_ascii_lowercase());
            }
        }
    }
    let mut restored_in_this_run: HashSet<String> = HashSet::new();

    let mut skins_restored = 0;
    let mut skins_skipped = 0;

    if manifest.skins.is_empty() && structured_bundle {
        let skins_bundle_dir = bundle_dir.join("skins");
        if skins_bundle_dir.is_dir() {
            let osk_files = collect_fallback_osk_files(&skins_bundle_dir);
            let total = osk_files.len();
            for (idx, (p, source)) in osk_files.into_iter().enumerate() {
                let classification = classify_osk_archive_for_stable(&p)?;
                if classification == SkinClassification::LazerOnly {
                    skins_skipped += 1;
                    progress_fn("skins", idx + 1, total);
                    continue;
                }
                let skin_name = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Skin")
                    .to_string();
                let safe_skin_name = sanitize_archive_filename(&skin_name);
                if let Some(dir_name) = allocate_stable_skin_dir_name(
                    &safe_skin_name,
                    source,
                    options.skin_conflict_policy,
                    &pre_existing_dirs,
                    &mut restored_in_this_run,
                ) {
                    let target_skin_dir = skins_dir.join(dir_name);
                    if is_existing_path_symlink_or_reparse(&target_skin_dir) {
                        tracing::warn!(
                            "Skipping skin restore because destination '{}' is a symlink or reparse point",
                            target_skin_dir.display()
                        );
                        skins_skipped += 1;
                    } else {
                        fs::create_dir_all(&target_skin_dir)?;
                        extract_osk(&p, &target_skin_dir)?;
                        skins_restored += 1;
                    }
                } else {
                    skins_skipped += 1;
                }
                progress_fn("skins", idx + 1, total);
            }
        }
        return Ok((skins_restored, skins_skipped));
    }

    let total_skins = manifest.skins.len();
    for (idx, skin) in manifest.skins.iter().enumerate() {
        if skin.classification == SkinClassification::LazerOnly {
            tracing::warn!(
                "Skipping skin '{}' because it is Lazer-only and incompatible with osu!stable",
                skin.name
            );
            skins_skipped += 1;
            progress_fn("skins", idx + 1, total_skins);
            continue;
        }

        let safe_skin_name = sanitize_archive_filename(&skin.name);
        let mut osk_candidates = Vec::new();
        if let Ok(p) = resolve_safe_child_path(bundle_dir, &skin.bundled_osk_file) {
            osk_candidates.push(p);
        }
        if let Ok(p) = resolve_safe_child_path(&bundle_dir.join("skins"), &skin.bundled_osk_file) {
            osk_candidates.push(p);
        }
        let fallback_osk_name = format!("{safe_skin_name}.osk");
        if let Ok(p) = resolve_safe_child_path(&bundle_dir.join("skins"), &fallback_osk_name) {
            osk_candidates.push(p);
        }

        let Some(osk_path) = osk_candidates.into_iter().find(|cand| cand.is_file()) else {
            skins_skipped += 1;
            progress_fn("skins", idx + 1, total_skins);
            continue;
        };

        if let Some(dir_name) = allocate_stable_skin_dir_name(
            &safe_skin_name,
            skin.source,
            options.skin_conflict_policy,
            &pre_existing_dirs,
            &mut restored_in_this_run,
        ) {
            let target_skin_dir = skins_dir.join(dir_name);
            if is_existing_path_symlink_or_reparse(&target_skin_dir) {
                tracing::warn!(
                    "Skipping skin '{}' restore because destination '{}' is a symlink or reparse point",
                    skin.name,
                    target_skin_dir.display()
                );
                skins_skipped += 1;
            } else {
                fs::create_dir_all(&target_skin_dir)?;
                extract_osk(&osk_path, &target_skin_dir)?;
                skins_restored += 1;
            }
        } else {
            skins_skipped += 1;
        }
        progress_fn("skins", idx + 1, total_skins);
    }

    Ok((skins_restored, skins_skipped))
}
