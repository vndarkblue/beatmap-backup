//! Restore & manifest loading module for osu!stable and osu!lazer backup bundles.

pub mod inspect;
pub mod manifest;
pub mod stable;

pub use inspect::{
    format_mods_bitmask, inspect_restore_bundle_logic, inspect_restore_bundle_logic_with_cache,
    inspect_restore_bundle_logic_with_progress, InstalledBeatmapsCache,
};
pub use manifest::{
    build_lazer_staged_collections, collect_bundle_beatmap_osz, load_manifest, UnifiedManifest,
};
pub use stable::{
    classify_osk_archive_for_stable, restore_stable_installation,
    restore_stable_installation_with_guard,
};
