#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::float_cmp,
    clippy::uninlined_format_args,
    clippy::too_many_lines
)]

use bb_osu_db::{LazerDatabaseReader, SidecarRealmReader};
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
struct GoldenRealmRecord {
    md5: String,
    online_md5: String,
    beatmap_id: Option<i32>,
    set_id: Option<i32>,
    mode: i32,
    status: i32,
    ar: Option<f32>,
    cs: Option<f32>,
    hp: Option<f32>,
    od: Option<f32>,
    bpm: f64,
    length_ms: f64,
    star_rating: Option<f64>,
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
fn test_golden_lazer_realm_parity() {
    let Some(base_dir) = golden_fixtures_dir() else {
        return;
    };
    let realm_path = base_dir.join("client.realm");
    let expected_json_path = base_dir.join("expected-realm.json");

    assert!(
        realm_path.exists(),
        "Golden client.realm fixture not found at {}",
        realm_path.display()
    );
    assert!(
        expected_json_path.exists(),
        "Expected JSON fixture not found at {}",
        expected_json_path.display()
    );

    // 1. Load expected golden JSON
    let json_bytes = fs::read(expected_json_path).expect("Failed to read expected-realm.json");
    let golden_records: Vec<GoldenRealmRecord> =
        serde_json::from_slice(&json_bytes).expect("Failed to parse expected-realm.json");

    assert_eq!(
        golden_records.len(),
        6,
        "Expected 6 golden records in expected-realm.json"
    );

    let md5_keys: Vec<&str> = golden_records.iter().map(|r| r.md5.as_str()).collect();

    // 2. Initialize sidecar reader
    let reader = SidecarRealmReader::new(&realm_path);

    // 3. Read the 6 target beatmaps via the sidecar
    let beatmaps = reader
        .read_beatmaps_by_md5s(&md5_keys)
        .expect("Failed to read beatmaps from client.realm via sidecar");

    assert_eq!(
        beatmaps.len(),
        6,
        "Expected 6 beatmaps returned for golden MD5 list"
    );

    // 4. Assert 100% field parity against golden JSON
    for golden in &golden_records {
        let matched = beatmaps
            .iter()
            .find(|b| b.md5.eq_ignore_ascii_case(&golden.md5))
            .unwrap_or_else(|| panic!("Golden MD5 {} not returned by realm reader", golden.md5));

        assert_eq!(
            matched.online_md5.to_ascii_lowercase(),
            golden.online_md5.to_ascii_lowercase(),
            "online_md5 mismatch for MD5 {}",
            golden.md5
        );

        let actual_bmid = if matched.online_id > 0 {
            Some(matched.online_id)
        } else {
            None
        };
        assert_eq!(
            actual_bmid, golden.beatmap_id,
            "beatmap_id mismatch for MD5 {}",
            golden.md5
        );

        let actual_setid = if matched.beatmap_set_id > 0 {
            Some(matched.beatmap_set_id)
        } else {
            None
        };
        assert_eq!(
            actual_setid, golden.set_id,
            "set_id mismatch for MD5 {}",
            golden.md5
        );

        assert_eq!(
            matched.ruleset_id, golden.mode,
            "mode (ruleset_id) mismatch for MD5 {}",
            golden.md5
        );
        assert_eq!(
            matched.status, golden.status,
            "status mismatch for MD5 {}",
            golden.md5
        );

        if let Some(exp_ar) = golden.ar {
            assert!(
                (matched.approach_rate - exp_ar).abs() < 1e-4,
                "AR mismatch for MD5 {}: actual {}, expected {}",
                golden.md5,
                matched.approach_rate,
                exp_ar
            );
        }
        if let Some(exp_cs) = golden.cs {
            assert!(
                (matched.circle_size - exp_cs).abs() < 1e-4,
                "CS mismatch for MD5 {}: actual {}, expected {}",
                golden.md5,
                matched.circle_size,
                exp_cs
            );
        }
        if let Some(exp_hp) = golden.hp {
            assert!(
                (matched.drain_rate - exp_hp).abs() < 1e-4,
                "HP (drain_rate) mismatch for MD5 {}: actual {}, expected {}",
                golden.md5,
                matched.drain_rate,
                exp_hp
            );
        }
        if let Some(exp_od) = golden.od {
            assert!(
                (matched.overall_difficulty - exp_od).abs() < 1e-4,
                "OD mismatch for MD5 {}: actual {}, expected {}",
                golden.md5,
                matched.overall_difficulty,
                exp_od
            );
        }

        assert!(
            (matched.bpm - golden.bpm).abs() < 1e-4,
            "BPM mismatch for MD5 {}: actual {}, expected {}",
            golden.md5,
            matched.bpm,
            golden.bpm
        );
        assert!(
            (matched.length - golden.length_ms).abs() < 1e-4,
            "length_ms mismatch for MD5 {}: actual {}, expected {}",
            golden.md5,
            matched.length,
            golden.length_ms
        );

        if let Some(exp_sr) = golden.star_rating {
            assert!(
                (matched.star_rating - exp_sr).abs() < 1e-4,
                "star_rating mismatch for MD5 {}: actual {}, expected {}",
                golden.md5,
                matched.star_rating,
                exp_sr
            );
        }
    }

    // 5. Also verify collections reading works cleanly
    let collections = reader
        .read_collections()
        .expect("Failed to read collections from client.realm via sidecar");
    assert!(
        !collections.is_empty(),
        "Expected non-empty collections in client.realm"
    );
}

#[test]
fn test_golden_lazer_realm_skins() {
    let Some(base_dir) = golden_fixtures_dir() else {
        return;
    };
    let realm_path = base_dir.join("client.realm");
    assert!(
        realm_path.exists(),
        "client.realm not found at {}",
        realm_path.display()
    );

    let reader = SidecarRealmReader::new(&realm_path);
    let skins = reader
        .read_skins()
        .expect("Failed to read skins from client.realm via sidecar");

    assert_eq!(
        skins.len(),
        70,
        "Expected 70 total skins in golden client.realm"
    );

    let protected_skins: Vec<_> = skins.iter().filter(|s| s.protected).collect();
    assert_eq!(
        protected_skins.len(),
        5,
        "Expected exactly 5 protected built-in skins in golden client.realm"
    );

    let user_skins: Vec<_> = skins.iter().filter(|s| !s.protected).collect();
    assert_eq!(user_skins.len(), 65, "Expected 65 user custom skins");

    // All custom user skins should have files (including skin.ini)
    for skin in &user_skins {
        assert!(
            !skin.files.is_empty(),
            "Custom skin '{}' should have associated files",
            skin.name
        );
        let has_ini = skin
            .files
            .iter()
            .any(|f| f.filename.eq_ignore_ascii_case("skin.ini"));
        assert!(
            has_ini,
            "Custom skin '{}' should contain a skin.ini file",
            skin.name
        );
    }
}

#[test]
fn test_golden_lazer_realm_scores() {
    let Some(base_dir) = golden_fixtures_dir() else {
        return;
    };
    let realm_path = base_dir.join("client.realm");
    assert!(
        realm_path.exists(),
        "client.realm not found at {}",
        realm_path.display()
    );

    let reader = SidecarRealmReader::new(&realm_path);
    let scores = reader
        .read_scores()
        .expect("Failed to read scores from client.realm via sidecar");

    assert_eq!(
        scores.len(),
        854,
        "Expected 854 scores in golden client.realm"
    );

    let mut rank_counts = std::collections::HashMap::new();
    let mut non_empty_md5_count = 0;
    let mut scores_with_replay_files = 0;

    for score in &scores {
        assert!(!score.id.is_empty(), "Score id must not be empty");
        assert!(
            score.accuracy >= 0.0 && score.accuracy <= 1.0,
            "Score accuracy {} out of bounds [0.0, 1.0]",
            score.accuracy
        );
        assert!(score.total_score >= 0, "Total score must be non-negative");

        *rank_counts.entry(score.rank.clone()).or_insert(0) += 1;

        if !score.beatmap_md5.is_empty() {
            non_empty_md5_count += 1;
        }

        if !score.files.is_empty() {
            scores_with_replay_files += 1;
            let replay_file = &score.files[0];
            assert!(
                !replay_file.file_hash.is_empty(),
                "Replay file hash must not be empty for score {}",
                score.id
            );
            assert!(
                std::path::Path::new(&replay_file.filename)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("osr")),
                "Replay file name should end with .osr, got {}",
                replay_file.filename
            );
        }
    }

    // Verify non-empty MD5 linkage
    assert!(
        non_empty_md5_count > 800,
        "Expected >800 scores linked to beatmap MD5s, found {}",
        non_empty_md5_count
    );

    // Verify all 854 scores have replay files
    assert_eq!(
        scores_with_replay_files, 854,
        "Expected all 854 scores to reference a replay file in client.realm"
    );

    // Verify standard rank representation is present
    assert!(
        rank_counts.contains_key("S") || rank_counts.contains_key("A"),
        "Expected common ranks (S, A) in scores dataset"
    );
}

#[test]
fn test_golden_lazer_realm_large_md5_filter_stdin() {
    let Some(base_dir) = golden_fixtures_dir() else {
        return;
    };
    let realm_path = base_dir.join("client.realm");
    let expected_json_path = base_dir.join("expected-realm.json");

    assert!(realm_path.exists(), "client.realm fixture missing");
    assert!(
        expected_json_path.exists(),
        "expected-realm.json fixture missing"
    );

    let json_bytes = fs::read(expected_json_path).expect("Failed to read expected-realm.json");
    let golden_records: Vec<GoldenRealmRecord> =
        serde_json::from_slice(&json_bytes).expect("Failed to parse expected-realm.json");

    // Construct a large list of >1,200 MD5s (1,500 total) to exceed Windows 32,767-char CLI limit.
    // 1,500 * 33 chars = ~49,500 chars (would trigger os error 206 if passed via command line).
    let mut large_md5s: Vec<String> = Vec::with_capacity(1500);

    // Include the 6 golden MD5 hashes scattered across the query
    for golden in &golden_records {
        large_md5s.push(golden.md5.clone());
    }

    // Generate 1,494 synthetic non-matching MD5 hashes
    for i in 0..1494 {
        large_md5s.push(format!("{:032x}", i + 0x1000_0000));
    }

    let md5_refs: Vec<&str> = large_md5s.iter().map(String::as_str).collect();

    let reader = SidecarRealmReader::new(&realm_path);
    let matched_beatmaps = reader
        .read_beatmaps_by_md5s(&md5_refs)
        .expect("Streaming >1,200 MD5 hashes via stdin must succeed without os error 206");

    assert_eq!(
        matched_beatmaps.len(),
        6,
        "Expected exactly the 6 golden beatmaps returned from large MD5 list"
    );

    for golden in &golden_records {
        let exists = matched_beatmaps
            .iter()
            .any(|b| b.md5.eq_ignore_ascii_case(&golden.md5));
        assert!(
            exists,
            "Golden MD5 {} must be found in large query results",
            golden.md5
        );
    }
}
