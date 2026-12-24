use crate::models::beatmap::{BeatmapSetSummary, BeatmapSource, GameMode};
use crate::status::BeatmapStatus;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Sort field options for querying beatmapsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SortField {
    Relevance,
    Title,
    Artist,
    Creator,
    Bpm,
    Stars,
    DateAdded,
    LastPlayed,
    DifficultyCount,
    DrainTime,
    Version,
}

impl SortField {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Title => "title",
            Self::Artist => "artist",
            Self::Creator => "creator",
            Self::Bpm => "bpm",
            Self::Stars => "stars",
            Self::DateAdded => "dateAdded",
            Self::LastPlayed => "lastPlayed",
            Self::DifficultyCount => "difficultyCount",
            Self::DrainTime => "drainTime",
            Self::Version => "version",
        }
    }
}

/// Sort direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SortOrder {
    Asc,
    Desc,
}

/// Type alias for `SortOrder` to match API naming conventions.
pub type SortDirection = SortOrder;

/// Min/Max numeric range filter.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StatRange {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// Filter query payload passed into `filter_beatmapsets`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BeatmapFilterQuery {
    pub search: Option<String>,
    pub modes: Option<Vec<GameMode>>,
    pub statuses: Option<Vec<BeatmapStatus>>,
    pub data_sources: Option<Vec<BeatmapSource>>,
    pub stars: Option<StatRange>,
    pub ar: Option<StatRange>,
    pub cs: Option<StatRange>,
    pub hp: Option<StatRange>,
    pub od: Option<StatRange>,
    pub bpm: Option<StatRange>,
    pub length: Option<StatRange>,
    pub collections: Option<Vec<String>>,
    pub played_filter: Option<String>, // "all", "played", "unplayed"
    pub has_video: Option<bool>,
    pub has_storyboard: Option<bool>,
    pub sort_by: Option<SortField>,
    pub sort_order: Option<SortOrder>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}

/// Breakdown of facet counts for UI filter badges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FacetCounts {
    pub total: usize,
    pub ranked: usize,
    pub approved: usize,
    pub qualified: usize,
    pub loved: usize,
    pub pending: usize,
    pub graveyard: usize,
    pub unranked: usize,
    pub osu: usize,
    pub taiko: usize,
    pub catch: usize,
    pub mania: usize,
}

/// Breakdown of beatmap counts by their ingested source origin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SourceBreakdown {
    pub osu_db: usize,
    pub lazer_db: usize,
    pub local_scan: usize,
}

/// Detailed file and synchronization metadata for a client source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseSourceInfo {
    pub configured: bool,
    pub file_exists: bool,
    pub file_path: Option<String>,
    pub file_size_bytes: Option<u64>,
    pub file_mtime_ms: Option<u64>,
    pub last_synced_mtime_ms: Option<u64>,
    pub last_synced_size_bytes: Option<u64>,
    pub is_dirty: bool,
    pub beatmapset_count: usize,
    pub beatmap_count: usize,
    pub skin_count: usize,
    pub score_count: usize,
    pub replay_count: usize,
    pub collection_count: usize,
    pub last_sync_time: Option<String>,
}

/// Overall summary stats of the local beatmap database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStats {
    pub total_beatmapsets: usize,
    pub total_beatmaps: usize,
    pub total_collections: usize,
    pub total_skins: usize,
    pub total_scores: usize,
    pub total_replays: usize,
    pub modes_breakdown: FacetCounts,
    pub source_breakdown: SourceBreakdown,
    pub database_size_bytes: u64,
    pub last_sync_time: Option<String>,
    pub stable_source: Option<DatabaseSourceInfo>,
    pub lazer_source: Option<DatabaseSourceInfo>,
}

/// Paginated result of beatmapset search query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PaginatedBeatmapSets {
    pub items: Vec<BeatmapSetSummary>,
    pub total: usize,
    pub total_beatmaps: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
}

/// Individual beatmap difficulty item returned by `filter_beatmaps`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BeatmapFilterItem {
    pub md5: String,
    pub beatmap_id: i64,
    pub beatmapset_id: i64,
    pub artist: String,
    pub artist_unicode: String,
    pub title: String,
    pub title_unicode: String,
    pub creator: String,
    pub version: String,
    pub mode: String,
    pub stars: f64,
    pub bpm: f64,
    pub cs: f64,
    pub ar: f64,
    pub hp: f64,
    pub od: f64,
    pub total_length: i64,
    pub status: BeatmapStatus,
}

/// Paginated result of individual beatmap difficulty search query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PaginatedBeatmaps {
    pub items: Vec<BeatmapFilterItem>,
    pub total_beatmaps: usize,
    pub total_beatmapsets: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
}
