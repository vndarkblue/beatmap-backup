#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap
)]

use bb_osu_db::{
    parse_osr_file, read_osr_header, read_osr_replay, write_osu_string, SoloScoreInfo,
};
use byteorder::{LittleEndian, WriteBytesExt};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

#[test]
fn test_golden_osr_replays() {
    let replay_dir = Path::new(r"D:\coding\osu resources\osu\osu.Game.Tests\Resources\Replays");
    if !replay_dir.exists() {
        println!("Golden replay directory does not exist, skipping golden replay test");
        return;
    }

    let replay_files = [
        "mania-replay.osr",
        "taiko-replay.osr",
        "taiko-replay-with-legacy-online-id.osr",
        "taiko-replay-with-new-online-id.osr",
    ];

    for file_name in replay_files {
        let path = replay_dir.join(file_name);
        assert!(path.exists(), "Replay fixture missing: {}", path.display());

        let bytes = fs::read(&path).expect("Failed to read replay file");

        // 1. Benchmark read_osr_header (< 1ms target)
        let start = Instant::now();
        let mut cursor = bytes.as_slice();
        let header = read_osr_header(&mut cursor).expect("Failed to parse osr header");
        let elapsed = start.elapsed();
        println!(
            "Header parse for {} took {:?}: mode={}, player={}, md5={}, online_id={}",
            file_name,
            elapsed,
            header.play_mode,
            header.player_name,
            header.beatmap_md5,
            header.online_score_id
        );
        assert!(
            elapsed.as_millis() < 50,
            "Header parsing took too long: {:?}",
            elapsed
        );
        assert_eq!(header.beatmap_md5.len(), 32);

        // 2. Full replay parse
        let replay = read_osr_replay(&bytes).expect("Failed to parse full osr replay");
        assert_eq!(replay.header.beatmap_md5, header.beatmap_md5);
        assert!(
            !replay.raw_replay_data.is_empty(),
            "Replay data should not be empty"
        );

        // 3. Test parse_osr_file convenience method
        let from_file = parse_osr_file(&path).expect("parse_osr_file failed");
        assert_eq!(from_file.beatmap_md5, header.beatmap_md5);

        if file_name == "taiko-replay-with-legacy-online-id.osr" {
            assert_eq!(
                replay.header.online_score_id, 255,
                "Expected legacy online score ID 255"
            );
        } else if file_name == "taiko-replay-with-new-online-id.osr" {
            assert_eq!(
                replay.header.online_score_id, -1,
                "Expected legacy online ID -1 for new online ID format"
            );
            let solo = replay
                .solo_score_info
                .as_ref()
                .expect("Expected SoloScoreInfo on taiko-replay-with-new-online-id.osr");
            assert_eq!(solo.online_id, Some(258));
        }
    }
}

#[test]
fn test_modern_lazer_replay_extension_decompression() {
    let solo_score = SoloScoreInfo {
        online_id: Some(999_888_777),
        rank: Some("SH".to_string()),
        user_id: Some(12345),
        total_score_without_mods: Some(1_000_000),
        client_version: Some("2024.1028.0".to_string()),
        statistics: Some(HashMap::from([("Great".to_string(), 500)])),
        ..Default::default()
    };

    let json_bytes = serde_json::to_vec(&solo_score).expect("JSON serialization failed");
    let mut compressed_json = Vec::new();
    lzma_rs::lzma_compress(&mut &json_bytes[..], &mut compressed_json)
        .expect("LZMA compression failed");

    // Build raw synthetic .osr with version = 30000001
    let mut osr_bytes = Vec::new();
    osr_bytes.write_u8(0).unwrap(); // play_mode
    osr_bytes.write_i32::<LittleEndian>(30_000_001).unwrap(); // version
    write_osu_string(&mut osr_bytes, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"); // md5
    write_osu_string(&mut osr_bytes, "LazerPlayer"); // player
    write_osu_string(&mut osr_bytes, "replay_hash"); // replay_hash
    osr_bytes.write_i16::<LittleEndian>(300).unwrap(); // c300
    osr_bytes.write_i16::<LittleEndian>(0).unwrap(); // c100
    osr_bytes.write_i16::<LittleEndian>(0).unwrap(); // c50
    osr_bytes.write_i16::<LittleEndian>(50).unwrap(); // geki
    osr_bytes.write_i16::<LittleEndian>(0).unwrap(); // katu
    osr_bytes.write_i16::<LittleEndian>(0).unwrap(); // miss
    osr_bytes.write_i32::<LittleEndian>(1_000_000).unwrap(); // total_score
    osr_bytes.write_i16::<LittleEndian>(500).unwrap(); // max_combo
    osr_bytes.write_u8(1).unwrap(); // perfect
    osr_bytes.write_i32::<LittleEndian>(0).unwrap(); // mods
    write_osu_string(&mut osr_bytes, ""); // hp_graph
    osr_bytes
        .write_i64::<LittleEndian>(638_000_000_000_000_000)
        .unwrap(); // date_ticks

    // LZMA replay data (dummy 4 bytes)
    let dummy_replay = vec![1, 2, 3, 4];
    osr_bytes
        .write_i32::<LittleEndian>(dummy_replay.len() as i32)
        .unwrap();
    osr_bytes.extend_from_slice(&dummy_replay);

    // Online score id (version >= 20140721)
    osr_bytes.write_i64::<LittleEndian>(999_888_777).unwrap();

    // SoloScoreInfo length + compressed bytes
    osr_bytes
        .write_i32::<LittleEndian>(compressed_json.len() as i32)
        .unwrap();
    osr_bytes.extend_from_slice(&compressed_json);

    // Parse with read_osr_replay
    let parsed_replay = read_osr_replay(&osr_bytes).expect("Failed to parse modern replay");
    assert_eq!(parsed_replay.header.version, 30_000_001);
    assert_eq!(parsed_replay.raw_replay_data, dummy_replay);

    let info = parsed_replay
        .solo_score_info
        .expect("SoloScoreInfo should be present");
    assert_eq!(info.online_id, Some(999_888_777));
    assert_eq!(info.rank, Some("SH".to_string()));
    assert_eq!(info.user_id, Some(12345));
    assert_eq!(info.client_version, Some("2024.1028.0".to_string()));
}

#[test]
fn test_decompression_bomb_2mb_limit_protection() {
    // Generate a repetitive 3MB buffer (compression bomb candidate)
    let huge_payload = vec![b'x'; 3 * 1024 * 1024];
    let mut compressed_bomb = Vec::new();
    lzma_rs::lzma_compress(&mut &huge_payload[..], &mut compressed_bomb)
        .expect("LZMA compression of repetitive payload failed");

    // Build synthetic .osr with version = 30000001
    let mut osr_bytes = Vec::new();
    osr_bytes.write_u8(0).unwrap(); // play_mode
    osr_bytes.write_i32::<LittleEndian>(30_000_001).unwrap(); // version
    write_osu_string(&mut osr_bytes, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    write_osu_string(&mut osr_bytes, "Player");
    write_osu_string(&mut osr_bytes, "hash");
    for _ in 0..6 {
        osr_bytes.write_i16::<LittleEndian>(0).unwrap();
    }
    osr_bytes.write_i32::<LittleEndian>(100).unwrap();
    osr_bytes.write_i16::<LittleEndian>(10).unwrap();
    osr_bytes.write_u8(1).unwrap();
    osr_bytes.write_i32::<LittleEndian>(0).unwrap();
    write_osu_string(&mut osr_bytes, "");
    osr_bytes.write_i64::<LittleEndian>(0).unwrap();

    // Empty replay data
    osr_bytes.write_i32::<LittleEndian>(0).unwrap();
    osr_bytes.write_i64::<LittleEndian>(0).unwrap();

    // SoloScoreInfo with 3MB compressed bomb
    osr_bytes
        .write_i32::<LittleEndian>(compressed_bomb.len() as i32)
        .unwrap();
    osr_bytes.extend_from_slice(&compressed_bomb);

    // Parsing must succeed without crash or memory exhaustion, but solo_score_info is safely None
    let parsed_replay = read_osr_replay(&osr_bytes).expect("Replay parsing should not panic");
    assert!(
        parsed_replay.solo_score_info.is_none(),
        "Decompression bomb exceeding 2MB must be rejected safely"
    );
}
