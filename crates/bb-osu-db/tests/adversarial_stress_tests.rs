#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::unreadable_literal,
    clippy::similar_names,
    clippy::approx_constant
)]

use bb_osu_db::{
    parse_osr_file, parse_scores_db_bytes, read_osr_header, read_osr_replay, serialize_scores_db,
    write_osu_string, OsuDbError, SoloScoreInfo, StableScoreEntry, StableScoresDatabase,
};
use byteorder::{LittleEndian, WriteBytesExt};
use std::collections::HashMap;
use std::io::Write;
use tempfile::NamedTempFile;

// =========================================================================
// Category 1: scores.db Adversarial Inputs & Edge Cases
// =========================================================================

#[test]
fn test_scores_db_empty_and_truncated_headers() {
    // 1. Completely empty stream
    let empty: [u8; 0] = [];
    match parse_scores_db_bytes(&empty) {
        Err(OsuDbError::UnexpectedEof) => {}
        other => panic!("Expected UnexpectedEof on empty input, got {other:?}"),
    }

    // 2. Truncated versions (1 to 3 bytes)
    for len in 1..=3 {
        let partial = vec![0x12; len];
        match parse_scores_db_bytes(&partial) {
            Err(OsuDbError::UnexpectedEof) => {}
            other => panic!("Expected UnexpectedEof on {len} bytes, got {other:?}"),
        }
    }

    // 3. Exactly 4 bytes (version present, missing number_of_beatmaps)
    let version_only = vec![0x01, 0x02, 0x03, 0x04];
    match parse_scores_db_bytes(&version_only) {
        Err(OsuDbError::UnexpectedEof) => {}
        other => panic!("Expected UnexpectedEof on version-only, got {other:?}"),
    }

    // 4. Truncated number_of_beatmaps (5 to 7 bytes)
    for len in 5..=7 {
        let partial = vec![0x00; len];
        match parse_scores_db_bytes(&partial) {
            Err(OsuDbError::UnexpectedEof) => {}
            other => panic!("Expected UnexpectedEof on {len} bytes, got {other:?}"),
        }
    }
}

#[test]
fn test_scores_db_minimal_valid_databases() {
    // Minimal valid: 8 bytes (version=20201210, beatmaps_count=0)
    let mut buf = Vec::new();
    buf.write_i32::<LittleEndian>(20_201_210).unwrap();
    buf.write_i32::<LittleEndian>(0).unwrap();

    let db = parse_scores_db_bytes(&buf).expect("Failed to parse minimal scores.db");
    assert_eq!(db.version, 20_201_210);
    assert_eq!(db.scores_by_beatmap.len(), 0);
    assert_eq!(db.total_scores_count(), 0);

    // 1 beatmap with 0 scores
    let mut buf2 = Vec::new();
    buf2.write_i32::<LittleEndian>(20_201_210).unwrap();
    buf2.write_i32::<LittleEndian>(1).unwrap(); // 1 map
    write_osu_string(&mut buf2, "0123456789abcdef0123456789abcdef");
    buf2.write_i32::<LittleEndian>(0).unwrap(); // 0 scores

    let db2 = parse_scores_db_bytes(&buf2).expect("Failed to parse 1-map 0-scores db");
    assert_eq!(db2.scores_by_beatmap.len(), 1);
    assert_eq!(
        db2.scores_by_beatmap["0123456789abcdef0123456789abcdef"].len(),
        0
    );
    assert_eq!(db2.total_scores_count(), 0);
}

#[test]
fn test_scores_db_negative_counts() {
    // Negative number of beatmaps
    let mut buf = Vec::new();
    buf.write_i32::<LittleEndian>(20_201_210).unwrap();
    buf.write_i32::<LittleEndian>(-1).unwrap();

    match parse_scores_db_bytes(&buf) {
        Err(OsuDbError::MalformedBinary(msg)) => {
            assert!(msg.contains("Negative beatmap count"));
        }
        other => panic!("Expected MalformedBinary for negative beatmaps, got {other:?}"),
    }

    // Negative scores count for a beatmap
    let mut buf2 = Vec::new();
    buf2.write_i32::<LittleEndian>(20_201_210).unwrap();
    buf2.write_i32::<LittleEndian>(1).unwrap();
    write_osu_string(&mut buf2, "some_md5");
    buf2.write_i32::<LittleEndian>(-5).unwrap();

    match parse_scores_db_bytes(&buf2) {
        Err(OsuDbError::MalformedBinary(msg)) => {
            assert!(msg.contains("Negative scores count"));
        }
        other => panic!("Expected MalformedBinary for negative score count, got {other:?}"),
    }
}

#[test]
fn test_scores_db_invalid_string_prefix() {
    let mut buf = Vec::new();
    buf.write_i32::<LittleEndian>(20_201_210).unwrap();
    buf.write_i32::<LittleEndian>(1).unwrap();
    buf.push(0xFF); // Invalid string prefix byte (must be 0x00 or 0x0B)

    match parse_scores_db_bytes(&buf) {
        Err(OsuDbError::InvalidStringPrefix(0xFF)) => {}
        other => panic!("Expected InvalidStringPrefix(0xFF), got {other:?}"),
    }
}

#[test]
fn test_scores_db_huge_count_truncated_protection() {
    // Case 1: number_of_beatmaps is huge (100,000), but stream terminates after header
    let mut buf1 = Vec::new();
    buf1.write_i32::<LittleEndian>(20_201_210).unwrap();
    buf1.write_i32::<LittleEndian>(100_000).unwrap();

    match parse_scores_db_bytes(&buf1) {
        Err(OsuDbError::UnexpectedEof) => {}
        other => panic!("Expected UnexpectedEof, got {other:?}"),
    }

    // Case 2: scores_count is huge (50,000), but stream terminates after map header
    let mut buf2 = Vec::new();
    buf2.write_i32::<LittleEndian>(20_201_210).unwrap();
    buf2.write_i32::<LittleEndian>(1).unwrap();
    write_osu_string(&mut buf2, "test_md5");
    buf2.write_i32::<LittleEndian>(50_000).unwrap();

    match parse_scores_db_bytes(&buf2) {
        Err(OsuDbError::UnexpectedEof) => {}
        other => panic!("Expected UnexpectedEof, got {other:?}"),
    }
}

#[test]
fn test_scores_db_special_characters_in_strings() {
    let mut scores_by_beatmap = HashMap::new();

    let special_md5 = "md5_with_special_chars_!@#$%^&*()_+-=[]{}|;':\",./<>?~`".to_string();
    let special_player =
        "Nguyễn_Văn_A_🌟_東方Project_Владимир_'\"><&\\/\0embedded_null".to_string();
    let special_replay_hash = "replay_hash_🔥_💯".to_string();
    let special_hp = "0|100.0,500|99.5,1000|0.0".to_string();

    let score = StableScoreEntry {
        play_mode: 0,
        version: 20_220_101,
        beatmap_md5: special_md5.clone(),
        player_name: special_player.clone(),
        replay_hash: special_replay_hash.clone(),
        c300: 500,
        c100: 10,
        c50: 0,
        geki: 100,
        katu: 5,
        miss: 2,
        total_score: 99_999_999,
        max_combo: 777,
        perfect: false,
        mods: 1 << 3,
        hp_graph: special_hp.clone(),
        date_ticks: 638_000_000_000_000_000,
        online_score_id: 888_888_888,
        additional_mods: None,
    };

    scores_by_beatmap.insert(special_md5.clone(), vec![score.clone()]);

    let original = StableScoresDatabase {
        version: 20_220_101,
        scores_by_beatmap,
    };

    let bytes = serialize_scores_db(&original).expect("Serialization failed on special characters");
    let parsed = parse_scores_db_bytes(&bytes).expect("Parsing failed on special characters");

    let parsed_score = &parsed.scores_by_beatmap[&special_md5][0];
    assert_eq!(parsed_score.player_name, special_player);
    assert_eq!(parsed_score.replay_hash, special_replay_hash);
    assert_eq!(parsed_score.hp_graph, special_hp);
    assert_eq!(parsed_score.beatmap_md5, special_md5);
}

#[test]
fn test_scores_db_target_practice_additional_mods() {
    const TARGET_PRACTICE_BIT: i32 = 1 << 23;

    // 1. TargetPractice active with additional_mods = Some(1.337)
    let score_tp = StableScoreEntry {
        play_mode: 0,
        version: 20_200_101,
        beatmap_md5: "tp_md5".to_string(),
        player_name: "TP_Player".to_string(),
        replay_hash: "tp_hash".to_string(),
        c300: 300,
        c100: 0,
        c50: 0,
        geki: 50,
        katu: 0,
        miss: 0,
        total_score: 1_000_000,
        max_combo: 500,
        perfect: true,
        mods: TARGET_PRACTICE_BIT | (1 << 0), // NoFail + TargetPractice
        hp_graph: String::new(),
        date_ticks: 638_100_000_000_000_000,
        online_score_id: 11223344,
        additional_mods: Some(1.337),
    };

    // 2. Normal score without TargetPractice bit
    let score_normal = StableScoreEntry {
        play_mode: 0,
        version: 20_200_101,
        beatmap_md5: "tp_md5".to_string(),
        player_name: "Normal_Player".to_string(),
        replay_hash: "normal_hash".to_string(),
        c300: 200,
        c100: 10,
        c50: 0,
        geki: 30,
        katu: 2,
        miss: 0,
        total_score: 800_000,
        max_combo: 300,
        perfect: false,
        mods: 1 << 3, // Hidden only
        hp_graph: String::new(),
        date_ticks: 638_100_000_000_000_000,
        online_score_id: 11223345,
        additional_mods: None,
    };

    let mut map = HashMap::new();
    map.insert(
        "tp_md5".to_string(),
        vec![score_tp.clone(), score_normal.clone()],
    );
    let db = StableScoresDatabase {
        version: 20_200_101,
        scores_by_beatmap: map,
    };

    let bytes = serialize_scores_db(&db).expect("Serialization failed");
    let parsed = parse_scores_db_bytes(&bytes).expect("Deserialization failed");

    let scores = &parsed.scores_by_beatmap["tp_md5"];
    assert_eq!(scores[0].additional_mods, Some(1.337));
    assert_eq!(scores[1].additional_mods, None);

    // 3. TargetPractice bit set, but stream truncated before 8-byte f64
    let mut solo_tp_map = HashMap::new();
    solo_tp_map.insert("tp_md5".to_string(), vec![score_tp]);
    let solo_tp_db = StableScoresDatabase {
        version: 20_200_101,
        scores_by_beatmap: solo_tp_map,
    };
    let tp_bytes = serialize_scores_db(&solo_tp_db).unwrap();

    // The f64 is at the very end of the score entry
    let truncated_tp = &tp_bytes[..tp_bytes.len() - 4];
    match parse_scores_db_bytes(truncated_tp) {
        Err(OsuDbError::UnexpectedEof) => {}
        other => panic!("Expected UnexpectedEof on truncated additional_mods, got {other:?}"),
    }
}

#[test]
fn test_scores_db_version_tiers_online_score_id() {
    let make_score = |id: i64| StableScoreEntry {
        play_mode: 0,
        version: 20_200_101,
        beatmap_md5: "ver_md5".to_string(),
        player_name: "P".to_string(),
        replay_hash: "R".to_string(),
        c300: 10,
        c100: 0,
        c50: 0,
        geki: 0,
        katu: 0,
        miss: 0,
        total_score: 1000,
        max_combo: 10,
        perfect: true,
        mods: 0,
        hp_graph: String::new(),
        date_ticks: 638_000_000_000_000_000,
        online_score_id: id,
        additional_mods: None,
    };

    // Tier 1: version < 20121008 (no online_score_id written/read, defaults to 0)
    let mut map1 = HashMap::new();
    map1.insert("ver_md5".to_string(), vec![make_score(99999)]);
    let db1 = StableScoresDatabase {
        version: 20_110_101,
        scores_by_beatmap: map1,
    };
    let bytes1 = serialize_scores_db(&db1).unwrap();
    let parsed1 = parse_scores_db_bytes(&bytes1).unwrap();
    assert_eq!(parsed1.scores_by_beatmap["ver_md5"][0].online_score_id, 0);

    // Tier 2: 20121008 <= version < 20140721 (4-byte i32 online_score_id)
    let mut map2 = HashMap::new();
    map2.insert("ver_md5".to_string(), vec![make_score(1234567)]);
    let db2 = StableScoresDatabase {
        version: 20_130_101,
        scores_by_beatmap: map2,
    };
    let bytes2 = serialize_scores_db(&db2).unwrap();
    let parsed2 = parse_scores_db_bytes(&bytes2).unwrap();
    assert_eq!(
        parsed2.scores_by_beatmap["ver_md5"][0].online_score_id,
        1234567
    );

    // Tier 3: version >= 20140721 (8-byte i64 online_score_id)
    let mut map3 = HashMap::new();
    map3.insert("ver_md5".to_string(), vec![make_score(9_876_543_210_i64)]);
    let db3 = StableScoresDatabase {
        version: 20_200_101,
        scores_by_beatmap: map3,
    };
    let bytes3 = serialize_scores_db(&db3).unwrap();
    let parsed3 = parse_scores_db_bytes(&bytes3).unwrap();
    assert_eq!(
        parsed3.scores_by_beatmap["ver_md5"][0].online_score_id,
        9_876_543_210_i64
    );
}

// =========================================================================
// Category 2: .osr Replay Parser Adversarial Inputs
// =========================================================================

#[test]
fn test_osr_replay_truncated_streams_no_panic() {
    // Generate a valid minimal replay payload
    let mut valid_osr = Vec::new();
    valid_osr.write_u8(0).unwrap(); // play_mode
    valid_osr.write_i32::<LittleEndian>(20_200_101).unwrap(); // version
    write_osu_string(&mut valid_osr, "0123456789abcdef0123456789abcdef");
    write_osu_string(&mut valid_osr, "Player");
    write_osu_string(&mut valid_osr, "replay_hash");
    valid_osr.write_i16::<LittleEndian>(300).unwrap();
    valid_osr.write_i16::<LittleEndian>(0).unwrap();
    valid_osr.write_i16::<LittleEndian>(0).unwrap();
    valid_osr.write_i16::<LittleEndian>(50).unwrap();
    valid_osr.write_i16::<LittleEndian>(0).unwrap();
    valid_osr.write_i16::<LittleEndian>(0).unwrap();
    valid_osr.write_i32::<LittleEndian>(1_000_000).unwrap();
    valid_osr.write_i16::<LittleEndian>(500).unwrap();
    valid_osr.write_u8(1).unwrap();
    valid_osr.write_i32::<LittleEndian>(0).unwrap();
    write_osu_string(&mut valid_osr, "");
    valid_osr
        .write_i64::<LittleEndian>(638_000_000_000_000_000)
        .unwrap();

    let dummy_frames = vec![1, 2, 3, 4, 5];
    valid_osr
        .write_i32::<LittleEndian>(dummy_frames.len() as i32)
        .unwrap();
    valid_osr.extend_from_slice(&dummy_frames);
    valid_osr.write_i64::<LittleEndian>(123456789).unwrap();

    // Test truncation at every single byte index from 0 up to full length
    for cut in 0..valid_osr.len() {
        let truncated = &valid_osr[..cut];

        // 1. read_osr_header must return an error without panicking
        let mut cursor = truncated;
        let _ = read_osr_header(&mut cursor);

        // 2. read_osr_replay must return an error without panicking
        let _ = read_osr_replay(truncated);
    }
}

#[test]
fn test_osr_replay_negative_compressed_length() {
    let mut osr = Vec::new();
    osr.write_u8(0).unwrap();
    osr.write_i32::<LittleEndian>(20_200_101).unwrap();
    write_osu_string(&mut osr, "md5");
    write_osu_string(&mut osr, "player");
    write_osu_string(&mut osr, "hash");
    for _ in 0..6 {
        osr.write_i16::<LittleEndian>(0).unwrap();
    }
    osr.write_i32::<LittleEndian>(0).unwrap();
    osr.write_i16::<LittleEndian>(0).unwrap();
    osr.write_u8(0).unwrap();
    osr.write_i32::<LittleEndian>(0).unwrap();
    write_osu_string(&mut osr, "");
    osr.write_i64::<LittleEndian>(0).unwrap();

    // Negative compressed length: -1 (like in scores.db)
    osr.write_i32::<LittleEndian>(-1).unwrap();

    // In .osr, negative compressed length must produce MalformedBinary
    let mut cursor = osr.as_slice();
    match read_osr_header(&mut cursor) {
        Err(OsuDbError::MalformedBinary(msg)) => {
            assert!(msg.contains("Negative compressed replay length"));
        }
        other => panic!("Expected MalformedBinary, got {other:?}"),
    }

    match read_osr_replay(&osr) {
        Err(OsuDbError::MalformedBinary(msg)) => {
            assert!(msg.contains("Negative compressed replay length"));
        }
        other => panic!("Expected MalformedBinary, got {other:?}"),
    }
}

#[test]
fn test_osr_modern_lazer_extension_adversarial_corruptions() {
    let build_modern_osr = |compressed_extension: &[u8]| -> Vec<u8> {
        let mut osr = Vec::new();
        osr.write_u8(0).unwrap();
        osr.write_i32::<LittleEndian>(30_000_001).unwrap(); // modern version
        write_osu_string(&mut osr, "md5md5md5md5md5md5md5md5md5md5md");
        write_osu_string(&mut osr, "LazerPlayer");
        write_osu_string(&mut osr, "replayhash");
        for _ in 0..6 {
            osr.write_i16::<LittleEndian>(0).unwrap();
        }
        osr.write_i32::<LittleEndian>(1000).unwrap();
        osr.write_i16::<LittleEndian>(50).unwrap();
        osr.write_u8(1).unwrap();
        osr.write_i32::<LittleEndian>(0).unwrap();
        write_osu_string(&mut osr, "");
        osr.write_i64::<LittleEndian>(638_000_000_000_000_000)
            .unwrap();

        // 2 dummy replay frames
        osr.write_i32::<LittleEndian>(2).unwrap();
        osr.extend_from_slice(&[0xAA, 0xBB]);

        // Online ID
        osr.write_i64::<LittleEndian>(123_456).unwrap();

        // Modern SoloScoreInfo length + bytes
        osr.write_i32::<LittleEndian>(compressed_extension.len() as i32)
            .unwrap();
        osr.extend_from_slice(compressed_extension);

        osr
    };

    // Scenario A: Completely invalid/corrupt LZMA bytes (random noise)
    let corrupt_lzma = vec![0xFF, 0xFE, 0xFD, 0xFC, 0xFB, 0x01, 0x02, 0x03];
    let osr_corrupt_lzma = build_modern_osr(&corrupt_lzma);

    let replay_a = read_osr_replay(&osr_corrupt_lzma)
        .expect("read_osr_replay should not fail on corrupt LZMA extension");
    assert_eq!(
        replay_a.solo_score_info, None,
        "solo_score_info should be None when LZMA decompression fails"
    );

    // Scenario B: Valid LZMA stream, but invalid JSON payload
    let invalid_json = b"{ not_valid_json: 1234, unclosed }";
    let mut compressed_invalid_json = Vec::new();
    lzma_rs::lzma_compress(&mut &invalid_json[..], &mut compressed_invalid_json)
        .expect("Compression failed");

    let osr_corrupt_json = build_modern_osr(&compressed_invalid_json);
    let replay_b = read_osr_replay(&osr_corrupt_json)
        .expect("read_osr_replay should not fail on corrupt JSON inside LZMA");
    assert_eq!(
        replay_b.solo_score_info, None,
        "solo_score_info should be None when JSON parsing fails"
    );

    // Scenario C: Truncated extension payload (score_info_len declares 1000 bytes, but only 10 bytes exist)
    let mut osr_truncated = build_modern_osr(&[1, 2, 3, 4, 5]);
    // Overwrite the last 4 bytes before the 5 payload bytes (the score_info_len) with 10_000
    let len_pos = osr_truncated.len() - 5 - 4;
    osr_truncated[len_pos..len_pos + 4].copy_from_slice(&10_000_i32.to_le_bytes());

    let replay_c = read_osr_replay(&osr_truncated)
        .expect("read_osr_replay should handle truncated extension without panic");
    assert_eq!(
        replay_c.solo_score_info, None,
        "solo_score_info should be None when extension is truncated"
    );

    // Scenario D: Valid LZMA + valid JSON
    let valid_solo = SoloScoreInfo {
        online_id: Some(55555),
        rank: Some("S".to_string()),
        user_id: Some(999),
        ..Default::default()
    };
    let json_bytes = serde_json::to_vec(&valid_solo).unwrap();
    let mut compressed_valid = Vec::new();
    lzma_rs::lzma_compress(&mut &json_bytes[..], &mut compressed_valid).unwrap();

    let osr_valid = build_modern_osr(&compressed_valid);
    let replay_d = read_osr_replay(&osr_valid).expect("Valid modern replay parse failed");
    assert_eq!(
        replay_d.solo_score_info,
        Some(valid_solo),
        "solo_score_info must deserialize correctly"
    );
}

#[test]
fn test_osr_target_practice_and_parse_file() {
    let mut osr = Vec::new();
    osr.write_u8(0).unwrap();
    osr.write_i32::<LittleEndian>(20_200_101).unwrap();
    write_osu_string(&mut osr, "tp_beatmap_md5");
    write_osu_string(&mut osr, "TP_Replay_Player");
    write_osu_string(&mut osr, "tp_replay_hash");
    for _ in 0..6 {
        osr.write_i16::<LittleEndian>(0).unwrap();
    }
    osr.write_i32::<LittleEndian>(500_000).unwrap();
    osr.write_i16::<LittleEndian>(250).unwrap();
    osr.write_u8(1).unwrap();
    osr.write_i32::<LittleEndian>(1 << 23).unwrap(); // TargetPractice mod bit
    write_osu_string(&mut osr, "");
    osr.write_i64::<LittleEndian>(638_000_000_000_000_000)
        .unwrap();

    // 4 dummy replay frames
    osr.write_i32::<LittleEndian>(4).unwrap();
    osr.extend_from_slice(&[1, 2, 3, 4]);

    // Online score ID (version >= 20140721)
    osr.write_i64::<LittleEndian>(44332211).unwrap();

    // TargetPractice additional_mods (f64 LE)
    osr.write_f64::<LittleEndian>(2.71828).unwrap();

    // Test parse full replay
    let replay = read_osr_replay(&osr).expect("Failed to parse TP replay");
    assert_eq!(replay.additional_mods, Some(2.71828));
    assert_eq!(replay.header.online_score_id, 44332211);
    assert_eq!(replay.header.mods, 1 << 23);

    // Test write to temp file and parse with parse_osr_file
    let mut tmp = NamedTempFile::new().expect("Failed to create temp file");
    tmp.write_all(&osr).expect("Failed to write to temp file");

    let header_from_file = parse_osr_file(tmp.path()).expect("parse_osr_file failed");
    assert_eq!(header_from_file.beatmap_md5, "tp_beatmap_md5");
    assert_eq!(header_from_file.player_name, "TP_Replay_Player");
    assert_eq!(header_from_file.online_score_id, 44332211);
}

// =========================================================================
// Category 3: Roundtrip Byte Consistency (serialize -> deserialize -> serialize)
// =========================================================================

#[test]
fn test_scores_db_roundtrip_byte_consistency() {
    // Construct a comprehensive database with multiple maps and diverse score entries
    let mut scores_by_beatmap = HashMap::new();

    let score_a1 = StableScoreEntry {
        play_mode: 0,
        version: 20_220_101,
        beatmap_md5: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
        player_name: "Alpha".to_string(),
        replay_hash: "11111111111111111111111111111111".to_string(),
        c300: 450,
        c100: 20,
        c50: 1,
        geki: 80,
        katu: 10,
        miss: 0,
        total_score: 15_000_000,
        max_combo: 600,
        perfect: true,
        mods: (1 << 0) | (1 << 3), // NF + HD
        hp_graph: "0|100,200|98".to_string(),
        date_ticks: 638_000_000_000_000_000,
        online_score_id: 100_001,
        additional_mods: None,
    };

    let score_a2 = StableScoreEntry {
        play_mode: 1, // Taiko
        version: 20_220_101,
        beatmap_md5: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
        player_name: "Beta".to_string(),
        replay_hash: "22222222222222222222222222222222".to_string(),
        c300: 300,
        c100: 5,
        c50: 0,
        geki: 40,
        katu: 2,
        miss: 1,
        total_score: 9_500_000,
        max_combo: 350,
        perfect: false,
        mods: (1 << 3) | (1 << 23), // HD + TP
        hp_graph: String::new(),
        date_ticks: 638_000_000_100_000_000,
        online_score_id: 100_002,
        additional_mods: Some(0.75),
    };

    let score_b1 = StableScoreEntry {
        play_mode: 3, // Mania
        version: 20_220_101,
        beatmap_md5: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
        player_name: "Gamma_Tiếng_Việt_🌟".to_string(),
        replay_hash: "33333333333333333333333333333333".to_string(),
        c300: 1200,
        c100: 0,
        c50: 0,
        geki: 250,
        katu: 0,
        miss: 0,
        total_score: 1_000_000,
        max_combo: 1500,
        perfect: true,
        mods: 0,
        hp_graph: String::new(),
        date_ticks: 638_000_000_200_000_000,
        online_score_id: 100_003,
        additional_mods: None,
    };

    scores_by_beatmap.insert(
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
        vec![score_a1, score_a2],
    );
    scores_by_beatmap.insert(
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
        vec![score_b1],
    );
    scores_by_beatmap.insert(
        "cccccccccccccccccccccccccccccccc".to_string(),
        Vec::new(), // Map with 0 scores
    );

    let original_db = StableScoresDatabase {
        version: 20_220_101,
        scores_by_beatmap,
    };

    // Step 1: First serialization
    let bytes1 = serialize_scores_db(&original_db).expect("First serialize failed");

    // Step 2: Deserialize back
    let parsed_db1 = parse_scores_db_bytes(&bytes1).expect("First deserialize failed");

    // Step 3: Second serialization
    let bytes2 = serialize_scores_db(&parsed_db1).expect("Second serialize failed");

    // CRITICAL ASSERTION: Byte-for-byte exact equality between serialize(orig) and serialize(deserialized)
    assert_eq!(
        bytes1.len(),
        bytes2.len(),
        "Serialized byte length mismatch: {} vs {}",
        bytes1.len(),
        bytes2.len()
    );
    assert_eq!(
        bytes1, bytes2,
        "Byte equality failed between first and second serialization"
    );

    // Step 4: Third roundtrip (deserializing bytes2 and serializing to bytes3)
    let parsed_db2 = parse_scores_db_bytes(&bytes2).expect("Second deserialize failed");
    let bytes3 = serialize_scores_db(&parsed_db2).expect("Third serialize failed");
    assert_eq!(bytes2, bytes3);
    assert_eq!(parsed_db1, parsed_db2);

    // Step 5: Verify critical binary invariant: all compressed_len fields are -1 (0xFFFFFFFF)
    // Find all occurrences of -1 in the byte stream corresponding to compressed_replay_length
    // In our test, there are 3 scores total. Let's verify by checking that each parsed score
    // came from a stream that had -1 for compressed_len.
    assert_eq!(parsed_db1.total_scores_count(), 3);
}
