#![allow(clippy::unwrap_used, clippy::expect_used)]
use bb_core::models::{backup::BbakScoreItem, beatmap::BeatmapRecord};
use bb_core::score_calc::*;
use bb_core::status::{is_locally_modified_lazer_int, is_locally_modified_stable_byte};
use serde_json::json;

#[test]
fn tc01_stable_accuracy_and_rank_across_all_4_modes_silver_mods_and_scorev2() {
    let cases = [
        (0, 90, 5, 5, 0, 0, 0, 0, 0.925, "A"),
        (1, 90, 10, 0, 0, 0, 0, 0, 0.95, "A"),
        (2, 99, 0, 0, 0, 1, 0, 0, 0.99, "S"),
        (3, 100, 0, 0, 0, 0, 0, 1 << 29, 300.0 / 305.0, "S"),
        (3, 0, 0, 0, 100, 0, 0, 1 << 29, 1.0, "X"),
        (3, 100, 0, 0, 0, 0, 0, 0, 1.0, "X"),
        (0, -1, 0, 0, 0, 0, 0, 0, 1.0, "X"),
    ];
    for (mode, a, b, c, d, e, f, mods, expected, rank) in cases {
        let acc = calculate_stable_accuracy(mode, a, b, c, d, e, f, mods);
        assert!((acc - expected).abs() < 1e-9, "{mode}: {acc}");
        assert_eq!(
            calculate_stable_rank(mode, acc, a, b, c, d, e, f, mods),
            rank
        );
    }
    for (mode, mods, expected) in [
        (0, 8, "XH"),
        (0, 1 << 10, "XH"),
        (0, 1 << 20, "X"),
        (3, 1 << 20, "XH"),
    ] {
        assert_eq!(
            calculate_stable_rank(mode, 1.0, 100, 0, 0, 0, 0, 0, mods),
            expected
        );
    }
}

#[test]
fn tc02_legacy_bbak_v3_and_beatmap_record_deserialize_with_safe_defaults_and_ticks_roundtrip() {
    let score: BbakScoreItem = serde_json::from_value(json!({
        "id":"s", "beatmapMd5":"abc", "beatmapOnlineId":1, "beatmapSetId":2,
        "rulesetId":0, "playerName":"p", "totalScore":100, "maxCombo":2,
        "accuracy":1.0, "rank":"X", "date":"2026-01-01", "mods":0,
        "replayHash":"", "isLazerScore":false
    }))
    .unwrap();
    let value = serde_json::to_value(score).unwrap();
    for key in [
        "c300",
        "c100",
        "c50",
        "geki",
        "katu",
        "miss",
        "dateTicks",
        "onlineScoreId",
    ] {
        assert_eq!(value[key], 0, "{key}");
    }
    let beatmap: BeatmapRecord = serde_json::from_value(json!({
        "md5":"abc","id":1,"beatmapsetId":2,"version":"Hard","mode":"osu",
        "stars":0,"ar":0,"cs":0,"hp":0,"od":0,"bpm":0,"minBpm":0,"maxBpm":0,
        "totalLength":0,"hitLength":0,"circles":0,"sliders":0,"spinners":0,
        "osuFilename":"a.osu","status":"ranked","played":false,"lastPlayed":0,"dataSource":"osu_db"
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(beatmap).unwrap()["isLocallyModified"],
        false
    );
    let ticks = 638_712_864_000_000_000;
    assert_eq!(iso_date_to_ticks(&ticks_to_rfc3339(ticks)), ticks);
}

#[test]
fn tc03_locally_modified_flags_and_chot_chan_1_preserve_48bit_ids_across_sources() {
    for n in 0..=8 {
        assert_eq!(is_locally_modified_stable_byte(n), n == 1);
    }
    for n in -5..=4 {
        assert_eq!(is_locally_modified_lazer_int(n), n == -4);
    }
    let candidate = json!({
        "scoreId":"s","beatmapMd5":"abc","beatmapOnlineId":0,"beatmapSetId":0,
        "playerName":"p","localSetId":-4_000_000_000_i64,"pinReason":"locally_edited",
        "sourceClient":"stable","isLocallyModified":true
    });
    let parsed: bb_core::ReplayDependencyCandidate =
        serde_json::from_value(candidate.clone()).unwrap();
    let mut other = candidate;
    other["scoreId"] = json!("s2");
    other["beatmapMd5"] = json!("def");
    other["sourceClient"] = json!("lazer");
    other["localSetId"] = json!(-4_000_000_001_i64);
    let other: bb_core::ReplayDependencyCandidate = serde_json::from_value(other).unwrap();
    let plan = bb_core::plan_chot_chan_1(&[parsed, other]);
    assert_eq!(plan.sets_to_package_locally.len(), 2);
    assert!(plan
        .sets_to_package_locally
        .iter()
        .any(|s| s.set_id == -4_000_000_000));
    assert_eq!(plan.pinned_dependencies[0].beatmap_set_id, 0);
}
