#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::float_cmp,
    clippy::uninlined_format_args,
    clippy::too_many_lines
)]

use bb_osu_db::read_stable_db;
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
struct GoldenOsuRecord {
    md5: String,
    beatmap_id: i32,
    set_id: i32,
    mode: u8,
    status: u8,
    ar: f32,
    cs: f32,
    hp: f32,
    od: f32,
    bpm_min: f64,
    bpm_max: f64,
    bpm_main: f64,
    total_time_ms: i32,
    drain_time_sec: i32,
    star_rating: f64,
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
fn test_golden_stable_db_parity() {
    let Some(base_dir) = golden_fixtures_dir() else {
        return;
    };
    let db_path = base_dir.join("osu!.db");
    let expected_json_path = base_dir.join("expected-osu.db.json");

    assert!(
        db_path.exists(),
        "Golden fixture not found at {}",
        db_path.display()
    );
    assert!(
        expected_json_path.exists(),
        "Expected JSON fixture not found at {}",
        expected_json_path.display()
    );

    // 1. Read binary database without process guard (testing static fixture)
    let parsed_db = read_stable_db(db_path, false).expect("Failed to parse osu!.db");

    assert!(
        parsed_db.version >= 20_191_105,
        "Expected version >= 20191105, got {}",
        parsed_db.version
    );
    assert_eq!(
        parsed_db.beatmaps.len(),
        55,
        "Expected 55 beatmaps in golden osu!.db"
    );

    // 2. Load expected golden JSON
    let json_bytes = fs::read(expected_json_path).expect("Failed to read expected-osu.db.json");
    let golden_records: Vec<GoldenOsuRecord> =
        serde_json::from_slice(&json_bytes).expect("Failed to parse expected-osu.db.json");

    assert_eq!(
        golden_records.len(),
        6,
        "Expected 6 golden records in expected-osu.db.json"
    );

    // 3. Assert 100% field parity for each golden MD5
    for golden in &golden_records {
        let matched = parsed_db
            .beatmaps
            .iter()
            .find(|b| b.md5.eq_ignore_ascii_case(&golden.md5))
            .unwrap_or_else(|| panic!("Golden MD5 {} not found in parsed osu!.db", golden.md5));

        assert_eq!(
            matched.map_id, golden.beatmap_id,
            "beatmap_id mismatch for MD5 {}",
            golden.md5
        );
        assert_eq!(
            matched.mapset_id, golden.set_id,
            "set_id mismatch for MD5 {}",
            golden.md5
        );
        assert_eq!(
            matched.play_mode, golden.mode,
            "mode mismatch for MD5 {}",
            golden.md5
        );
        assert_eq!(
            matched.submission_status, golden.status,
            "status byte mismatch for MD5 {}",
            golden.md5
        );

        assert!(
            (matched.ar - golden.ar).abs() < 1e-4,
            "AR mismatch for MD5 {}: actual {}, expected {}",
            golden.md5,
            matched.ar,
            golden.ar
        );
        assert!(
            (matched.cs - golden.cs).abs() < 1e-4,
            "CS mismatch for MD5 {}: actual {}, expected {}",
            golden.md5,
            matched.cs,
            golden.cs
        );
        assert!(
            (matched.hp - golden.hp).abs() < 1e-4,
            "HP mismatch for MD5 {}: actual {}, expected {}",
            golden.md5,
            matched.hp,
            golden.hp
        );
        assert!(
            (matched.od - golden.od).abs() < 1e-4,
            "OD mismatch for MD5 {}: actual {}, expected {}",
            golden.md5,
            matched.od,
            golden.od
        );

        assert!(
            (matched.bpm_stats.min_bpm - golden.bpm_min).abs() < 1e-4,
            "BPM min mismatch for MD5 {}: actual {}, expected {}",
            golden.md5,
            matched.bpm_stats.min_bpm,
            golden.bpm_min
        );
        assert!(
            (matched.bpm_stats.max_bpm - golden.bpm_max).abs() < 1e-4,
            "BPM max mismatch for MD5 {}: actual {}, expected {}",
            golden.md5,
            matched.bpm_stats.max_bpm,
            golden.bpm_max
        );
        assert!(
            (matched.bpm_stats.main_bpm - golden.bpm_main).abs() < 1e-4,
            "BPM main mismatch for MD5 {}: actual {}, expected {}",
            golden.md5,
            matched.bpm_stats.main_bpm,
            golden.bpm_main
        );

        assert_eq!(
            matched.total_time_ms, golden.total_time_ms,
            "total_time_ms mismatch for MD5 {}",
            golden.md5
        );
        assert_eq!(
            matched.drain_time_sec, golden.drain_time_sec,
            "drain_time_sec mismatch for MD5 {}",
            golden.md5
        );

        assert!(
            (matched.star_rating - golden.star_rating).abs() < 1e-4,
            "star_rating mismatch for MD5 {}: actual {}, expected {}",
            golden.md5,
            matched.star_rating,
            golden.star_rating
        );
    }
}
