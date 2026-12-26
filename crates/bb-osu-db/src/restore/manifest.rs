use crate::error::OsuDbError;
use bb_core::models::backup::{
    BackupSummaryMetadata, BbakCollectionItem, BbakDocumentV2, BbakManifestV3, BbakScoreItem,
    BbakSetItemV3, BbakSkinItem, ClientSourceType, PinnedDependencyItem,
};
use bb_fs::is_structured_bundle;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Builds a `StableCollectionDatabase` for osu!lazer staging with collision-free names (`FR-03`).
#[must_use]
pub fn build_lazer_staged_collections(
    collections: &[BbakCollectionItem],
) -> crate::collection_db::StableCollectionDatabase {
    crate::collection_db::StableCollectionDatabase {
        version: 20_250_108,
        collections: bb_core::models::backup::disambiguate_collection_items(collections.to_vec())
            .into_iter()
            .map(|c| crate::collection_db::StableCollection {
                name: c.name,
                beatmap_md5s: c.md5_list,
            })
            .collect(),
    }
}

/// Unified manifest representation capable of parsing `.bbak` v1 (legacy text), v2, and v3.
#[derive(Debug, Clone)]
pub struct UnifiedManifest {
    pub format_version: u32,
    pub source_client: ClientSourceType,
    pub created_at: String,
    pub sets: Vec<BbakSetItemV3>,
    pub collections: Vec<BbakCollectionItem>,
    pub skins: Vec<BbakSkinItem>,
    pub scores: Vec<BbakScoreItem>,
    pub pinned_dependencies: Vec<PinnedDependencyItem>,
    pub metadata: BackupSummaryMetadata,
}

pub(crate) fn extract_leading_set_id(path: &Path) -> Option<i32> {
    let stem = path.file_stem()?.to_str()?;
    let digits: String = stem.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i32>().ok().filter(|&id| id > 0)
}

fn push_osz_files(dir: &Path, seen_canon: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("osz"))
            {
                let canon = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
                if seen_canon.insert(canon) {
                    out.push(p);
                }
            }
        }
    }
}

#[must_use]
pub fn collect_bundle_beatmap_osz(bundle_path: &Path, bundle_dir: &Path) -> Vec<PathBuf> {
    if !is_structured_bundle(bundle_path) {
        return Vec::new();
    }

    let mut osz_candidates = Vec::new();
    let mut seen_canon = HashSet::new();
    for dir_name in ["beatmaps", "Beatmaps"] {
        let dir = bundle_dir.join(dir_name);
        if dir.is_dir() {
            push_osz_files(&dir, &mut seen_canon, &mut osz_candidates);
            for sub in ["stable", "lazer", "hybrid"] {
                let sub_dir = dir.join(sub);
                if sub_dir.is_dir() {
                    push_osz_files(&sub_dir, &mut seen_canon, &mut osz_candidates);
                }
            }
        }
    }

    if osz_candidates.is_empty() && bundle_path.is_dir() {
        push_osz_files(bundle_dir, &mut seen_canon, &mut osz_candidates);
    }

    osz_candidates.sort();
    osz_candidates
}

pub(crate) fn collect_downloaded_matching_osz(
    dl_dir: &Path,
    manifest: &UnifiedManifest,
) -> Vec<PathBuf> {
    if !dl_dir.is_dir() {
        return Vec::new();
    }

    let mut expected_set_ids: HashSet<i32> = manifest
        .sets
        .iter()
        .filter(|s| s.id > 0)
        .map(|s| s.id)
        .collect();
    for pin in &manifest.pinned_dependencies {
        if pin.beatmap_set_id > 0 {
            expected_set_ids.insert(pin.beatmap_set_id);
        }
    }

    if expected_set_ids.is_empty() {
        return Vec::new();
    }

    let mut matched = Vec::new();
    if let Ok(entries) = fs::read_dir(dl_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("osz"))
            {
                if let Some(id) = extract_leading_set_id(&p) {
                    if expected_set_ids.contains(&id) {
                        matched.push(p);
                    }
                }
            }
        }
    }
    matched
}

fn parse_legacy_text_bbak(content: &str, bundle_dir: &Path) -> Option<UnifiedManifest> {
    let trimmed_content = content.trim_start_matches('\u{feff}').trim_start();
    if !trimmed_content.starts_with('#') {
        return None;
    }

    let mut seen_ids = HashSet::new();
    let mut sets = Vec::new();
    let mut created_at = String::new();

    for raw_line in trimmed_content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            if created_at.is_empty() {
                if let Some(ts) = line
                    .strip_prefix("# Created:")
                    .or_else(|| line.strip_prefix("# Exported:"))
                {
                    created_at = ts.trim().to_string();
                }
            }
            continue;
        }
        let Ok(id) = line.parse::<i32>() else {
            return None;
        };
        if id <= 0 {
            return None;
        }
        if seen_ids.insert(id) {
            sets.push(BbakSetItemV3 {
                id,
                artist: String::new(),
                title: String::new(),
                creator: String::new(),
                folder_name: None,
                bundled_osz_file: None,
                beatmaps: Vec::new(),
            });
        }
    }

    if sets.is_empty() {
        return None;
    }

    let metadata = BackupSummaryMetadata {
        total_beatmapsets: sets.len(),
        total_beatmaps: 0,
        total_collections: 0,
        total_skins: 0,
        total_scores: 0,
        total_replays: 0,
        total_archive_bytes: 0,
        output_path: bundle_dir.to_string_lossy().to_string(),
    };

    Some(UnifiedManifest {
        format_version: 1,
        source_client: ClientSourceType::Stable,
        created_at,
        sets,
        collections: Vec::new(),
        skins: Vec::new(),
        scores: Vec::new(),
        pinned_dependencies: Vec::new(),
        metadata,
    })
}

/// Locates and loads a manifest from a file path or folder bundle.
///
/// # Errors
/// Returns `OsuDbError` if file reading or JSON deserialization fails.
pub fn load_manifest(bundle_path: &Path) -> Result<(UnifiedManifest, PathBuf), OsuDbError> {
    let (manifest_file, bundle_dir) = if bundle_path.is_file() {
        let parent = bundle_path
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        (bundle_path.to_path_buf(), parent)
    } else {
        let manifest_candidate = bundle_path.join("manifest.bbak");
        if manifest_candidate.is_file() {
            (manifest_candidate, bundle_path.to_path_buf())
        } else {
            let mut found = None;
            if let Ok(entries) = fs::read_dir(bundle_path) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("bbak"))
                    {
                        found = Some(p);
                        break;
                    }
                }
            }
            let file = found.ok_or_else(|| {
                OsuDbError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!(
                        "No manifest.bbak or .bbak file found in {}",
                        bundle_path.display()
                    ),
                ))
            })?;
            (file, bundle_path.to_path_buf())
        }
    };

    let content = fs::read_to_string(&manifest_file)?;

    if let Ok(v3) = serde_json::from_str::<BbakManifestV3>(&content) {
        return Ok((
            UnifiedManifest {
                format_version: v3.format_version,
                source_client: v3.source_client,
                created_at: v3.created_at,
                sets: v3.sets,
                collections: v3.collections,
                skins: v3.skins,
                scores: v3.scores,
                pinned_dependencies: v3.pinned_dependencies,
                metadata: v3.metadata,
            },
            bundle_dir,
        ));
    }

    if let Ok(v2) = serde_json::from_str::<BbakDocumentV2>(&content) {
        let sets = v2
            .sets
            .into_iter()
            .map(|s| BbakSetItemV3 {
                id: i32::try_from(s.id).unwrap_or(0),
                artist: s.artist,
                title: s.title,
                creator: s.creator,
                folder_name: None,
                bundled_osz_file: None,
                beatmaps: Vec::new(),
            })
            .collect();

        let metadata = BackupSummaryMetadata {
            total_beatmapsets: v2.total_sets,
            total_beatmaps: 0,
            total_collections: v2.total_collections,
            total_skins: 0,
            total_scores: 0,
            total_replays: 0,
            total_archive_bytes: 0,
            output_path: bundle_dir.to_string_lossy().to_string(),
        };

        return Ok((
            UnifiedManifest {
                format_version: v2.version,
                source_client: ClientSourceType::Stable,
                created_at: v2.exported_at,
                sets,
                collections: v2.collections,
                skins: Vec::new(),
                scores: Vec::new(),
                pinned_dependencies: Vec::new(),
                metadata,
            },
            bundle_dir,
        ));
    }

    if let Some(legacy) = parse_legacy_text_bbak(&content, &bundle_dir) {
        return Ok((legacy, bundle_dir));
    }

    Err(OsuDbError::MalformedBinary(
        "Invalid manifest format: neither .bbak v3 nor v2 schema matched".to_string(),
    ))
}
