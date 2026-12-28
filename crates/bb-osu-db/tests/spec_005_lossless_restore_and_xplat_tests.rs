#![allow(clippy::unwrap_used, clippy::expect_used)]
use bb_core::models::restore::RestoreExecutionOptions;
use bb_fs::scan_stable_replays;
use bb_osu_db::{
    compute_osu_md5, restore_stable_installation_with_guard, scores_db::read_stable_scores_db,
};
use serde_json::json;
use std::fs;
use tempfile::tempdir;

fn fixture() -> (tempfile::TempDir, String) {
    let dir = tempdir().unwrap();
    let map = b"osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Hard\nBeatmapID:123\nBeatmapSetID:456\n";
    let md5 = compute_osu_md5(map);
    let folder = dir.path().join("stable").join("Songs").join("456 Test");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("test.osu"), map).unwrap();
    fs::create_dir_all(dir.path().join("bundle")).unwrap();
    (dir, md5)
}

fn score(md5: &str, ticks: i64) -> serde_json::Value {
    json!({"id":format!("s{ticks}"),"beatmapMd5":md5,"beatmapOnlineId":123,"beatmapSetId":456,
    "rulesetId":0,"playerName":"p","totalScore":123_456,"maxCombo":123,"accuracy":0.98,
    "rank":"S","date":"2025-01-01T00:00:00Z","dateTicks":ticks,"mods":1<<23,
    "replayHash":"","isLazerScore":false,"c300":100,"c100":2,"c50":1,"geki":0,
    "katu":0,"miss":1,"perfect":false,"onlineScoreId":987,"additionalMods":0.5,
    "scoreVersion":20_240_101,"hpGraph":"graph"})
}

fn manifest(dir: &std::path::Path, scores: &[serde_json::Value]) {
    let m = json!({"formatVersion":3,"appVersion":"test","createdAt":"2025-01-01T00:00:00Z",
        "sourceClient":"stable","metadata":{"totalBeatmapsets":0,"totalBeatmaps":0,
        "totalCollections":0,"totalSkins":0,"totalScores":scores.len(),"totalReplays":0,
        "totalArchiveBytes":0,"outputPath":""},"sets":[],"collections":[],"skins":[],
        "scores":scores,"pinnedDependencies":[]});
    fs::write(
        dir.join("bundle").join("manifest.bbak"),
        serde_json::to_vec(&m).unwrap(),
    )
    .unwrap();
}

fn restore(dir: &std::path::Path) -> bb_core::models::restore::RestoreResult {
    let options = RestoreExecutionOptions {
        restore_scores: true,
        ..Default::default()
    };
    restore_stable_installation_with_guard(
        &dir.join("bundle"),
        &dir.join("stable"),
        &options,
        |_| Ok(()),
        |_, _, _| {},
    )
    .unwrap()
}

#[test]
fn tc08_restore_stable_preserves_lossless_scores_without_osr_and_handles_legacy_manifest() {
    let (dir, md5) = fixture();
    let mut legacy = score(&md5, 638_712_864_000_000_000);
    for key in [
        "c300",
        "c100",
        "c50",
        "geki",
        "katu",
        "miss",
        "perfect",
        "dateTicks",
        "onlineScoreId",
        "additionalMods",
        "scoreVersion",
        "hpGraph",
    ] {
        legacy.as_object_mut().unwrap().remove(key);
    }
    manifest(dir.path(), &[score(&md5, 638_712_864_000_000_001), legacy]);
    restore(dir.path());
    let db = read_stable_scores_db(dir.path().join("stable/scores.db"), false).unwrap();
    let entries = &db.scores_by_beatmap[&md5];
    let e = entries.iter().find(|e| e.c300 == 100).unwrap();
    assert_eq!((e.c100, e.c50, e.miss, e.online_score_id), (2, 1, 1, 987));
    assert_eq!(e.additional_mods, Some(0.5));
    assert_eq!(e.hp_graph, "graph");
    assert_eq!(e.version, 20_240_101);
    assert_eq!(e.date_ticks, 638_712_864_000_000_001);
    assert!(entries.iter().any(|e| e.date_ticks > 0 && e.c300 == 0));
}

#[test]
fn tc09_smart_merge_dedup_distinguishes_scores_without_replay_hash_by_date_ticks() {
    let (dir, md5) = fixture();
    let a = score(&md5, 638_712_864_000_000_000);
    manifest(dir.path(), std::slice::from_ref(&a));
    restore(dir.path());
    manifest(dir.path(), &[a, score(&md5, 638_712_864_000_000_001)]);
    let result = restore(dir.path());
    assert_eq!((result.scores_restored, result.scores_deduplicated), (1, 1));
}

#[test]
fn tc10_xplat_case_insensitive_data_r_replays_and_scores_db_in_scan_and_restore() {
    let dir = tempdir().unwrap();
    let stable = dir.path().join("stable");
    fs::create_dir_all(stable.join("dAtA/R")).unwrap();
    fs::create_dir_all(stable.join("rEpLaYs")).unwrap();
    fs::write(stable.join("dAtA/R/a.OSR"), b"a").unwrap();
    fs::write(stable.join("rEpLaYs/b.osr"), b"b").unwrap();
    #[cfg(unix)]
    {
        let outside = tempdir().unwrap();
        fs::write(outside.path().join("secret.osr"), b"secret").unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("secret.osr"),
            stable.join("rEpLaYs/link.osr"),
        )
        .unwrap();
    }
    let files = scan_stable_replays(&stable).unwrap();
    assert_eq!(files.len(), 2);

    let map = b"osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Hard\nBeatmapID:123\nBeatmapSetID:456\n";
    let md5 = compute_osu_md5(map);
    let songs_folder = stable.join("sOnGs/456 Test");
    fs::create_dir_all(&songs_folder).unwrap();
    fs::write(songs_folder.join("test.osu"), map).unwrap();
    let empty_scores = bb_osu_db::scores_db::StableScoresDatabase {
        version: 20_240_101,
        scores_by_beatmap: std::collections::HashMap::new(),
    };
    bb_osu_db::scores_db::write_stable_scores_db(stable.join("SCORES.DB"), &empty_scores, false)
        .unwrap();
    fs::create_dir_all(dir.path().join("bundle")).unwrap();
    manifest(dir.path(), &[score(&md5, 638_712_864_000_000_001)]);
    let result = restore(dir.path());
    assert_eq!(result.scores_restored, 1);
    let restored_db_path = bb_fs::resolve_case_insensitive_child(&stable, "scores.db").unwrap();
    let db = read_stable_scores_db(&restored_db_path, false).unwrap();
    assert_eq!(db.scores_by_beatmap[&md5].len(), 1);
}
