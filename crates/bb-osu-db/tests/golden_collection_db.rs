#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args
)]

use bb_osu_db::{
    parse_collection_bytes, read_stable_collections, serialize_collection_db,
    StableCollectionDatabase,
};
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
struct GoldenCollectionEntry {
    name: String,
    beatmap_count: usize,
    md5s: Vec<String>,
}

fn golden_fixtures_dir() -> Option<PathBuf> {
    let dir = std::env::var("OSU_GOLDEN_FIXTURES_DIR")
        .unwrap_or_else(|_| r"D:\coding\osu resources".to_string());
    let base = PathBuf::from(dir);
    if !base.exists() && std::env::var("CI").is_ok() {
        eprintln!(
            "Skipping golden fixture test on headless CI runner (missing {})",
            base.display()
        );
        return None;
    }
    Some(base)
}

#[test]
fn test_golden_collection_db_parity_and_roundtrip() {
    let Some(base_dir) = golden_fixtures_dir() else {
        return;
    };
    let db_path = base_dir.join("collection.db");
    let expected_json_path = base_dir.join("expected-collection.json");

    assert!(
        db_path.exists(),
        "Golden collection.db fixture not found at {}",
        db_path.display()
    );
    assert!(
        expected_json_path.exists(),
        "Expected JSON fixture not found at {}",
        expected_json_path.display()
    );

    // 1. Read binary collections
    let parsed =
        read_stable_collections(db_path, false).expect("Failed to parse collection.db binary");

    // 2. Load expected golden JSON
    let json_bytes = fs::read(expected_json_path).expect("Failed to read expected-collection.json");
    let golden_collections: Vec<GoldenCollectionEntry> = serde_json::from_slice(&json_bytes)
        .expect("Failed to deserialize expected-collection.json");

    assert_eq!(
        parsed.collections.len(),
        golden_collections.len(),
        "Collection count mismatch: actual {}, expected {}",
        parsed.collections.len(),
        golden_collections.len()
    );

    // 3. Assert 100% parity for each collection
    for (actual, expected) in parsed.collections.iter().zip(golden_collections.iter()) {
        assert_eq!(
            actual.name, expected.name,
            "Collection name mismatch: actual {}, expected {}",
            actual.name, expected.name
        );
        assert_eq!(
            actual.beatmap_md5s.len(),
            expected.beatmap_count,
            "Beatmap count mismatch for collection {}",
            actual.name
        );
        assert_eq!(
            actual.beatmap_md5s, expected.md5s,
            "MD5 hashes mismatch for collection {}",
            actual.name
        );
    }

    // 4. Roundtrip test: serialize and re-parse
    let binary = serialize_collection_db(&parsed).expect("Failed to serialize collection db");
    let re_parsed: StableCollectionDatabase =
        parse_collection_bytes(&binary).expect("Failed to re-parse serialized collection bytes");

    assert_eq!(
        parsed, re_parsed,
        "Binary serialization roundtrip produced differing database content"
    );
}
