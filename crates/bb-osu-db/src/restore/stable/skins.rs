use crate::error::OsuDbError;
use crate::restore::manifest::UnifiedManifest;
use bb_core::models::restore::{RestoreExecutionOptions, SkinConflictPolicy};
use bb_core::models::skin::SkinClassification;
use bb_fs::packaging::extract_osk;
use bb_fs::path_guards::{resolve_safe_child_path, sanitize_archive_filename};
use std::fs;
use std::path::Path;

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
    let mut skins_restored = 0;
    let mut skins_skipped = 0;

    if manifest.skins.is_empty() && structured_bundle {
        let skins_bundle_dir = bundle_dir.join("skins");
        if skins_bundle_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&skins_bundle_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("osk"))
                    {
                        let skin_name = p
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Skin")
                            .to_string();
                        let safe_skin_name = sanitize_archive_filename(&skin_name);
                        let target_skin_dir = skins_dir.join(&safe_skin_name);
                        if target_skin_dir.exists()
                            && options.skin_conflict_policy == SkinConflictPolicy::Skip
                        {
                            skins_skipped += 1;
                        } else {
                            fs::create_dir_all(&target_skin_dir)?;
                            extract_osk(&p, &target_skin_dir)?;
                            skins_restored += 1;
                        }
                    }
                }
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
            continue;
        }

        let safe_skin_name = sanitize_archive_filename(&skin.name);
        let target_skin_dir = skins_dir.join(&safe_skin_name);
        if target_skin_dir.exists() && options.skin_conflict_policy == SkinConflictPolicy::Skip {
            skins_skipped += 1;
            continue;
        }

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

        if let Some(osk_path) = osk_candidates.into_iter().find(|cand| cand.is_file()) {
            fs::create_dir_all(&target_skin_dir)?;
            extract_osk(&osk_path, &target_skin_dir)?;
            skins_restored += 1;
        } else {
            skins_skipped += 1;
        }
        progress_fn("skins", idx + 1, total_skins);
    }

    Ok((skins_restored, skins_skipped))
}
