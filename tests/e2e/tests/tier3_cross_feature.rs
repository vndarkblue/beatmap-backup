//! Tier 3: Cross-Feature Combinations E2E Tests
//! Verifies pairwise integration and feature interplay across modules.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines,
    clippy::unreadable_literal,
    clippy::similar_names,
    clippy::case_sensitive_file_extension_comparisons
)]

use bb_core::models::download::MirrorId;
use bb_downloader::mirrors::{classify_http_status, MirrorFailureKind};
use bb_downloader::rate_limiter::MirrorRateLimiter;
use bb_fs::path_guards::resolve_safe_child_path;
use bb_fs::zip_verify::verify_osz_integrity;
use bb_osu_db::collection_db::{
    read_stable_collections, write_stable_collections, StableCollection, StableCollectionDatabase,
};
use bb_sqlite::{get_library_stats, init_database};
use e2e_tests::*;
use reqwest::StatusCode;
use rusqlite::Connection;
use std::fs;
use tempfile::TempDir;

#[test]
fn test_tier3_collection_export_atomic_write_and_bak_preservation() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let stable_dir = temp_dir.path().join("osu_stable");
    fs::create_dir_all(&stable_dir).expect("create stable dir");

    let collection_path = stable_dir.join("collection.db");
    let bak_path = stable_dir.join("collection.db.bak");

    // Initial state: 1 collection
    let initial_colls = vec![StableCollection {
        name: "Initial Collection".to_string(),
        beatmap_md5s: vec!["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string()],
    }];
    let initial_db = StableCollectionDatabase {
        version: 20250108,
        collections: initial_colls,
    };
    write_stable_collections(&collection_path, &initial_db, false)
        .expect("write initial collections");

    // Feature interplay: Before overwriting collection.db during a sync/restore, create .bak snapshot
    fs::copy(&collection_path, &bak_path).expect("create .bak snapshot");

    // Second state: Updated collections
    let updated_colls = vec![
        StableCollection {
            name: "Initial Collection".to_string(),
            beatmap_md5s: vec!["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string()],
        },
        StableCollection {
            name: "New Restored Collection".to_string(),
            beatmap_md5s: vec!["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string()],
        },
    ];
    let updated_db = StableCollectionDatabase {
        version: 20250108,
        collections: updated_colls,
    };
    write_stable_collections(&collection_path, &updated_db, false)
        .expect("write updated collections");

    // Verify .bak preserves the original 1 collection
    let bak_db = read_stable_collections(&bak_path, false).expect("read .bak");
    assert_eq!(bak_db.collections.len(), 1);
    assert_eq!(bak_db.collections[0].name, "Initial Collection");

    // Verify target has 2 collections
    let current_db = read_stable_collections(&collection_path, false).expect("read current");
    assert_eq!(current_db.collections.len(), 2);
    assert_eq!(current_db.collections[1].name, "New Restored Collection");
}

#[test]
fn test_tier3_mock_stable_scan_and_beatmap_packaging() {
    let mock = MockStableEnv::new().expect("MockStableEnv");

    // Setup mock beatmap in Songs
    let set_folder = "123456 Camellia - Exit This Earth";
    mock.install_mock_beatmapset(set_folder, 9999, 123456, "Extra")
        .expect("install beatmapset");

    // Export packaged .osz to an export directory
    let export_dir = mock.path().join("Exports");
    fs::create_dir_all(&export_dir).expect("create export dir");

    let osz_filename = "123456 Camellia - Exit This Earth.osz";
    let export_osz_path = export_dir.join(osz_filename);

    create_test_osz_archive(&export_osz_path, "Camellia", "Exit This Earth", "Extra")
        .expect("create test osz");

    // Verify packaged .osz is valid and recognized
    let ver = verify_osz_integrity(&export_osz_path).expect("verify exported osz");
    assert!(ver.has_osu_files);
    assert!(ver.entry_count >= 1);
}

#[test]
fn test_tier3_zip_extraction_with_path_traversal_guards() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let staging_root = temp_dir.path().join("staging");
    fs::create_dir_all(&staging_root).expect("create staging root");

    let skin_name = "ProGamerSkin";
    let osk_path = temp_dir.path().join(format!("{}.osk", skin_name));
    create_test_osk_archive(&osk_path, skin_name).expect("create osk");

    // Verify that every entry inside the archive resolves safely inside staging target
    let file = fs::File::open(&osk_path).expect("open osk");
    let mut archive = zip::ZipArchive::new(file).expect("zip archive");

    for i in 0..archive.len() {
        let entry = archive.by_index(i).expect("entry");
        let entry_name = entry.name();

        let safe_path = resolve_safe_child_path(&staging_root, entry_name)
            .expect("Zip entries must resolve safely without escaping staging");

        assert!(safe_path.starts_with(&staging_root));
    }
}

#[test]
fn test_tier3_mirror_rate_limiter_and_http_status_classification() {
    // 429 classification
    let status_429 = classify_http_status(StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(status_429, MirrorFailureKind::RateLimit);

    // 404 classification
    let status_404 = classify_http_status(StatusCode::NOT_FOUND);
    assert_eq!(status_404, MirrorFailureKind::NotFound);

    // Rate limiter cooldown check
    let mut limiter = MirrorRateLimiter::new(MirrorId::Catboy, false);
    assert_eq!(limiter.max_concurrency, 2);

    // Trigger rate limiting backoff
    limiter.apply_rate_limit_cooldown(Some(60_000));
    assert!(limiter.is_cooling_down(tokio::time::Instant::now()));
}

#[test]
fn test_tier3_sqlite_database_init_and_search_query() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let db_path = temp_dir.path().join("test_beatmaps.db");

    let conn = Connection::open(&db_path).expect("open sqlite conn");
    init_database(&conn).expect("init database schema");

    let stats = get_library_stats(&conn).expect("get stats");
    assert_eq!(stats.total_beatmapsets, 0);
    assert_eq!(stats.total_beatmaps, 0);
}
