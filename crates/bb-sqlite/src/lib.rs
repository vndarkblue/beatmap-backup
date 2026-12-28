//! `bb-sqlite`: Local SQLite WAL index, relevance filter, and facet stats engine.

pub mod collection_repo;
pub mod error;
pub mod filter_query;
pub mod normalize;
pub mod schema;
pub mod scores_repo;
pub mod skins_repo;
pub mod stats;
pub mod upsert;

pub use collection_repo::{
    clear_not_found_md5_resolutions, list_source_collections_with_counts,
    query_resolved_set_ids_for_md5s, replace_source_collections, upsert_md5_resolution,
    Md5ResolutionEntry, Md5ResolutionStatus, StoredCollectionWithCounts,
};
pub use error::SqliteError;
pub use filter_query::{
    filter_beatmaps, filter_beatmapsets, filter_beatmapsets as filter_query_beatmapsets,
    get_filtered_beatmapset_ids,
};
pub use normalize::{normalize_text, register_normalize_function};
pub use schema::{get_meta, init_database, set_meta, CURRENT_SCHEMA_VERSION};
pub use scores_repo::{
    count_replay_dependencies_by_reason, count_scores, get_all_scores, get_score_by_replay_hash,
    get_scores_by_beatmap_md5, query_all_replay_dependencies, query_replay_dependencies_by_md5s,
    query_replay_dependencies_by_reason, query_replay_dependencies_for_backup,
    query_unresolvable_orphans, replace_scores_by_source, upsert_scores, ReplayDependencyRow,
};
pub use skins_repo::{
    clear_skins_by_source, count_skins, delete_skin, get_all_skins, get_skin_by_id,
    replace_skins_by_source, upsert_skins,
};
pub use stats::{get_facet_counts, get_library_stats, resolve_missing_collection_maps};
pub use upsert::{sync_collection_cache, upsert_beatmapsets, UpsertSummary};
