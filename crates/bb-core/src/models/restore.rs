use crate::models::backup::{BackupSummaryMetadata, ClientSourceType};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Conflict resolution strategy when restoring a skin to an existing folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "snake_case")]
pub enum SkinConflictPolicy {
    #[default]
    Skip,
    Overwrite,
}

/// Strategy for merging scores into scores.db or target client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScoreMergePolicy {
    #[default]
    SmartMergeDeduplicate,
    DeduplicateByHash,
    KeepAll,
    OverwriteExisting,
}

/// Mode for merging collections between backup and target client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "snake_case")]
pub enum CollectionMergeMode {
    #[default]
    Union,
    SourceOnly,
    TargetOverride,
}

/// Conflict resolution and target options for restoration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreExecutionOptions {
    pub restore_beatmaps: bool,
    pub restore_skins: bool,
    pub skin_conflict_policy: SkinConflictPolicy,
    pub restore_scores: bool,
    pub score_merge_policy: ScoreMergePolicy,
    pub restore_collections: bool,
    pub collection_merge_mode: CollectionMergeMode,
    /// Optional directory containing `.osz` archives downloaded during Step 1.
    #[serde(default)]
    pub downloaded_osz_dir: Option<String>,
}

/// Execution outcome returned by `execute_restore_stable`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    pub beatmaps_restored: usize,
    pub skins_restored: usize,
    pub skins_skipped: usize,
    pub scores_restored: usize,
    pub scores_deduplicated: usize,
    pub replays_restored: usize,
    pub replays_quarantined: usize,
    pub collections_restored: usize,
    pub backups_created: Vec<String>,
    pub orphaned_report_path: Option<String>,
}

/// Result of staging files for osu!lazer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct LazerStagingResult {
    pub staging_dir: String,
    pub staged_beatmaps: Vec<String>,
    pub staged_skins: Vec<String>,
    pub staged_replays: Vec<String>,
    pub staged_collection_path: Option<String>,
    pub total_files: usize,
}

/// Details of an orphaned replay quarantined due to missing beatmap dependency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct OrphanedReplayDetail {
    pub replay_file: Option<String>,
    pub beatmap_title: Option<String>,
    pub player_name: String,
    pub date: String,
    pub beatmap_md5: String,
    pub mods_str: String,
    pub reason: String,
}

/// Progress payload emitted during bundle inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct InspectProgressPayload {
    pub stage: String,
    pub current: usize,
    pub total: usize,
    pub message: String,
}

/// Metadata for a missing online beatmapset identified during bundle inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreMissingSetItem {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub creator: String,
}

/// Step 1 inspection details (beatmaps & dependencies).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreStep1Inspection {
    pub total_sets: usize,
    pub bundled_osz_count: usize,
    pub bundled_osz_bytes: u64,
    pub missing_online_set_ids: Vec<i64>,
    #[serde(default)]
    pub missing_online_sets: Vec<RestoreMissingSetItem>,
    pub already_installed_sets: usize,
}

/// Step 2 inspection details (replays, scores, skins, collections).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreStep2Inspection {
    pub skins_total: usize,
    pub skins_compatible_stable: usize,
    pub skins_lazer_only: usize,
    pub scores_total: usize,
    pub replays_total: usize,
    pub replays_safe: usize,
    pub replays_missing_md5: usize,
    pub collections_total: usize,
    pub collections: Vec<String>,
    pub orphaned_replays: Vec<OrphanedReplayDetail>,
}

/// Complete inspection results returned by `inspect_restore_bundle`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreInspectionResult {
    pub manifest_version: u32,
    pub is_folder_bundle: bool,
    pub bundle_path: String,
    pub source_client: ClientSourceType,
    pub created_at: String,
    pub metadata: BackupSummaryMetadata,
    pub step1: RestoreStep1Inspection,
    pub step2: RestoreStep2Inspection,
}
