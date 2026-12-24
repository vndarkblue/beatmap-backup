//! Tier 2: Boundary & Corner Cases E2E Tests
//! Verifies limits, zero-byte inputs, corrupted files, Zip-Slip path traversal, and Unicode robustness.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines,
    clippy::unreadable_literal,
    clippy::similar_names,
    clippy::case_sensitive_file_extension_comparisons
)]

use bb_fs::path_guards::{resolve_safe_child_path, sanitize_archive_filename};
use bb_fs::zip_verify::verify_osz_integrity;
use bb_osu_db::bpm::{calculate_bpm, TimingPoint};
use bb_osu_db::collection_db::{
    read_stable_collections, write_stable_collections, StableCollection, StableCollectionDatabase,
};
use std::fs::{self, File};
use tempfile::TempDir;

#[test]
fn test_tier2_empty_collection_database() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let db_path = temp_dir.path().join("collection.db");

    // Write empty collections list (0 collections)
    let empty_db = StableCollectionDatabase {
        version: 20250108,
        collections: vec![],
    };
    write_stable_collections(&db_path, &empty_db, false).expect("write empty collections");

    let read_db = read_stable_collections(&db_path, false).expect("parse empty collections");
    assert_eq!(read_db.version, 20250108);
    assert_eq!(read_db.collections.len(), 0);
}

#[test]
fn test_tier2_zero_byte_archive_rejection() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let zero_osz = temp_dir.path().join("zero.osz");
    File::create(&zero_osz).expect("create zero-byte file");

    let res = verify_osz_integrity(&zero_osz);
    assert!(
        res.is_err(),
        "Zero-byte file must be rejected as invalid archive"
    );
}

#[test]
fn test_tier2_fake_html_error_payload_rejection() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let fake_osz = temp_dir.path().join("cloudflare_error.osz");

    let html_content = b"<!DOCTYPE html><html><head><title>404 Not Found</title></head><body><h1>Beatmap Not Found on Mirror</h1></body></html>";
    fs::write(&fake_osz, html_content).expect("write html file");

    let res = verify_osz_integrity(&fake_osz);
    assert!(
        res.is_err(),
        "HTML error payload disguised as .osz must be rejected"
    );
}

#[test]
fn test_tier2_zip_slip_path_traversal_defense() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let base_dir = temp_dir.path().join("safe_extract_root");
    fs::create_dir_all(&base_dir).expect("create base dir");

    // Valid child path
    let safe_res = resolve_safe_child_path(&base_dir, "Skins/MySkin/cursor.png");
    assert!(safe_res.is_ok());
    assert!(safe_res.unwrap().starts_with(&base_dir));

    // Traversals with parent references
    let attack_1 = resolve_safe_child_path(&base_dir, "../evil.exe");
    assert!(attack_1.is_err(), "Parent traversal '../' must be rejected");

    let attack_2 = resolve_safe_child_path(&base_dir, "nested/../../Windows/System32/calc.exe");
    assert!(attack_2.is_err(), "Deep parent traversal must be rejected");

    // Traversals with backslashes
    let attack_3 = resolve_safe_child_path(&base_dir, "..\\evil.dll");
    assert!(
        attack_3.is_err(),
        "Windows backslash traversal must be rejected"
    );

    // Absolute paths
    let attack_4 = resolve_safe_child_path(&base_dir, "C:\\Windows\\System32\\cmd.exe");
    assert!(attack_4.is_err(), "Absolute drive path must be rejected");
}

#[test]
fn test_tier2_archive_filename_length_and_boundary_sanitization() {
    // 300-character long title
    let long_title = "A".repeat(300);
    let filename = format!("{}.osz", long_title);
    let sanitized = sanitize_archive_filename(&filename);

    // Must be bounded within filesystem max component limits (<= 200 bytes before extension)
    assert!(sanitized.len() <= 220);
    assert!(sanitized.ends_with(".osz"));
    assert!(!sanitized.contains('/'));
    assert!(!sanitized.contains('\\'));
}

#[test]
fn test_tier2_bpm_calculation_boundary_cases() {
    // 0 timing points
    let empty_tps: Vec<TimingPoint> = vec![];
    let stats_empty = calculate_bpm(&empty_tps, 5000);
    assert_eq!(stats_empty.main_bpm, 0.0);
    assert_eq!(stats_empty.min_bpm, 0.0);
    assert_eq!(stats_empty.max_bpm, 0.0);

    // Inherited vs uninherited points with negative offsets
    let complex_tps = vec![
        TimingPoint {
            offset: -50.0,
            bpm_duration: 300.0, // 200 BPM
            inherits_bpm: true,
        },
        TimingPoint {
            offset: 1000.0,
            bpm_duration: -100.0, // Inherited green line (slider velocity) -> must NOT alter BPM
            inherits_bpm: false,
        },
    ];

    let stats_complex = calculate_bpm(&complex_tps, 10000);
    assert_eq!(stats_complex.main_bpm, 200.0);
    assert_eq!(stats_complex.min_bpm, 200.0);
    assert_eq!(stats_complex.max_bpm, 200.0);
}

#[test]
fn test_tier2_corrupted_truncated_zip_rejection() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let corrupt_zip = temp_dir.path().join("corrupt.osz");

    // Standard ZIP header PK\x03\x04 followed by random truncated garbage
    let corrupt_bytes = b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00truncated_garbage";
    fs::write(&corrupt_zip, corrupt_bytes).expect("write corrupt zip");

    let res = verify_osz_integrity(&corrupt_zip);
    assert!(
        res.is_err(),
        "Truncated ZIP missing central directory must be rejected"
    );
}

#[test]
fn test_tier2_unicode_and_special_characters_in_collections() {
    let temp_dir = TempDir::new().expect("TempDir failed");
    let db_path = temp_dir.path().join("collection.db");

    let collections = vec![
        StableCollection {
            name: "日本語コレクション 🎵 (Japanese & Emoji)".to_string(),
            beatmap_md5s: vec!["11111111111111111111111111111111".to_string()],
        },
        StableCollection {
            name: "Bộ sưu tập tiếng Việt có dấu: sắc, huyền, hỏi, ngã, nặng".to_string(),
            beatmap_md5s: vec!["22222222222222222222222222222222".to_string()],
        },
    ];

    let unicode_db = StableCollectionDatabase {
        version: 20250108,
        collections,
    };
    write_stable_collections(&db_path, &unicode_db, false).expect("write unicode collections");
    let read_db = read_stable_collections(&db_path, false).expect("parse unicode collections");

    assert_eq!(read_db.collections.len(), 2);
    assert_eq!(
        read_db.collections[0].name,
        "日本語コレクション 🎵 (Japanese & Emoji)"
    );
    assert_eq!(
        read_db.collections[1].name,
        "Bộ sưu tập tiếng Việt có dấu: sắc, huyền, hỏi, ngã, nặng"
    );
}
