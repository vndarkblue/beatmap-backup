//! `[SYNTHETIC FIXTURE]` generator and verification tests for `.bbak` v2 JSON
//! and legacy pre-Spec-005 flat `.bbak` v3 bundles (omitting Spec-005 lossless score fields).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::assert_is_empty
)]

use bb_core::models::backup::{BbakCollectionItem, BbakDocumentV2, BbakSetItem, ClientSourceType};
use bb_core::models::restore::RestoreExecutionOptions;
use bb_core::status::BeatmapStatus;
use bb_osu_db::scores_db::read_stable_scores_db;
use bb_osu_db::{
    collect_bundle_beatmap_osz, compute_osu_md5, inspect_restore_bundle_logic, load_manifest,
    restore_stable_installation_with_guard, write_osu_string,
};
use byteorder::{LittleEndian, WriteBytesExt};
use serde_json::json;
use std::fs;
use std::io::Write;
use std::path::Path;
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn build_synthetic_bbak_v2_json() -> BbakDocumentV2 {
    BbakDocumentV2 {
        version: 2,
        exported_at: "2026-06-01T12:00:00Z".to_string(),
        total_sets: 2,
        total_collections: 1,
        sets: vec![
            BbakSetItem {
                id: 1001,
                artist: "xi".to_string(),
                title: "FREEDOM DiVE".to_string(),
                creator: "Nakagawa-Kanon".to_string(),
                status: BeatmapStatus::Ranked,
                beatmap_count: 1,
            },
            BbakSetItem {
                id: -200,
                artist: "Local".to_string(),
                title: "Practice".to_string(),
                creator: "Mapper".to_string(),
                status: BeatmapStatus::Unranked,
                beatmap_count: 1,
            },
        ],
        collections: vec![BbakCollectionItem {
            name: "Synthetic v2 Warmup".to_string(),
            source: None,
            md5_list: vec!["0123456789abcdef0123456789abcdef".to_string()],
        }],
    }
}

fn build_synthetic_osr_bytes(beatmap_md5: &str, replay_hash: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.write_u8(0).unwrap(); // play_mode = osu!
    bytes.write_i32::<LittleEndian>(20_240_101).unwrap();
    write_osu_string(&mut bytes, beatmap_md5);
    write_osu_string(&mut bytes, "LegacyPlayer");
    write_osu_string(&mut bytes, replay_hash);
    bytes.write_i16::<LittleEndian>(250).unwrap(); // c300
    bytes.write_i16::<LittleEndian>(12).unwrap(); // c100
    bytes.write_i16::<LittleEndian>(3).unwrap(); // c50
    bytes.write_i16::<LittleEndian>(50).unwrap(); // geki
    bytes.write_i16::<LittleEndian>(5).unwrap(); // katu
    bytes.write_i16::<LittleEndian>(2).unwrap(); // miss
    bytes.write_i32::<LittleEndian>(1_234_567).unwrap(); // total_score
    bytes.write_i16::<LittleEndian>(456).unwrap(); // max_combo
    bytes.write_u8(0).unwrap(); // perfect = false
    bytes.write_i32::<LittleEndian>(8).unwrap(); // mods = HD
    write_osu_string(&mut bytes, "0|1.0"); // hp_graph
    bytes
        .write_i64::<LittleEndian>(638_500_000_000_000_000)
        .unwrap(); // date_ticks
    bytes.write_i32::<LittleEndian>(0).unwrap(); // compressed_len = 0
    bytes.write_i64::<LittleEndian>(777_001).unwrap(); // online_score_id
    bytes
}

fn build_synthetic_legacy_v3_bundle(dir: &Path) -> String {
    let beatmaps_dir = dir.join("beatmaps");
    let skins_dir = dir.join("skins");
    let replays_dir = dir.join("replays");
    fs::create_dir_all(&beatmaps_dir).unwrap();
    fs::create_dir_all(&skins_dir).unwrap();
    fs::create_dir_all(&replays_dir).unwrap();

    // 1. Valid flat .osz containing a .osu file with deterministic MD5
    let osu_content = b"osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:FREEDOM DiVE\nArtist:xi\nCreator:Nakagawa-Kanon\nVersion:FOUR DIMENSIONS\nBeatmapID:100101\nBeatmapSetID:1001\n";
    let md5 = compute_osu_md5(osu_content);

    let osz_rel = "beatmaps/1001 xi - FREEDOM DiVE.osz";
    let osz_path = dir.join(osz_rel);
    {
        let file = fs::File::create(&osz_path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file(
            "xi - FREEDOM DiVE (Nakagawa-Kanon) [FOUR DIMENSIONS].osu",
            SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(osu_content).unwrap();
        zip.finish().unwrap();
    }
    let osz_bytes_len = fs::metadata(&osz_path).unwrap().len();

    // 2. Valid .osk containing skin.ini (Universal/Stable-compatible)
    let osk_rel = "skins/LegacySkin.osk";
    let osk_path = dir.join(osk_rel);
    {
        let file = fs::File::create(&osk_path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file("skin.ini", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"[General]\nName: LegacySkin\nAuthor: Skinner\nVersion: 2.5\n")
            .unwrap();
        zip.finish().unwrap();
    }
    let osk_bytes_len = fs::metadata(&osk_path).unwrap().len();

    // 3. Valid binary .osr header
    let osr_rel = "replays/legacy.osr";
    let osr_path = dir.join(osr_rel);
    let osr_bytes = build_synthetic_osr_bytes(&md5, "legacy_osr_hash_001");
    let osr_bytes_len = osr_bytes.len() as u64;
    fs::write(&osr_path, &osr_bytes).unwrap();

    // 4. Legacy pre-Spec-005 manifest.bbak (omitting Spec-005 lossless score fields & source tags)
    let total_archive_bytes = osz_bytes_len + osk_bytes_len + osr_bytes_len;
    let legacy_manifest = json!({
        "formatVersion": 3,
        "appVersion": "2.0.0-pre-spec005",
        "createdAt": "2026-06-01T12:00:00Z",
        "sourceClient": "hybrid",
        "metadata": {
            "totalBeatmapsets": 1,
            "totalBeatmaps": 1,
            "totalCollections": 1,
            "totalSkins": 1,
            "totalScores": 2,
            "totalReplays": 1,
            "totalArchiveBytes": total_archive_bytes,
            "outputPath": dir.to_string_lossy()
        },
        "sets": [
            {
                "id": 1001,
                "artist": "xi",
                "title": "FREEDOM DiVE",
                "creator": "Nakagawa-Kanon",
                "folderName": null,
                "bundledOszFile": osz_rel,
                "beatmaps": [
                    {
                        "md5": md5,
                        "diffName": "FOUR DIMENSIONS",
                        "mode": 0,
                        "onlineId": 100_101,
                        "starRating": 7.27
                    }
                ]
            }
        ],
        "collections": [
            {
                "name": "Synthetic Legacy v3 Collection",
                "md5List": [md5]
            }
        ],
        "skins": [
            {
                "id": "legacy-skin",
                "name": "LegacySkin",
                "creator": "Skinner",
                "classification": "universal",
                "bundledOskFile": osk_rel,
                "fileCount": 1,
                "totalBytes": osk_bytes_len
            }
        ],
        "scores": [
            {
                "id": "legacy_score_no_osr",
                "beatmapMd5": md5,
                "beatmapOnlineId": 100_101,
                "beatmapSetId": 1001,
                "rulesetId": 0,
                "playerName": "LegacyPlayer",
                "totalScore": 900_000,
                "maxCombo": 300,
                "accuracy": 0.965,
                "rank": "S",
                "date": "2026-06-01T12:00:00Z",
                "mods": 0,
                "modsJson": null,
                "replayHash": "legacy_no_osr_hash",
                "bundledOsrFile": null,
                "isLazerScore": false
            },
            {
                "id": "legacy_score_with_osr",
                "beatmapMd5": md5,
                "beatmapOnlineId": 100_101,
                "beatmapSetId": 1001,
                "rulesetId": 0,
                "playerName": "LegacyPlayer",
                "totalScore": 1_234_567,
                "maxCombo": 456,
                "accuracy": 0.985,
                "rank": "S",
                "date": "2026-06-01T12:05:00Z",
                "mods": 8,
                "modsJson": null,
                "replayHash": "legacy_osr_hash_001",
                "bundledOsrFile": osr_rel,
                "isLazerScore": false
            }
        ],
        "pinnedDependencies": []
    });

    fs::write(
        dir.join("manifest.bbak"),
        serde_json::to_vec_pretty(&legacy_manifest).unwrap(),
    )
    .unwrap();

    md5
}

#[test]
fn synthetic_bbak_v2_json_loads_and_inspects_missing_online_set() {
    let temp = tempdir().unwrap();
    let v2_path = temp.path().join("synthetic_v2.bbak");
    let v2_doc = build_synthetic_bbak_v2_json();
    let raw_json = serde_json::to_string_pretty(&v2_doc).unwrap();
    fs::write(&v2_path, &raw_json).unwrap();

    let (manifest, _) = load_manifest(&v2_path).unwrap();
    assert_eq!(manifest.format_version, 2);
    assert_eq!(manifest.sets.len(), 2);
    assert_eq!(manifest.sets[0].id, 1001);
    assert_eq!(manifest.sets[0].artist, "xi");
    assert_eq!(manifest.sets[0].title, "FREEDOM DiVE");
    assert_eq!(manifest.sets[1].id, -200);
    assert_eq!(manifest.collections.len(), 1);
    assert_eq!(manifest.collections[0].name, "Synthetic v2 Warmup");
    assert_eq!(manifest.collections[0].source, None);
    assert!(manifest.scores.is_empty());

    let empty_stable = temp.path().join("stable_empty");
    fs::create_dir_all(&empty_stable).unwrap();
    let inspection =
        inspect_restore_bundle_logic(&v2_path, ClientSourceType::Stable, &empty_stable).unwrap();
    assert_eq!(inspection.manifest_version, 2);
    assert_eq!(inspection.step1.total_sets, 2);
    assert_eq!(inspection.step1.missing_online_set_ids, vec![1001]);
    assert_eq!(inspection.step2.collections_total, 1);

    println!(
        "[SYNTHETIC FIXTURE] bbak v2 JSON verified: format_version={}, sets={}, collections={}, missing_online_set_ids={:?}",
        manifest.format_version,
        manifest.sets.len(),
        manifest.collections.len(),
        inspection.step1.missing_online_set_ids
    );
}

#[test]
fn synthetic_legacy_pre_spec005_v3_bundle_loads_and_restores_to_stable() {
    let temp = tempdir().unwrap();
    let bundle_dir = temp.path().join("legacy_v3_bundle");
    let stable_root = temp.path().join("stable_target");
    fs::create_dir_all(&bundle_dir).unwrap();
    fs::create_dir_all(&stable_root).unwrap();

    let md5 = build_synthetic_legacy_v3_bundle(&bundle_dir);

    let (manifest, resolved_bundle_dir) = load_manifest(&bundle_dir).unwrap();
    assert_eq!(manifest.format_version, 3);
    assert_eq!(manifest.source_client, ClientSourceType::Hybrid);
    assert_eq!(manifest.sets.len(), 1);
    assert_eq!(manifest.collections.len(), 1);
    assert_eq!(manifest.collections[0].source, None);
    assert_eq!(manifest.skins.len(), 1);
    assert_eq!(manifest.skins[0].source, None);
    assert_eq!(manifest.scores.len(), 2);

    // Pre-Spec-005 omitted score fields must default cleanly via #[serde(default)]
    let no_osr_score = &manifest.scores[0];
    assert_eq!(no_osr_score.c300, 0);
    assert_eq!(no_osr_score.date_ticks, 0);
    assert_eq!(no_osr_score.online_score_id, 0);
    assert_eq!(no_osr_score.additional_mods, None);
    assert_eq!(no_osr_score.score_version, None);
    assert_eq!(no_osr_score.hp_graph, None);
    assert_eq!(no_osr_score.beatmap_set_uuid, None);

    // Flat beatmaps/*.osz discovery must find the archive
    let discovered_osz = collect_bundle_beatmap_osz(&bundle_dir, &resolved_bundle_dir);
    assert_eq!(discovered_osz.len(), 1);
    assert!(discovered_osz[0].ends_with("1001 xi - FREEDOM DiVE.osz"));

    let options = RestoreExecutionOptions {
        restore_beatmaps: true,
        restore_skins: true,
        restore_scores: true,
        restore_collections: true,
        ..Default::default()
    };
    let result = restore_stable_installation_with_guard(
        &bundle_dir,
        &stable_root,
        &options,
        |_| Ok(()),
        |_, _, _| {},
    )
    .unwrap();

    assert_eq!(result.beatmaps_restored, 1);
    assert_eq!(result.skins_restored, 1);
    assert_eq!(result.collections_restored, 1);
    assert_eq!(result.scores_restored, 2);
    assert_eq!(result.replays_restored, 1);
    assert_eq!(result.replays_quarantined, 0);

    let scores_db = read_stable_scores_db(stable_root.join("scores.db"), false).unwrap();
    let restored_entries = &scores_db.scores_by_beatmap[&md5];
    assert_eq!(restored_entries.len(), 2);

    let restored_no_osr = restored_entries
        .iter()
        .find(|e| e.replay_hash == "legacy_no_osr_hash")
        .unwrap();
    assert!(
        restored_no_osr.date_ticks > 0,
        "date_ticks should be recovered from ISO-8601 date for legacy score without .osr"
    );
    assert_eq!(restored_no_osr.total_score, 900_000);
    assert_eq!(restored_no_osr.c300, 0);

    let restored_with_osr = restored_entries
        .iter()
        .find(|e| e.replay_hash == "legacy_osr_hash_001")
        .unwrap();
    assert_eq!(restored_with_osr.c300, 250);
    assert_eq!(restored_with_osr.c100, 12);
    assert_eq!(restored_with_osr.c50, 3);
    assert_eq!(restored_with_osr.geki, 50);
    assert_eq!(restored_with_osr.katu, 5);
    assert_eq!(restored_with_osr.miss, 2);
    assert_eq!(restored_with_osr.total_score, 1_234_567);
    assert_eq!(restored_with_osr.max_combo, 456);
    assert_eq!(restored_with_osr.mods, 8);
    assert_eq!(restored_with_osr.date_ticks, 638_500_000_000_000_000);
    assert_eq!(restored_with_osr.online_score_id, 777_001);
    assert_eq!(restored_with_osr.hp_graph, "0|1.0");

    println!(
        "[SYNTHETIC FIXTURE] pre-Spec-005 flat v3 bundle verified: beatmaps={}, skins={}, collections={}, scores={}, replays={} (no_osr date_ticks={}, osr c300={})",
        result.beatmaps_restored,
        result.skins_restored,
        result.collections_restored,
        result.scores_restored,
        result.replays_restored,
        restored_no_osr.date_ticks,
        restored_with_osr.c300
    );
}
