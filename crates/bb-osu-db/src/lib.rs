//! `bb-osu-db`: Binary parsers for osu!stable (`osu!.db`, `collection.db`),
//! osu!lazer `client.realm` reader, and `.osu` / `.osz` local scanners.

pub mod binary_reader;
pub mod bpm;
pub mod collection_db;
pub mod error;
pub mod lazer_export;
pub mod lazer_realm;
pub mod local_scan;
pub mod osr_replay;
pub mod osz_metadata;
pub mod restore;
pub mod scores_db;
pub mod stable_db;

pub use restore as restore_stable;

pub use binary_reader::{
    read_conditional_value, read_osu_string, read_uleb128, write_osu_string, write_uleb128,
    ConditionalValue,
};
pub use bpm::{calculate_bpm, TimingPoint};
pub use collection_db::{
    parse_collection_bytes, read_stable_collections, serialize_collection_db,
    write_stable_collections, StableCollection, StableCollectionDatabase,
};
pub use error::OsuDbError;
pub use lazer_export::{
    export_lazer_beatmapset_osz, export_lazer_beatmapset_osz_to_path, export_lazer_skin_osk,
    export_lazer_skin_osk_to_path, format_beatmapset_osz_filename, format_lazer_export_filename,
    sanitize_zip_entry_name, sum_lazer_named_files_bytes,
};
pub use lazer_realm::{
    build_lazer_skin_records, build_sidecar_candidate_paths, classify_instantiation_info_str,
    filter_user_skins, is_protected_skin, resolve_lazer_blob_path, resolve_lazer_storage_dir,
    scan_lazer_skins_with_reader, LazerBeatmap, LazerBeatmapSet, LazerCollection, LazerData,
    LazerDatabaseReader, LazerNamedFile, LazerScore, LazerSkin, SidecarRealmReader,
    PROTECTED_SKIN_IDS,
};
pub use local_scan::{scan_songs_dir, ScannedBeatmap, ScannedBeatmapSet};
pub use osr_replay::{parse_osr_file, read_osr_header, read_osr_replay, Replay, SoloScoreInfo};
pub use osz_metadata::{collect_osz_osu_md5s, compute_osu_md5, parse_osu_content, OsuFileMetadata};
pub use restore::{
    build_lazer_staged_collections, classify_osk_archive_for_stable, collect_bundle_beatmap_osz,
    format_mods_bitmask, inspect_restore_bundle_logic, inspect_restore_bundle_logic_with_cache,
    inspect_restore_bundle_logic_with_progress, load_manifest, restore_stable_installation,
    restore_stable_installation_with_guard, InstalledBeatmapsCache, UnifiedManifest,
};
pub use scores_db::{
    parse_scores_db_bytes, read_stable_scores_db, serialize_scores_db, write_stable_scores_db,
    StableScoreEntry, StableScoresDatabase,
};
pub use stable_db::{
    read_stable_db, read_stable_db_header, StableBeatmap, StableDatabase, StableDbHeader,
};
