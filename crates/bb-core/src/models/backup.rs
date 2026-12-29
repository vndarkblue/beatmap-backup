use crate::models::skin::SkinClassification;
use crate::status::BeatmapStatus;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Target and source client environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "snake_case")]
pub enum ClientSourceType {
    #[default]
    Stable,
    Lazer,
    Hybrid,
}

/// Categorization of beatmap dependency for backed-up replays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DependencyPinReason {
    TrainerDiff,    // Map created by osu-trainer or pitch/speed modifier
    LocallyEdited,  // Difficulty edited locally without online update
    OutdatedOnline, // Local score achieved on earlier version, online map updated
    CleanOnline,    // Map matches online database submission
    OrphanedLocal,  // Beatmap missing on local disk at time of backup
}

/// Pinned beatmapset item embedded in .bbak v3 to preserve replay compatibility.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PinnedDependencyItem {
    pub beatmap_md5: String,
    pub beatmap_set_id: i32,
    pub beatmap_title: Option<String>,
    pub diff_name: Option<String>,
    pub reason: DependencyPinReason,
    pub bundled_osz_file: Option<String>, // Relative path if embedded in bundle
    pub online_resolved: bool,
}

/// Single beatmap difficulty inside a set in .bbak v3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BbakBeatmapItem {
    pub md5: String,
    pub diff_name: String,
    pub mode: u8,
    pub online_id: i32,
    pub star_rating: f64,
}

/// `BeatmapSet` entry in .bbak v3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BbakSetItemV3 {
    pub id: i32,
    pub artist: String,
    pub title: String,
    pub creator: String,
    pub folder_name: Option<String>,
    pub bundled_osz_file: Option<String>,
    pub beatmaps: Vec<BbakBeatmapItem>,
}

/// Skin manifest item inside .bbak v3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BbakSkinItem {
    pub id: String,
    pub name: String,
    pub creator: String,
    pub classification: SkinClassification,
    pub bundled_osk_file: String, // e.g. "skins/MySkin.osk"
    pub file_count: usize,
    pub total_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ClientSourceType>,
}

/// Score entry inside .bbak v3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BbakScoreItem {
    pub id: String,
    pub beatmap_md5: String,
    pub beatmap_online_id: i32,
    pub beatmap_set_id: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beatmap_set_uuid: Option<String>,
    pub ruleset_id: u8,
    pub player_name: String,
    pub total_score: i64,
    pub max_combo: i32,
    pub accuracy: f64,
    pub rank: String,
    pub date: String,
    #[serde(default)]
    pub date_ticks: i64,
    pub mods: i32,
    pub mods_json: Option<String>,
    pub replay_hash: String,
    pub bundled_osr_file: Option<String>, // e.g. "replays/xyz.osr"
    pub is_lazer_score: bool,
    #[serde(default)]
    pub c300: i16,
    #[serde(default)]
    pub c100: i16,
    #[serde(default)]
    pub c50: i16,
    #[serde(default)]
    pub geki: i16,
    #[serde(default)]
    pub katu: i16,
    #[serde(default)]
    pub miss: i16,
    #[serde(default)]
    pub perfect: bool,
    #[serde(default)]
    pub online_score_id: i64,
    #[serde(default)]
    pub additional_mods: Option<f64>,
    #[serde(default)]
    pub score_version: Option<i32>,
    #[serde(default)]
    pub hp_graph: Option<String>,
}

/// Metadata summary stored at the manifest root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummaryMetadata {
    pub total_beatmapsets: usize,
    pub total_beatmaps: usize,
    pub total_collections: usize,
    pub total_skins: usize,
    pub total_scores: usize,
    pub total_replays: usize,
    pub total_archive_bytes: u64,
    pub output_path: String,
}

/// Root manifest schema for .bbak v3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BbakManifestV3 {
    pub format_version: u32, // Strictly 3
    pub app_version: String,
    pub created_at: String, // ISO-8601 UTC
    pub source_client: ClientSourceType,
    pub metadata: BackupSummaryMetadata,
    pub sets: Vec<BbakSetItemV3>,
    pub collections: Vec<BbakCollectionItem>,
    pub skins: Vec<BbakSkinItem>,
    pub scores: Vec<BbakScoreItem>,
    pub pinned_dependencies: Vec<PinnedDependencyItem>,
}

/// Lightweight set representation inside a .bbak (v2) backup file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BbakSetItem {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub creator: String,
    pub status: BeatmapStatus,
    pub beatmap_count: usize,
}

/// Origin of an exported collection inside `manifest.bbak` (`FR-03` / Q1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum CollectionExportSource {
    Stable,
    Lazer,
    Both,
}

/// Collection item inside a .bbak (v2/v3) backup file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BbakCollectionItem {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<CollectionExportSource>,
    pub md5_list: Vec<String>,
}

/// Produces unique, deterministic, suffix-collision-free collection names (`FR-03` / Q1).
#[must_use]
pub fn disambiguate_collection_items(
    mut items: Vec<BbakCollectionItem>,
) -> Vec<BbakCollectionItem> {
    use std::collections::{HashMap, HashSet};
    let mut counts = HashMap::new();
    for item in &items {
        *counts
            .entry(item.name.trim().to_ascii_lowercase())
            .or_insert(0usize) += 1;
    }
    let mut used: HashSet<String> = counts
        .iter()
        .filter(|(_, count)| **count == 1)
        .map(|(name, _)| name.clone())
        .collect();
    for item in &mut items {
        let name = item.name.trim().to_string();
        if counts.get(&name.to_ascii_lowercase()) == Some(&1) {
            continue;
        }
        let base = match item.source {
            Some(CollectionExportSource::Stable) => format!("{name} (stable)"),
            Some(CollectionExportSource::Lazer) => format!("{name} (lazer)"),
            Some(CollectionExportSource::Both) => format!("{name} (both)"),
            None => name,
        };
        let mut candidate = base.clone();
        let mut suffix = 2usize;
        while !used.insert(candidate.to_ascii_lowercase()) {
            candidate = format!("{base} ({suffix})");
            suffix += 1;
        }
        item.name = candidate;
    }
    items
}

/// v2 format specification for .bbak files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BbakDocumentV2 {
    pub version: u32, // Always 2
    pub exported_at: String,
    pub total_sets: usize,
    pub total_collections: usize,
    pub sets: Vec<BbakSetItem>,
    pub collections: Vec<BbakCollectionItem>,
}

/// Preview inspection of a .bbak file diffed against currently installed library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BbakPreview {
    pub version: u32,
    pub total_sets: usize,
    pub total_collections: usize,
    pub installed_count: usize,
    pub missing_count: usize,
    pub missing_set_ids: Vec<i64>,
    pub sets: Vec<BbakSetItem>,
}

/// Options for estimating backup set counts and byte sizes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupEstimateOptions {
    pub stable: bool,
    pub lazer: bool,
    pub backup_online_ids: bool,
    pub backup_local_beatmaps: bool,
    pub backup_by_collection: bool,
    pub selected_collections: Option<Vec<String>>,
    #[serde(default)]
    pub package_all_beatmaps: bool,
    #[serde(default)]
    pub selected_set_ids: Option<Vec<i64>>,
}

/// Result of estimating backup set count, local map count, and byte size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupEstimateDto {
    pub count: usize,
    pub local_count: usize,
    pub estimated_bytes: u64,
    pub online_bytes: Option<u64>,
    pub local_bytes: Option<u64>,
}

/// Object category for non-fatal skipped items during backup (FR-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BackupObjectKind {
    BeatmapSet,
    Skin,
    ScoreReplay,
    Collection,
}

/// Details of a single asset skipped due to a non-fatal local issue (FR-06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupSkippedItem {
    pub kind: BackupObjectKind,
    pub source: ClientSourceType,
    pub display_name: String,
    pub reason: String,
}

/// Output destination contract unified across all backup flows (FR-01).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "mode",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum BackupOutputTarget {
    SingleManifestFile { file_path: String },
    DirectoryBundle { parent_directory: String },
}

/// Unified backup request payload for both Unified Backup and Standalone Tools (FR-01).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedBackupRequest {
    pub target: BackupOutputTarget,
    pub source_client: ClientSourceType,
    pub include_beatmaps: bool,
    pub backup_online_ids: bool,
    pub backup_local_beatmaps: bool,
    #[serde(default)]
    pub package_all_beatmaps: bool,
    pub backup_selected_map_replays: bool,
    pub include_orphaned_and_exported_replays: bool,
    pub selected_set_ids: Option<Vec<i64>>,
    pub selected_skin_ids: Option<Vec<String>>,
    #[serde(default)]
    pub merge_duplicate_skins: bool,
    pub include_collections: bool,
    #[serde(default)]
    pub filter_beatmaps_by_collections: bool,
    pub merge_collection_names: bool,
    pub selected_collection_keys: Option<Vec<String>>,
}

/// Result returned by `run_unified_backup` (FR-05, FR-06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedBackupResult {
    pub summary: BackupSummaryMetadata,
    pub warnings: Vec<BackupSkippedItem>,
    pub auto_synced_sources: Vec<ClientSourceType>,
}

/// Namespace distinguishing local beatmapsets that lack an online `beatmapset_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocalSetNamespace {
    StableFolder,
    LazerUuid,
}

/// Derives a deterministic 48-bit negative SQLite ID (`<= -2`, safe in JS `Number.MAX_SAFE_INTEGER`)
/// for local beatmapsets (`online_id <= 0`) using FNV-1a 64-bit over `"{stable|lazer}:{key.trim().to_lowercase()}"`.
#[must_use]
pub fn derive_local_beatmapset_db_id(namespace: LocalSetNamespace, key: &str) -> i64 {
    const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    const MASK_48_BIT: u64 = 0x0000_FFFF_FFFF_FFFF;

    let prefix = match namespace {
        LocalSetNamespace::StableFolder => "stable",
        LocalSetNamespace::LazerUuid => "lazer",
    };
    let normalized = format!("{prefix}:{}", key.trim().to_lowercase());

    let mut hash = FNV_OFFSET_BASIS;
    for byte in normalized.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }

    let low48 = (hash & MASK_48_BIT).max(2);
    -(i64::try_from(low48).unwrap_or(2))
}

/// Normalizes an internal SQLite `beatmapset_id` for `manifest.bbak` export:
/// every local negative or zero ID maps to `0`, while positive online IDs are preserved.
#[must_use]
pub fn normalize_manifest_set_id(db_set_id: i64) -> i32 {
    if db_set_id <= 0 {
        0
    } else {
        i32::try_from(db_set_id).unwrap_or(0)
    }
}

/// Scope of a score backup preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScoreBackupPreviewOptions {
    pub source_client: ClientSourceType,
    pub selected_set_ids: Option<Vec<i64>>,
    pub include_orphaned_and_exported_replays: bool,
}
/// Counts and estimated bytes for a score backup preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScoreBackupPreviewDto {
    pub score_count: usize,
    pub replay_count: usize,
    pub pinned_beatmap_count: usize,
    pub pinned_set_count: usize,
    pub pinned_estimated_bytes: u64,
    #[serde(default)]
    pub pinned_extra_bytes: u64,
}
