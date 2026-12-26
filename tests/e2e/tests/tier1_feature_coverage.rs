//! Tier 1: Feature Coverage E2E Tests (Happy Path)
//! Verifies standard operating conditions and core functional requirements.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines,
    clippy::unreadable_literal,
    clippy::similar_names,
    clippy::case_sensitive_file_extension_comparisons
)]

use bb_core::models::*;
use bb_core::status::BeatmapStatus;
use bb_fs::atomic::atomic_write_file;
use bb_fs::path_guards::*;
use bb_fs::portable::resolve_app_data_dir;
use bb_fs::process::is_osu_process_running;
use bb_fs::zip_verify::verify_osz_integrity;
use bb_osu_db::bpm::calculate_bpm;
use bb_osu_db::collection_db::{
    read_stable_collections, write_stable_collections, StableCollection, StableCollectionDatabase,
};
use bb_sqlite::normalize_text;
use e2e_tests::*;
use std::fs;
use tempfile::TempDir;

#[test]
fn test_tier1_bbak_manifest_serialization_and_inspection() {
    let manifest = BbakDocumentV2 {
        version: 2,
        exported_at: "2026-10-28T00:00:00Z".to_string(),
        total_sets: 2,
        total_collections: 1,
        sets: vec![
            BbakSetItem {
                id: 12345,
                title: "Test Song 1".to_string(),
                artist: "Test Artist 1".to_string(),
                creator: "TestMapper 1".to_string(),
                status: BeatmapStatus::Ranked,
                beatmap_count: 3,
            },
            BbakSetItem {
                id: 67890,
                title: "Test Song 2".to_string(),
                artist: "Test Artist 2".to_string(),
                creator: "TestMapper 2".to_string(),
                status: BeatmapStatus::Loved,
                beatmap_count: 1,
            },
        ],
        collections: vec![BbakCollectionItem {
            name: "Favorites".to_string(),
            source: None,
            md5_list: vec![
                "0123456789abcdef0123456789abcdef".to_string(),
                "fedcba9876543210fedcba9876543210".to_string(),
            ],
        }],
    };

    let serialized =
        serde_json::to_string_pretty(&manifest).expect("Manifest must serialize cleanly");
    assert!(serialized.contains("\"version\": 2"));
    assert!(serialized.contains("\"totalSets\": 2"));
    assert!(serialized.contains("\"Favorites\""));

    let deserialized: BbakDocumentV2 =
        serde_json::from_str(&serialized).expect("Manifest must deserialize cleanly");
    assert_eq!(deserialized.total_sets, 2);
    assert_eq!(deserialized.sets[0].status, BeatmapStatus::Ranked);
    assert_eq!(deserialized.sets[1].status, BeatmapStatus::Loved);
    assert_eq!(deserialized.collections[0].md5_list.len(), 2);
}

#[test]
fn test_tier1_collection_db_binary_roundtrip() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let target_file = temp_dir.path().join("collection.db");

    let original_collections = vec![
        StableCollection {
            name: "Anime Openings".to_string(),
            beatmap_md5s: vec![
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
            ],
        },
        StableCollection {
            name: "Stream Practice".to_string(),
            beatmap_md5s: vec!["cccccccccccccccccccccccccccccccc".to_string()],
        },
    ];

    let db_to_write = StableCollectionDatabase {
        version: 20250108,
        collections: original_collections,
    };

    write_stable_collections(&target_file, &db_to_write, false)
        .expect("write_stable_collections must succeed");
    assert!(target_file.exists());

    let read_db =
        read_stable_collections(&target_file, false).expect("read_stable_collections must succeed");
    assert_eq!(read_db.version, 20250108);
    assert_eq!(read_db.collections.len(), 2);
    assert_eq!(read_db.collections[0].name, "Anime Openings");
    assert_eq!(read_db.collections[0].beatmap_md5s.len(), 2);
    assert_eq!(read_db.collections[1].name, "Stream Practice");
}

#[test]
fn test_tier1_atomic_write_with_backup_snapshot() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let target = temp_dir.path().join("user_data.json");

    // Write initial file
    atomic_write_file(&target, b"{\"initial\": true}").expect("atomic write initial");
    assert_eq!(fs::read(&target).expect("read"), b"{\"initial\": true}");

    // Simulate .bak snapshot creation before overwriting
    let bak_target = temp_dir.path().join("user_data.json.bak");
    fs::copy(&target, &bak_target).expect("copy bak");

    // Atomic update
    atomic_write_file(&target, b"{\"initial\": false, \"updated\": true}")
        .expect("atomic write update");
    assert_eq!(
        fs::read(&target).expect("read"),
        b"{\"initial\": false, \"updated\": true}"
    );
    assert_eq!(
        fs::read(&bak_target).expect("read bak"),
        b"{\"initial\": true}"
    );
}

#[test]
fn test_tier1_path_guards_and_filename_sanitization() {
    // Sanitization of illegal archive characters
    assert_eq!(
        sanitize_archive_filename("Artist / Title <Hard> [Diff]?.osz"),
        "Artist _ Title _Hard_ [Diff]_.osz"
    );

    // Sanitization of Windows reserved device names
    assert_eq!(sanitize_archive_filename("CON.osz"), "_CON.osz");
    assert_eq!(sanitize_archive_filename("aux.osz"), "_aux.osz");
    assert_eq!(sanitize_archive_filename("NUL.osz"), "_NUL.osz");

    // External URL validation via guard_external_url
    assert!(guard_external_url("https://osu.ppy.sh/beatmapsets/12345").is_ok());
    assert!(guard_external_url("https://catboy.best/d/12345").is_ok());
    assert!(guard_external_url("file:///C:/Windows/System32").is_err());
    assert!(guard_external_url("javascript:alert(1)").is_err());
}

#[test]
fn test_tier1_zip_archive_packaging_and_verification() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let osz_path = temp_dir.path().join("valid_beatmap.osz");

    create_test_osz_archive(
        &osz_path,
        "Camellia",
        "Exit This Earth's Atomosphere",
        "Extra",
    )
    .expect("create test osz archive");

    let verification = verify_osz_integrity(&osz_path).expect("verify_osz_integrity");
    assert!(verification.has_osu_files);
    assert!(verification.entry_count >= 1);
}

#[test]
fn test_tier1_portable_mode_and_app_paths() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let exe_dir = temp_dir.path();
    let exe_file = exe_dir.join("osu-backup.exe");

    // Standard mode resolution
    let paths_std = resolve_app_data_dir(Some(&exe_file), None);
    assert!(!paths_std.is_portable);

    // Create marker .portable
    fs::write(exe_dir.join(".portable"), b"").expect("write marker");
    let paths_port = resolve_app_data_dir(Some(&exe_file), None);
    assert!(paths_port.is_portable);
    assert_eq!(paths_port.data_dir, exe_dir.join("data"));
    assert_eq!(paths_port.logs_dir, exe_dir.join("data").join("logs"));
}

#[test]
fn test_tier1_sqlite_normalization_and_diacritics() {
    // English normalization and whitespace collapsing
    assert_eq!(
        normalize_text("  Make   It   Funky  Now  "),
        "make it funky now"
    );
    assert_eq!(normalize_text("TUYU"), "tuyu");

    // Vietnamese diacritics stripping
    assert_eq!(
        normalize_text("Đường Đến Ngày Vinh Quang"),
        "duong den ngay vinh quang"
    );
    assert_eq!(normalize_text("Đi Đu Đưa Đi"), "di du dua di");
}

#[test]
fn test_tier1_bpm_calculation_algorithm() {
    // Single timing point 120 BPM (500ms beat length)
    let timing_points = vec![bb_osu_db::bpm::TimingPoint {
        offset: 0.0,
        bpm_duration: 500.0,
        inherits_bpm: true,
    }];

    let stats = calculate_bpm(&timing_points, 10000);
    assert_eq!(stats.main_bpm, 120.0);
    assert_eq!(stats.min_bpm, 120.0);
    assert_eq!(stats.max_bpm, 120.0);
}

#[test]
fn test_tier1_process_locking_guard() {
    // Testing the process check does not panic and accurately queries system
    let result = is_osu_process_running(None);
    assert!(result.is_ok());
    let status = result.unwrap();
    // In CI / test environment, osu! is not running
    println!(
        "Process check: running={}, pid={:?}",
        status.running, status.process_id
    );
}

#[test]
fn test_tier1_mock_stable_environment_scan() {
    let mock = MockStableEnv::new().expect("MockStableEnv");

    // Install mock skins
    mock.install_mock_skin("Yugen", true, false)
        .expect("install Yugen");
    mock.install_mock_skin("ModernLazer", false, true)
        .expect("install ModernLazer");

    // Install mock beatmaps
    mock.install_mock_beatmapset("12345 Artist - Title", 101, 12345, "Insane")
        .expect("install beatmap");

    assert!(mock.skins_dir().join("Yugen").join("skin.ini").exists());
    assert!(mock
        .skins_dir()
        .join("ModernLazer")
        .join("skin.json")
        .exists());
    assert!(mock.songs_dir().join("12345 Artist - Title").exists());
}
