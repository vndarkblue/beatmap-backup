use serde::{Deserialize, Serialize};
use specta::Type;

/// Origin of a beatmap collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum CollectionSource {
    Stable,
    Lazer,
}

impl CollectionSource {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Lazer => "lazer",
        }
    }
}

/// Collection entry stored in SQLite `collection_map_cache`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CollectionRecord {
    pub collection_name: String,
    pub collection_source: CollectionSource,
    pub md5: String,
}

/// Summary information for a collection returned across IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CollectionInfo {
    pub name: String,
    pub source: CollectionSource,
    pub beatmap_count: usize,
    pub beatmapset_count: usize,
    pub missing_count: usize,
    #[serde(default)]
    pub resolved_online_count: usize,
    #[serde(default)]
    pub not_found_count: usize,
    #[serde(default)]
    pub pending_count: usize,
    #[serde(default)]
    pub resolved_online_md5s: Vec<String>,
    #[serde(default)]
    pub not_found_md5s: Vec<String>,
    #[serde(default)]
    pub pending_md5s: Vec<String>,
    pub md5_list: Vec<String>,
}

/// Scope options for `sync_missing_collection_maps` (`FR-01` / Q3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct CollectionSyncOptions {
    #[serde(default)]
    pub retry_not_found: bool,
    #[serde(default)]
    pub sources: Option<Vec<CollectionSource>>,
    #[serde(default)]
    pub selected_collection_keys: Option<Vec<String>>,
}

/// Input payload for creating or saving collections.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CollectionInput {
    pub name: String,
    pub md5_list: Vec<String>,
}

/// Summary of resolving missing collection MD5 hashes via osu.direct.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct CollectionSyncResultDto {
    pub resolved_count: usize,
    pub not_found_count: usize,
    pub failed_count: usize,
    pub missing_local_count: usize,
    pub rate_limited: bool,
    pub retry_after_ms: Option<u64>,
}
