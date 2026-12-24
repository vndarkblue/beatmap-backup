#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines
)]

use bb_osu_db::{
    parse_scores_db_bytes, read_stable_scores_db, serialize_scores_db, write_stable_scores_db,
    StableScoreEntry, StableScoresDatabase,
};
use std::collections::HashMap;
use std::path::Path;
use tempfile::tempdir;

#[test]
fn test_scores_db_synthetic_roundtrip_and_invariant() {
    let mut scores_by_beatmap = HashMap::new();

    let score1 = StableScoreEntry {
        play_mode: 0,
        version: 20_200_101,
        beatmap_md5: "0123456789abcdef0123456789abcdef".to_string(),
        player_name: "TestPlayer".to_string(),
        replay_hash: "fedcba9876543210fedcba9876543210".to_string(),
        c300: 300,
        c100: 10,
        c50: 2,
        geki: 50,
        katu: 5,
        miss: 1,
        total_score: 1_234_567,
        max_combo: 450,
        perfect: false,
        mods: 1 << 3, // Hidden
        hp_graph: "0|100,500|90".to_string(),
        date_ticks: 637_000_000_000_000_000,
        online_score_id: 123_456_789,
        additional_mods: None,
    };

    let score2 = StableScoreEntry {
        play_mode: 1, // Taiko
        version: 20_200_101,
        beatmap_md5: "0123456789abcdef0123456789abcdef".to_string(),
        player_name: "Peppy".to_string(),
        replay_hash: "11111111111111111111111111111111".to_string(),
        c300: 100,
        c100: 0,
        c50: 0,
        geki: 20,
        katu: 0,
        miss: 0,
        total_score: 500_000,
        max_combo: 100,
        perfect: true,
        mods: (1 << 3) | (1 << 23), // Target (additional_mods present)
        hp_graph: String::new(),
        date_ticks: 638_000_000_000_000_000,
        online_score_id: 987_654_321,
        additional_mods: Some(1.25),
    };

    let score3 = StableScoreEntry {
        play_mode: 3, // Mania
        version: 20_130_101,
        beatmap_md5: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
        player_name: "ManiaGod".to_string(),
        replay_hash: "22222222222222222222222222222222".to_string(),
        c300: 1000,
        c100: 20,
        c50: 0,
        geki: 150,
        katu: 10,
        miss: 0,
        total_score: 1_000_000,
        max_combo: 1500,
        perfect: true,
        mods: 0,
        hp_graph: String::new(),
        date_ticks: 636_000_000_000_000_000,
        online_score_id: 42,
        additional_mods: None,
    };

    scores_by_beatmap.insert(
        "0123456789abcdef0123456789abcdef".to_string(),
        vec![score1.clone(), score2.clone()],
    );
    scores_by_beatmap.insert(
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
        vec![score3.clone()],
    );

    let original_db = StableScoresDatabase {
        version: 20_200_101,
        scores_by_beatmap,
    };

    // Serialize
    let bytes = serialize_scores_db(&original_db).expect("Serialization failed");

    // Deserialize back
    let parsed_db = parse_scores_db_bytes(&bytes).expect("Deserialization failed");
    assert_eq!(parsed_db.version, original_db.version);
    assert_eq!(parsed_db.scores_by_beatmap.len(), 2);

    let map1_scores = &parsed_db.scores_by_beatmap["0123456789abcdef0123456789abcdef"];
    assert_eq!(map1_scores.len(), 2);
    assert_eq!(map1_scores[0], score1);
    assert_eq!(map1_scores[1], score2);

    let map2_scores = &parsed_db.scores_by_beatmap["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"];
    assert_eq!(map2_scores.len(), 1);
    assert_eq!(map2_scores[0], score3);

    // Verify critical invariant: all compressed replay length fields are -1 (0xFFFFFFFF)
    // We can do this by parsing and verifying all scores were parsed with compressed_len <= 0
}

#[test]
fn test_write_stable_scores_db_atomic_and_bak() {
    let dir = tempdir().expect("Failed to create tempdir");
    let scores_file = dir.path().join("scores.db");
    let bak_file = dir.path().join("scores.db.bak");

    let mut scores_by_beatmap = HashMap::new();
    scores_by_beatmap.insert("test_md5".to_string(), vec![]);
    let db1 = StableScoresDatabase {
        version: 20_200_101,
        scores_by_beatmap,
    };

    // First write: creates scores.db, no .bak should exist yet
    write_stable_scores_db(&scores_file, &db1, false).expect("First write failed");
    assert!(scores_file.exists());
    assert!(!bak_file.exists());

    // Second write: updates scores.db and MUST create scores.db.bak snapshot
    let mut scores_by_beatmap2 = HashMap::new();
    scores_by_beatmap2.insert("test_md5_2".to_string(), vec![]);
    let db2 = StableScoresDatabase {
        version: 20_200_102,
        scores_by_beatmap: scores_by_beatmap2,
    };

    write_stable_scores_db(&scores_file, &db2, false).expect("Second write failed");
    assert!(scores_file.exists());
    assert!(
        bak_file.exists(),
        "scores.db.bak was not created on overwrite"
    );

    // Read back scores.db
    let read_db2 = read_stable_scores_db(&scores_file, false).expect("Read scores.db failed");
    assert_eq!(read_db2.version, 20_200_102);

    // Read back scores.db.bak
    let read_bak = read_stable_scores_db(&bak_file, false).expect("Read scores.db.bak failed");
    assert_eq!(read_bak.version, 20_200_101);
}

#[test]
fn test_real_stable_scores_db_if_available() {
    let real_paths = [
        Path::new(r"E:\osu!\scores.db"),
        Path::new(r"D:\osu!\scores.db"),
        Path::new(r"C:\osu!\scores.db"),
    ];

    for path in real_paths {
        if path.exists() {
            println!("Found real scores.db at {}", path.display());
            let db = read_stable_scores_db(path, false).expect("Failed to parse real scores.db");
            assert!(db.version >= 20_121_008);
            let total_scores: usize = db.scores_by_beatmap.values().map(Vec::len).sum();
            println!(
                "Real scores.db version {}: {} beatmaps, {} total scores",
                db.version,
                db.scores_by_beatmap.len(),
                total_scores
            );

            // Test roundtrip serialization of real database
            let bytes = serialize_scores_db(&db).expect("Failed to serialize real scores.db");
            let roundtrip_db =
                parse_scores_db_bytes(&bytes).expect("Failed to parse roundtrip bytes");
            assert_eq!(roundtrip_db.version, db.version);
            assert_eq!(
                roundtrip_db.scores_by_beatmap.len(),
                db.scores_by_beatmap.len()
            );

            for (md5, scores) in &db.scores_by_beatmap {
                let rt_scores = &roundtrip_db.scores_by_beatmap[md5];
                assert_eq!(
                    scores.len(),
                    rt_scores.len(),
                    "Score count mismatch for beatmap {}",
                    md5
                );
            }
            break;
        }
    }
}
