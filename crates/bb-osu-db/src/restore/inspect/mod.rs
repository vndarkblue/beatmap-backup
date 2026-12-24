mod installed_scan;
mod mods;

pub use mods::format_mods_bitmask;

use super::manifest::{collect_bundle_beatmap_osz, load_manifest, UnifiedManifest};
use crate::error::OsuDbError;
use bb_core::dependency::plan_chot_chan_2;
use bb_core::models::backup::ClientSourceType;
use bb_core::models::restore::{
    InspectProgressPayload, RestoreInspectionResult, RestoreMissingSetItem, RestoreStep1Inspection,
    RestoreStep2Inspection,
};
use bb_core::models::skin::SkinClassification;
use bb_fs::is_structured_bundle;
use installed_scan::{
    build_post_step1_md5s, emit_progress, format_orphaned_replay_detail, has_bundled_osz,
    scan_installed_lazer, scan_installed_stable,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Pre-loaded beatmapset IDs and difficulty MD5s from SQLite cache for inspection fallback.
#[derive(Debug, Clone, Default)]
pub struct InstalledBeatmapsCache {
    pub set_ids: HashSet<i64>,
    pub md5s: HashSet<String>,
}

/// Inspects a restore bundle and target client environment without mutating disk files.
///
/// # Errors
/// Returns `OsuDbError` if bundle manifest cannot be loaded.
pub fn inspect_restore_bundle_logic(
    bundle_path: &Path,
    target_client: ClientSourceType,
    target_path: &Path,
) -> Result<RestoreInspectionResult, OsuDbError> {
    inspect_restore_bundle_logic_with_progress(bundle_path, target_client, target_path, None)
}

/// Inspects a backup bundle or file with optional progress notifications.
///
/// # Errors
/// Returns `OsuDbError` if bundle manifest cannot be loaded or files fail to read.
pub fn inspect_restore_bundle_logic_with_progress(
    bundle_path: &Path,
    target_client: ClientSourceType,
    target_path: &Path,
    on_progress: Option<&mut dyn FnMut(InspectProgressPayload)>,
) -> Result<RestoreInspectionResult, OsuDbError> {
    inspect_restore_bundle_logic_with_cache(
        bundle_path,
        target_client,
        target_path,
        None,
        on_progress,
    )
}

fn build_step1_inspection(
    manifest: &UnifiedManifest,
    bundle_path: &Path,
    bundle_dir: &Path,
    structured_bundle: bool,
    target_installed_md5s: &HashSet<String>,
    target_installed_set_ids: &HashSet<i64>,
) -> RestoreStep1Inspection {
    let bundled_osz_files = collect_bundle_beatmap_osz(bundle_path, bundle_dir);
    let bundled_osz_count = bundled_osz_files.len();
    let bundled_osz_bytes: u64 = bundled_osz_files
        .iter()
        .filter_map(|p| p.metadata().ok())
        .map(|m| m.len())
        .sum();

    let mut already_installed_sets = 0;
    let mut missing_online_set_ids = Vec::new();
    let mut missing_online_sets = Vec::new();

    for set in &manifest.sets {
        let is_installed = target_installed_set_ids.contains(&i64::from(set.id))
            || set
                .beatmaps
                .iter()
                .any(|b| target_installed_md5s.contains(&b.md5.to_ascii_lowercase()));

        let local_osz = set
            .bundled_osz_file
            .as_deref()
            .is_some_and(|rel| has_bundled_osz(structured_bundle, bundle_dir, rel));

        if is_installed {
            already_installed_sets += 1;
        } else if set.id > 0 && !local_osz {
            let set_id_i64 = i64::from(set.id);
            missing_online_set_ids.push(set_id_i64);
            missing_online_sets.push(RestoreMissingSetItem {
                id: set_id_i64,
                title: set.title.clone(),
                artist: set.artist.clone(),
                creator: set.creator.clone(),
            });
        }
    }

    RestoreStep1Inspection {
        total_sets: manifest.sets.len(),
        bundled_osz_count,
        bundled_osz_bytes,
        missing_online_set_ids,
        missing_online_sets,
        already_installed_sets,
    }
}

fn build_step2_inspection(
    manifest: &UnifiedManifest,
    bundle_dir: &Path,
    post_step1_md5s: &HashSet<String>,
) -> RestoreStep2Inspection {
    let skins_total = manifest.skins.len();
    let skins_compatible_stable = manifest
        .skins
        .iter()
        .filter(|s| s.classification != SkinClassification::LazerOnly)
        .count();
    let skins_lazer_only = manifest
        .skins
        .iter()
        .filter(|s| s.classification == SkinClassification::LazerOnly)
        .count();

    let scores_total = manifest.scores.len();
    let replays_total = manifest
        .scores
        .iter()
        .filter(|s| s.bundled_osr_file.is_some())
        .count();

    let empty_online_resolutions = HashMap::new();
    let now_iso = chrono::Utc::now().to_rfc3339();
    let chot_chan_plan = plan_chot_chan_2(
        &manifest.scores,
        post_step1_md5s,
        &empty_online_resolutions,
        Some(&manifest.pinned_dependencies),
        &now_iso,
    );

    let orphaned_replays = chot_chan_plan
        .quarantined_replays
        .iter()
        .map(|q| format_orphaned_replay_detail(q, bundle_dir))
        .collect();

    let collections = manifest
        .collections
        .iter()
        .map(|c| c.name.clone())
        .collect();

    RestoreStep2Inspection {
        skins_total,
        skins_compatible_stable,
        skins_lazer_only,
        scores_total,
        replays_total,
        replays_safe: chot_chan_plan.safe_scores.len(),
        replays_missing_md5: chot_chan_plan.quarantined_replays.len(),
        collections_total: manifest.collections.len(),
        collections,
        orphaned_replays,
    }
}

/// Inspects a backup bundle or file using an optional SQLite cache fallback and progress callbacks.
///
/// # Errors
/// Returns `OsuDbError` if bundle manifest cannot be loaded or files fail to read.
pub fn inspect_restore_bundle_logic_with_cache(
    bundle_path: &Path,
    target_client: ClientSourceType,
    target_path: &Path,
    cached_installed: Option<&InstalledBeatmapsCache>,
    mut on_progress: Option<&mut dyn FnMut(InspectProgressPayload)>,
) -> Result<RestoreInspectionResult, OsuDbError> {
    emit_progress(
        &mut on_progress,
        "manifest",
        0,
        100,
        "Reading manifest...".to_string(),
    );

    let (manifest, bundle_dir) = load_manifest(bundle_path)?;

    let mut target_installed_md5s = HashSet::new();
    let mut target_installed_set_ids = HashSet::new();
    if let Some(cache) = cached_installed {
        for &id in &cache.set_ids {
            if id > 0 {
                target_installed_set_ids.insert(id);
            }
        }
        for md5 in &cache.md5s {
            target_installed_md5s.insert(md5.to_ascii_lowercase());
        }
    }

    if !target_path.as_os_str().is_empty() {
        match target_client {
            ClientSourceType::Stable => scan_installed_stable(
                target_path,
                &mut target_installed_md5s,
                &mut target_installed_set_ids,
                &mut on_progress,
            ),
            ClientSourceType::Lazer => scan_installed_lazer(
                target_path,
                &mut target_installed_md5s,
                &mut target_installed_set_ids,
                &mut on_progress,
            ),
            ClientSourceType::Hybrid => {}
        }
    }

    emit_progress(
        &mut on_progress,
        "inspecting_osz",
        0,
        manifest.sets.len().max(1),
        "Scanning bundled .osz archives...".to_string(),
    );

    let structured_bundle = is_structured_bundle(bundle_path);
    let step1 = build_step1_inspection(
        &manifest,
        bundle_path,
        &bundle_dir,
        structured_bundle,
        &target_installed_md5s,
        &target_installed_set_ids,
    );

    emit_progress(
        &mut on_progress,
        "checking_replays",
        manifest.scores.len(),
        manifest.scores.len().max(1),
        "Checking replay dependencies...".to_string(),
    );

    let post_step1_md5s = build_post_step1_md5s(
        &manifest,
        &target_installed_md5s,
        structured_bundle,
        &bundle_dir,
    );
    let step2 = build_step2_inspection(&manifest, &bundle_dir, &post_step1_md5s);

    emit_progress(
        &mut on_progress,
        "done",
        100,
        100,
        "Inspection complete".to_string(),
    );

    Ok(RestoreInspectionResult {
        manifest_version: manifest.format_version,
        is_folder_bundle: structured_bundle,
        bundle_path: bundle_path.to_string_lossy().to_string(),
        source_client: manifest.source_client,
        created_at: manifest.created_at,
        metadata: manifest.metadata,
        step1,
        step2,
    })
}
