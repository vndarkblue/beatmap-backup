#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_core::models::backup::{
    BackupSummaryMetadata, BbakBeatmapItem, BbakCollectionItem, BbakManifestV3, BbakScoreItem,
    BbakSetItemV3, ClientSourceType, DependencyPinReason, PinnedDependencyItem,
};
use bb_core::models::restore::{
    CollectionMergeMode, RestoreExecutionOptions, ScoreMergePolicy, SkinConflictPolicy,
};
use bb_osu_db::{
    compute_osu_md5, inspect_restore_bundle_logic, inspect_restore_bundle_logic_with_progress,
    load_manifest, read_stable_collections, read_stable_db_header, read_stable_scores_db,
    restore_stable_installation, restore_stable_installation_with_guard, write_osu_string,
    OsuDbError,
};
use byteorder::{LittleEndian, WriteBytesExt};
use std::fs;
use std::io::Write;
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

#[test]
fn test_restore_stable_installation_roundtrip() {
    let temp_env = tempdir().unwrap();
    let stable_root = temp_env.path();

    let temp_bundle = tempdir().unwrap();
    let bundle_dir = temp_bundle.path();

    let beatmaps_dir = bundle_dir.join("beatmaps");
    let skins_dir = bundle_dir.join("skins");
    fs::create_dir_all(&beatmaps_dir).unwrap();
    fs::create_dir_all(&skins_dir).unwrap();

    fs::write(beatmaps_dir.join("test.osz"), b"dummy_osz").unwrap();

    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: "2026-10-28T02:00:00Z".to_string(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata {
            total_beatmapsets: 1,
            total_beatmaps: 1,
            total_collections: 1,
            total_skins: 0,
            total_scores: 0,
            total_replays: 0,
            total_archive_bytes: 100,
            output_path: bundle_dir.to_string_lossy().to_string(),
        },
        sets: vec![BbakSetItemV3 {
            id: 1234,
            artist: "Artist".to_string(),
            title: "Title".to_string(),
            creator: "Creator".to_string(),
            folder_name: None,
            bundled_osz_file: Some("beatmaps/test.osz".to_string()),
            beatmaps: vec![],
        }],
        collections: vec![BbakCollectionItem {
            name: "Warmup".to_string(),
            source: None,
            md5_list: vec!["abcdef".to_string()],
        }],
        skins: vec![],
        scores: vec![],
        pinned_dependencies: vec![],
    };

    let json = serde_json::to_string_pretty(&manifest).unwrap();
    fs::write(bundle_dir.join("manifest.bbak"), json).unwrap();

    let options = RestoreExecutionOptions {
        restore_beatmaps: true,
        restore_skins: true,
        skin_conflict_policy: SkinConflictPolicy::Skip,
        restore_scores: true,
        score_merge_policy: ScoreMergePolicy::SmartMergeDeduplicate,
        restore_collections: true,
        collection_merge_mode: CollectionMergeMode::Union,
        downloaded_osz_dir: None,
    };

    let res = restore_stable_installation(bundle_dir, stable_root, &options, |_, _, _| {}).unwrap();

    assert_eq!(res.beatmaps_restored, 1);
    assert_eq!(res.collections_restored, 1);
    assert!(stable_root.join("Songs").join("test.osz").exists());
    assert!(stable_root.join("collection.db").exists());
    assert!(stable_root.join("scores.db").exists());
}

#[test]
fn test_inspect_restore_bundle_logic() {
    let temp_bundle = tempdir().unwrap();
    let bundle_dir = temp_bundle.path();
    let beatmaps_dir = bundle_dir.join("beatmaps");
    fs::create_dir_all(&beatmaps_dir).unwrap();
    fs::write(beatmaps_dir.join("test.osz"), b"dummy_osz").unwrap();

    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: "2026-10-28T02:00:00Z".to_string(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![],
        collections: vec![],
        skins: vec![],
        scores: vec![],
        pinned_dependencies: vec![],
    };
    fs::write(
        bundle_dir.join("manifest.bbak"),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();

    let temp_target = tempdir().unwrap();
    let inspection =
        inspect_restore_bundle_logic(bundle_dir, ClientSourceType::Stable, temp_target.path())
            .unwrap();

    assert_eq!(inspection.manifest_version, 3);
    assert_eq!(inspection.step1.bundled_osz_count, 1);
    assert_eq!(inspection.step2.collections_total, 0);
}

#[test]
fn test_inspect_restore_bundle_with_progress_and_songs_indexing() {
    let temp_bundle = tempdir().unwrap();
    let bundle_dir = temp_bundle.path();
    let beatmaps_dir = bundle_dir.join("beatmaps");
    fs::create_dir_all(&beatmaps_dir).unwrap();
    fs::write(beatmaps_dir.join("song1.osz"), b"dummy_osz").unwrap();

    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: "2026-10-28T02:00:00Z".to_string(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![],
        collections: vec![],
        skins: vec![],
        scores: vec![],
        pinned_dependencies: vec![],
    };
    fs::write(
        bundle_dir.join("manifest.bbak"),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();

    let temp_target = tempdir().unwrap();
    let songs_dir = temp_target.path().join("Songs");
    fs::create_dir_all(songs_dir.join("12345 Artist - Title")).unwrap();

    let mut progress_stages = Vec::new();
    let inspection = inspect_restore_bundle_logic_with_progress(
        bundle_dir,
        ClientSourceType::Stable,
        temp_target.path(),
        Some(&mut |p| {
            progress_stages.push(p.stage);
        }),
    )
    .unwrap();

    assert_eq!(inspection.manifest_version, 3);
    assert_eq!(inspection.step1.bundled_osz_count, 1);
    assert!(progress_stages.contains(&"manifest".to_string()));
    assert!(progress_stages.contains(&"installed_scan".to_string()));
}

#[test]
fn test_load_legacy_plain_text_bbak() {
    let temp_dir = tempdir().unwrap();
    let legacy_path = temp_dir.path().join("legacy_backup.bbak");
    let content = "# Beatmap Backup File\n# Format: One beatmapset ID per line\n# Created: 2026-01-15T10:00:00Z\n# Total beatmaps: 3\n# Source: stable\n123456\n789012\n123456\n";
    fs::write(&legacy_path, content).unwrap();

    let (manifest, _) = load_manifest(&legacy_path).unwrap();
    assert_eq!(manifest.format_version, 1);
    assert_eq!(manifest.created_at, "2026-01-15T10:00:00Z");
    assert_eq!(manifest.sets.len(), 2);
    assert_eq!(manifest.sets[0].id, 123_456);
    assert_eq!(manifest.sets[1].id, 789_012);
}

#[test]
fn test_single_bbak_file_does_not_scan_sibling_files_in_parent_dir() {
    let temp_dir = tempdir().unwrap();
    let downloads_dir = temp_dir.path().join("Downloads");
    fs::create_dir_all(&downloads_dir).unwrap();

    fs::write(
        downloads_dir.join("999999 Unrelated - Song.osz"),
        b"unrelated",
    )
    .unwrap();

    let single_bbak = downloads_dir.join("my_backup.bbak");
    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: "2026-10-28T02:00:00Z".to_string(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![BbakSetItemV3 {
            id: 111_222,
            artist: "Artist".to_string(),
            title: "Online Title".to_string(),
            creator: "Mapper".to_string(),
            folder_name: None,
            bundled_osz_file: None,
            beatmaps: vec![],
        }],
        collections: vec![],
        skins: vec![],
        scores: vec![],
        pinned_dependencies: vec![],
    };
    fs::write(&single_bbak, serde_json::to_string(&manifest).unwrap()).unwrap();

    let stable_root = temp_dir.path().join("stable");
    fs::create_dir_all(&stable_root).unwrap();

    let inspection =
        inspect_restore_bundle_logic(&single_bbak, ClientSourceType::Stable, &stable_root).unwrap();

    assert!(!inspection.is_folder_bundle);
    assert_eq!(inspection.step1.bundled_osz_count, 0);
    assert_eq!(inspection.step1.missing_online_set_ids, vec![111_222]);
    assert_eq!(inspection.step1.missing_online_sets.len(), 1);
    assert_eq!(
        inspection.step1.missing_online_sets[0].title,
        "Online Title"
    );

    let res = restore_stable_installation(
        &single_bbak,
        &stable_root,
        &RestoreExecutionOptions {
            restore_beatmaps: true,
            ..Default::default()
        },
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!(res.beatmaps_restored, 0);
    assert!(!stable_root
        .join("Songs")
        .join("999999 Unrelated - Song.osz")
        .exists());
}

#[test]
fn test_inspect_online_set_marks_linked_replay_as_safe_post_step1() {
    let temp_dir = tempdir().unwrap();
    let bbak_path = temp_dir.path().join("online_with_replay.bbak");
    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: "2026-10-28T02:00:00Z".to_string(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![BbakSetItemV3 {
            id: 555_666,
            artist: "xi".to_string(),
            title: "Blue Zenith".to_string(),
            creator: "Asphyxia".to_string(),
            folder_name: None,
            bundled_osz_file: None,
            beatmaps: vec![BbakBeatmapItem {
                md5: "deadbeefdeadbeefdeadbeefdeadbeef".to_string(),
                diff_name: "FOUR DIMENSIONS".to_string(),
                mode: 0,
                online_id: 777_888,
                star_rating: 7.27,
            }],
        }],
        collections: vec![],
        skins: vec![],
        scores: vec![BbakScoreItem {
            id: "s1".to_string(),
            beatmap_md5: "deadbeefdeadbeefdeadbeefdeadbeef".to_string(),
            beatmap_online_id: 777_888,
            beatmap_set_id: 555_666,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Cookiezi".to_string(),
            total_score: 1_000_000,
            max_combo: 2000,
            accuracy: 99.8,
            rank: "S".to_string(),
            date: "2026-01-01".to_string(),
            date_ticks: 0,
            mods: 8,
            mods_json: None,
            replay_hash: "rhash1".to_string(),
            bundled_osr_file: Some("replays/r1.osr".to_string()),
            is_lazer_score: false,
            c300: 0,
            c100: 0,
            c50: 0,
            geki: 0,
            katu: 0,
            miss: 0,
            perfect: false,
            online_score_id: 0,
            additional_mods: None,
            score_version: None,
            hp_graph: None,
        }],
        pinned_dependencies: vec![],
    };
    fs::write(&bbak_path, serde_json::to_string(&manifest).unwrap()).unwrap();

    let stable_root = temp_dir.path().join("fresh_stable");
    fs::create_dir_all(&stable_root).unwrap();

    let inspection =
        inspect_restore_bundle_logic(&bbak_path, ClientSourceType::Stable, &stable_root).unwrap();

    assert_eq!(inspection.step1.missing_online_set_ids, vec![555_666]);
    assert_eq!(inspection.step2.replays_safe, 1);
    assert_eq!(inspection.step2.replays_missing_md5, 0);
    assert_eq!(inspection.step2.orphaned_replays.len(), 0);
}

#[test]
#[allow(clippy::too_many_lines)]
fn test_restore_stable_extracts_downloaded_osz_and_passes_chot_chan_2() {
    let temp_dir = tempdir().unwrap();
    let bundle_dir = temp_dir.path().join("bundle");
    let replays_dir = bundle_dir.join("replays");
    let dl_dir = temp_dir.path().join("downloads");
    let stable_root = temp_dir.path().join("stable");
    fs::create_dir_all(&replays_dir).unwrap();
    fs::create_dir_all(&dl_dir).unwrap();
    fs::create_dir_all(&stable_root).unwrap();

    let osu_content = "osu file format v14\n\n[Metadata]\nTitle:Zenith\nArtist:xi\nCreator:Asphyxia\nVersion:Insane\nBeatmapID:777888\nBeatmapSetID:555666\n";
    let md5 = compute_osu_md5(osu_content.as_bytes());

    let osz_path = dl_dir.join("555666 xi - Zenith.osz");
    {
        let file = fs::File::create(&osz_path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file(
            "xi - Zenith (Asphyxia) [Insane].osu",
            SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(osu_content.as_bytes()).unwrap();
        zip.finish().unwrap();
    }
    fs::write(dl_dir.join("999999 Unrelated - Map.osz"), b"unrelated").unwrap();

    {
        let mut bytes = Vec::new();
        bytes.write_u8(0).unwrap();
        bytes.write_i32::<LittleEndian>(20_250_108).unwrap();
        write_osu_string(&mut bytes, &md5);
        write_osu_string(&mut bytes, "Cookiezi");
        write_osu_string(&mut bytes, "replayhash_dl_test");
        bytes.write_i16::<LittleEndian>(100).unwrap();
        bytes.write_i16::<LittleEndian>(0).unwrap();
        bytes.write_i16::<LittleEndian>(0).unwrap();
        bytes.write_i16::<LittleEndian>(0).unwrap();
        bytes.write_i16::<LittleEndian>(0).unwrap();
        bytes.write_i16::<LittleEndian>(0).unwrap();
        bytes.write_i32::<LittleEndian>(500_000).unwrap();
        bytes.write_i16::<LittleEndian>(200).unwrap();
        bytes.write_u8(1).unwrap();
        bytes.write_i32::<LittleEndian>(0).unwrap();
        write_osu_string(&mut bytes, "");
        bytes
            .write_i64::<LittleEndian>(638_000_000_000_000_000)
            .unwrap();
        bytes.write_i32::<LittleEndian>(0).unwrap();
        bytes.write_i64::<LittleEndian>(1).unwrap();
        fs::write(replays_dir.join("replayhash_dl_test.osr"), bytes).unwrap();
    }

    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: "2026-10-28T02:00:00Z".to_string(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![BbakSetItemV3 {
            id: 555_666,
            artist: "xi".to_string(),
            title: "Zenith".to_string(),
            creator: "Asphyxia".to_string(),
            folder_name: None,
            bundled_osz_file: None,
            beatmaps: vec![BbakBeatmapItem {
                md5: md5.clone(),
                diff_name: "Insane".to_string(),
                mode: 0,
                online_id: 777_888,
                star_rating: 6.0,
            }],
        }],
        collections: vec![],
        skins: vec![],
        scores: vec![BbakScoreItem {
            id: "s_dl".to_string(),
            beatmap_md5: md5,
            beatmap_online_id: 777_888,
            beatmap_set_id: 555_666,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Cookiezi".to_string(),
            total_score: 500_000,
            max_combo: 200,
            accuracy: 100.0,
            rank: "X".to_string(),
            date: "2026-10-28".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "replayhash_dl_test".to_string(),
            bundled_osr_file: Some("replays/replayhash_dl_test.osr".to_string()),
            is_lazer_score: false,
            c300: 0,
            c100: 0,
            c50: 0,
            geki: 0,
            katu: 0,
            miss: 0,
            perfect: false,
            online_score_id: 0,
            additional_mods: None,
            score_version: None,
            hp_graph: None,
        }],
        pinned_dependencies: vec![],
    };
    fs::write(
        bundle_dir.join("manifest.bbak"),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();

    let options = RestoreExecutionOptions {
        restore_beatmaps: true,
        restore_scores: true,
        downloaded_osz_dir: Some(dl_dir.to_string_lossy().to_string()),
        ..Default::default()
    };

    let res =
        restore_stable_installation(&bundle_dir, &stable_root, &options, |_, _, _| {}).unwrap();

    assert_eq!(res.beatmaps_restored, 1);
    assert_eq!(res.replays_restored, 1);
    assert_eq!(res.replays_quarantined, 0);
    assert_eq!(res.scores_restored, 1);
    assert!(stable_root
        .join("Songs")
        .join("555666 xi - Zenith")
        .join("xi - Zenith (Asphyxia) [Insane].osu")
        .is_file());
    assert!(!stable_root
        .join("Songs")
        .join("999999 Unrelated - Map.osz")
        .exists());
    assert!(stable_root
        .join("Data")
        .join("r")
        .join("replayhash_dl_test.osr")
        .is_file());
}

fn write_test_osr_file(osr_path: &std::path::Path, beatmap_md5: &str, replay_hash: &str) {
    let mut bytes = Vec::new();
    bytes.write_u8(0).unwrap();
    bytes.write_i32::<LittleEndian>(20_250_108).unwrap();
    write_osu_string(&mut bytes, beatmap_md5);
    write_osu_string(&mut bytes, "Tester");
    write_osu_string(&mut bytes, replay_hash);
    bytes.write_i16::<LittleEndian>(100).unwrap();
    bytes.write_i16::<LittleEndian>(0).unwrap();
    bytes.write_i16::<LittleEndian>(0).unwrap();
    bytes.write_i16::<LittleEndian>(0).unwrap();
    bytes.write_i16::<LittleEndian>(0).unwrap();
    bytes.write_i16::<LittleEndian>(0).unwrap();
    bytes.write_i32::<LittleEndian>(500_000).unwrap();
    bytes.write_i16::<LittleEndian>(200).unwrap();
    bytes.write_u8(1).unwrap();
    bytes.write_i32::<LittleEndian>(0).unwrap();
    write_osu_string(&mut bytes, "");
    bytes
        .write_i64::<LittleEndian>(638_000_000_000_000_000)
        .unwrap();
    bytes.write_i32::<LittleEndian>(0).unwrap();
    bytes.write_i64::<LittleEndian>(1).unwrap();
    fs::write(osr_path, bytes).unwrap();
}

#[test]
#[allow(clippy::too_many_lines)]
fn test_f04_drifted_modified_diffs_not_marked_safe_during_inspect_or_restore() {
    // Subcase A: set.id > 0, set.bundled_osz_file = None, pin.bundled_osz_file = None (LocallyEdited)
    let temp_dir = tempdir().unwrap();
    let bundle_a = temp_dir.path().join("bundle_a");
    let replays_a = bundle_a.join("replays");
    fs::create_dir_all(&replays_a).unwrap();

    let drifted_md5 = "11111111111111111111111111111111".to_string();
    write_test_osr_file(&replays_a.join("drifted_a.osr"), &drifted_md5, "rhash_a");

    let manifest_a = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: "2026-10-28T02:00:00Z".to_string(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![BbakSetItemV3 {
            id: 555_666,
            artist: "xi".to_string(),
            title: "Blue Zenith".to_string(),
            creator: "Asphyxia".to_string(),
            folder_name: None,
            bundled_osz_file: None,
            beatmaps: vec![BbakBeatmapItem {
                md5: drifted_md5.clone(),
                diff_name: "Locally Edited".to_string(),
                mode: 0,
                online_id: 777_888,
                star_rating: 7.27,
            }],
        }],
        collections: vec![],
        skins: vec![],
        scores: vec![BbakScoreItem {
            id: "s_a".to_string(),
            beatmap_md5: drifted_md5.clone(),
            beatmap_online_id: 777_888,
            beatmap_set_id: 555_666,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Tester".to_string(),
            total_score: 500_000,
            max_combo: 200,
            accuracy: 99.0,
            rank: "S".to_string(),
            date: "2026-10-28".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "rhash_a".to_string(),
            bundled_osr_file: Some("replays/drifted_a.osr".to_string()),
            is_lazer_score: false,
            c300: 0,
            c100: 0,
            c50: 0,
            geki: 0,
            katu: 0,
            miss: 0,
            perfect: false,
            online_score_id: 0,
            additional_mods: None,
            score_version: None,
            hp_graph: None,
        }],
        pinned_dependencies: vec![PinnedDependencyItem {
            beatmap_md5: drifted_md5.clone(),
            beatmap_set_id: 555_666,
            beatmap_title: Some("Blue Zenith".to_string()),
            diff_name: Some("Locally Edited".to_string()),
            reason: DependencyPinReason::LocallyEdited,
            bundled_osz_file: None,
            online_resolved: false,
        }],
    };
    fs::write(
        bundle_a.join("manifest.bbak"),
        serde_json::to_string(&manifest_a).unwrap(),
    )
    .unwrap();

    let stable_a = temp_dir.path().join("stable_a");
    fs::create_dir_all(&stable_a).unwrap();
    let inspect_a =
        inspect_restore_bundle_logic(&bundle_a, ClientSourceType::Stable, &stable_a).unwrap();
    assert_eq!(inspect_a.step2.replays_safe, 0);
    assert_eq!(inspect_a.step2.replays_missing_md5, 1);
    assert_eq!(inspect_a.step2.orphaned_replays.len(), 1);

    let res_a = restore_stable_installation_with_guard(
        &bundle_a,
        &stable_a,
        &RestoreExecutionOptions {
            restore_beatmaps: true,
            restore_scores: true,
            ..Default::default()
        },
        |_| Ok(()),
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!(res_a.replays_restored, 0);
    assert_eq!(res_a.replays_quarantined, 1);

    // Subcase B: set.bundled_osz_file = Some("beatmaps/555666.osz") with a DIFFERENT MD5 inside the `.osz`
    let bundle_b = temp_dir.path().join("bundle_b");
    let beatmaps_b = bundle_b.join("beatmaps");
    let replays_b = bundle_b.join("replays");
    fs::create_dir_all(&beatmaps_b).unwrap();
    fs::create_dir_all(&replays_b).unwrap();

    let actual_osu_content = b"osu file format v14
[Metadata]
Title:Blue Zenith
Artist:xi
Version:Actual In OSZ
";
    let actual_osz_md5 = compute_osu_md5(actual_osu_content);
    assert_ne!(actual_osz_md5, drifted_md5);
    {
        let osz_file = fs::File::create(beatmaps_b.join("555666.osz")).unwrap();
        let mut zip = ZipWriter::new(osz_file);
        zip.start_file("diff.osu", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(actual_osu_content).unwrap();
        zip.finish().unwrap();
    }
    write_test_osr_file(&replays_b.join("drifted_b.osr"), &drifted_md5, "rhash_b");

    let mut manifest_b = manifest_a;
    manifest_b.sets[0].bundled_osz_file = Some("beatmaps/555666.osz".to_string());
    manifest_b.scores[0].bundled_osr_file = Some("replays/drifted_b.osr".to_string());
    manifest_b.scores[0].replay_hash = "rhash_b".to_string();
    manifest_b.pinned_dependencies[0].reason = DependencyPinReason::TrainerDiff;
    manifest_b.pinned_dependencies[0].bundled_osz_file = None;
    fs::write(
        bundle_b.join("manifest.bbak"),
        serde_json::to_string(&manifest_b).unwrap(),
    )
    .unwrap();

    let stable_b = temp_dir.path().join("stable_b");
    fs::create_dir_all(&stable_b).unwrap();
    let inspect_b =
        inspect_restore_bundle_logic(&bundle_b, ClientSourceType::Stable, &stable_b).unwrap();
    assert_eq!(inspect_b.step2.replays_safe, 0);
    assert_eq!(inspect_b.step2.replays_missing_md5, 1);

    let res_b = restore_stable_installation_with_guard(
        &bundle_b,
        &stable_b,
        &RestoreExecutionOptions {
            restore_beatmaps: true,
            restore_scores: true,
            ..Default::default()
        },
        |_| Ok(()),
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!(res_b.beatmaps_restored, 1);
    assert_eq!(res_b.replays_restored, 0);
    assert_eq!(res_b.replays_quarantined, 1);
}

#[test]
fn test_f02_single_component_relative_db_paths_pass_none_to_stable_guard() {
    let err_db = read_stable_db_header(std::path::Path::new("nonexistent_osu.db"), true);
    assert!(matches!(err_db, Err(OsuDbError::Io(_))));

    let err_col = read_stable_collections(std::path::Path::new("nonexistent_collection.db"), true);
    assert!(matches!(err_col, Err(OsuDbError::Io(_))));

    let err_scores = read_stable_scores_db(std::path::Path::new("nonexistent_scores.db"), true);
    assert!(matches!(err_scores, Err(OsuDbError::Io(_))));
}
