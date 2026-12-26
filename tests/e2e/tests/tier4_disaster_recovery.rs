//! Tier 4: Real-World Application Scenarios (Disaster Recovery Simulation)
//! Simulates end-to-end full backup and restoration to a fresh client directory.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines,
    clippy::unreadable_literal,
    clippy::similar_names,
    clippy::case_sensitive_file_extension_comparisons
)]

use bb_core::models::*;
use bb_core::status::BeatmapStatus;
use bb_fs::atomic::atomic_write_file;
use bb_fs::path_guards::resolve_safe_child_path;
use bb_fs::zip_verify::verify_osz_integrity;
use bb_osu_db::collection_db::{
    read_stable_collections, write_stable_collections, StableCollection, StableCollectionDatabase,
};
use e2e_tests::*;
use std::fs::{self, File};
use tempfile::TempDir;

#[test]
fn test_tier4_full_disaster_recovery_simulation_stable() {
    // ==========================================
    // Phase 1: Source osu!stable environment setup
    // ==========================================
    let source_stable = MockStableEnv::new().expect("Source MockStableEnv");

    // Install mock skins
    source_stable
        .install_mock_skin("WhiteCat", true, false)
        .expect("install WhiteCat skin");
    source_stable
        .install_mock_skin("Rafis_HDDT", true, false)
        .expect("install Rafis skin");

    // Install mock beatmaps in Songs
    source_stable
        .install_mock_beatmapset("890123 xi - FREEDOM DiVE", 1001, 890123, "FOUR DIMENSIONS")
        .expect("install xi");
    source_stable
        .install_mock_beatmapset("456789 Reol - No title", 1002, 456789, "Lust's Insane")
        .expect("install Reol");

    // Create source collection.db
    let source_collections = vec![
        StableCollection {
            name: "Tournament Warmups".to_string(),
            beatmap_md5s: vec![
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
            ],
        },
        StableCollection {
            name: "Speed Practice".to_string(),
            beatmap_md5s: vec!["cccccccccccccccccccccccccccccccc".to_string()],
        },
    ];
    let source_coll_file = source_stable.path().join("collection.db");
    let source_db = StableCollectionDatabase {
        version: 20250108,
        collections: source_collections,
    };
    write_stable_collections(&source_coll_file, &source_db, false)
        .expect("write source collection.db");

    // ==========================================
    // Phase 2: Export backup bundle
    // ==========================================
    let backup_bundle_dir = TempDir::new().expect("Backup Bundle Dir");
    let bundle_path = backup_bundle_dir.path();

    let beatmaps_dir = bundle_path.join("beatmaps");
    let skins_dir = bundle_path.join("skins");
    fs::create_dir_all(&beatmaps_dir).expect("create bundle beatmaps dir");
    fs::create_dir_all(&skins_dir).expect("create bundle skins dir");

    // Package beatmaps into .osz
    let xi_osz = beatmaps_dir.join("890123 xi - FREEDOM DiVE.osz");
    create_test_osz_archive(&xi_osz, "xi", "FREEDOM DiVE", "FOUR DIMENSIONS")
        .expect("create xi osz");

    let reol_osz = beatmaps_dir.join("456789 Reol - No title.osz");
    create_test_osz_archive(&reol_osz, "Reol", "No title", "Lust's Insane")
        .expect("create reol osz");

    // Package skins into .osk
    let whitecat_osk = skins_dir.join("WhiteCat.osk");
    create_test_osk_archive(&whitecat_osk, "WhiteCat").expect("create whitecat osk");

    let rafis_osk = skins_dir.join("Rafis_HDDT.osk");
    create_test_osk_archive(&rafis_osk, "Rafis_HDDT").expect("create rafis osk");

    // Generate manifest.bbak
    let manifest = BbakDocumentV2 {
        version: 2,
        exported_at: "2026-10-28T02:00:00Z".to_string(),
        total_sets: 2,
        total_collections: 2,
        sets: vec![
            BbakSetItem {
                id: 890123,
                title: "FREEDOM DiVE".to_string(),
                artist: "xi".to_string(),
                creator: "Kuroneko".to_string(),
                status: BeatmapStatus::Ranked,
                beatmap_count: 1,
            },
            BbakSetItem {
                id: 456789,
                title: "No title".to_string(),
                artist: "Reol".to_string(),
                creator: "Vinxis".to_string(),
                status: BeatmapStatus::Ranked,
                beatmap_count: 1,
            },
        ],
        collections: vec![
            BbakCollectionItem {
                name: "Tournament Warmups".to_string(),
                source: None,
                md5_list: vec![
                    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
                    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
                ],
            },
            BbakCollectionItem {
                name: "Speed Practice".to_string(),
                source: None,
                md5_list: vec!["cccccccccccccccccccccccccccccccc".to_string()],
            },
        ],
    };
    let manifest_json = serde_json::to_string_pretty(&manifest).expect("serialize manifest");
    atomic_write_file(&bundle_path.join("manifest.bbak"), manifest_json.as_bytes())
        .expect("write manifest.bbak");

    // ==========================================
    // Phase 3: Fresh target osu! installation (DR Restore Target)
    // ==========================================
    let target_stable = MockStableEnv::new().expect("Target MockStableEnv");
    assert_eq!(fs::read_dir(target_stable.songs_dir()).unwrap().count(), 0);
    assert_eq!(fs::read_dir(target_stable.skins_dir()).unwrap().count(), 0);

    // ==========================================
    // Phase 4: Execute Disaster Recovery Restore
    // ==========================================
    // 1. Restore beatmaps by placing .osz files in Songs
    for entry in fs::read_dir(&beatmaps_dir).expect("read bundle beatmaps") {
        let entry = entry.expect("entry");
        let dest = target_stable.songs_dir().join(entry.file_name());
        fs::copy(entry.path(), &dest).expect("copy osz to Songs");

        // Verify valid archive
        let ver = verify_osz_integrity(&dest).expect("verify restored osz");
        assert!(ver.has_osu_files);
    }

    // 2. Restore skins by extracting .osk into Skins/
    for entry in fs::read_dir(&skins_dir).expect("read bundle skins") {
        let entry = entry.expect("entry");
        let skin_name = entry
            .path()
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let skin_dest_dir = target_stable.skins_dir().join(&skin_name);
        fs::create_dir_all(&skin_dest_dir).expect("create skin dest dir");

        let zip_file = File::open(entry.path()).expect("open osk");
        let mut archive = zip::ZipArchive::new(zip_file).expect("zip archive");

        for i in 0..archive.len() {
            let mut file = archive.by_index(i).expect("archive entry");
            let safe_dest = resolve_safe_child_path(&skin_dest_dir, file.name())
                .expect("Zip-Slip defense must pass for skin entry");

            if file.is_dir() {
                fs::create_dir_all(&safe_dest).expect("create inner dir");
            } else {
                if let Some(parent) = safe_dest.parent() {
                    fs::create_dir_all(parent).expect("create parent");
                }
                let mut out = File::create(&safe_dest).expect("create file");
                std::io::copy(&mut file, &mut out).expect("copy file");
            }
        }
    }

    // 3. Restore collections with atomic writing and .bak creation
    let target_coll_file = target_stable.path().join("collection.db");
    let target_bak_file = target_stable.path().join("collection.db.bak");

    if target_coll_file.exists() {
        fs::copy(&target_coll_file, &target_bak_file).expect("copy bak");
    }

    let restored_collections: Vec<StableCollection> = manifest
        .collections
        .iter()
        .map(|c| StableCollection {
            name: c.name.clone(),
            beatmap_md5s: c.md5_list.clone(),
        })
        .collect();

    let target_db = StableCollectionDatabase {
        version: 20250108,
        collections: restored_collections,
    };
    write_stable_collections(&target_coll_file, &target_db, false)
        .expect("write target collection.db");

    // ==========================================
    // Phase 5: Verification of Restored Target
    // ==========================================
    // Verify Beatmaps in Songs
    assert!(target_stable
        .songs_dir()
        .join("890123 xi - FREEDOM DiVE.osz")
        .exists());
    assert!(target_stable
        .songs_dir()
        .join("456789 Reol - No title.osz")
        .exists());

    // Verify Skins in Skins/
    assert!(target_stable
        .skins_dir()
        .join("WhiteCat")
        .join("skin.ini")
        .exists());
    assert!(target_stable
        .skins_dir()
        .join("Rafis_HDDT")
        .join("skin.ini")
        .exists());

    // Verify Collections in collection.db
    let read_db =
        read_stable_collections(&target_coll_file, false).expect("parse restored collection.db");
    assert_eq!(read_db.version, 20250108);
    assert_eq!(read_db.collections.len(), 2);
    assert_eq!(read_db.collections[0].name, "Tournament Warmups");
    assert_eq!(read_db.collections[0].beatmap_md5s.len(), 2);
    assert_eq!(read_db.collections[1].name, "Speed Practice");
}

#[test]
fn test_tier4_lazer_semi_automatic_staging_simulation() {
    let mock_lazer = MockLazerEnv::new().expect("MockLazerEnv");

    // Create staging directory
    let temp_staging = TempDir::new().expect("TempStaging");
    let staging_path = temp_staging.path();

    let staging_beatmaps = staging_path.join("Beatmaps");
    let staging_skins = staging_path.join("Skins");
    fs::create_dir_all(&staging_beatmaps).expect("staging beatmaps");
    fs::create_dir_all(&staging_skins).expect("staging skins");

    // Stage beatmap .osz
    let test_osz = staging_beatmaps.join("11111 Test - Staged Map.osz");
    create_test_osz_archive(&test_osz, "Test", "Staged Map", "Normal").expect("create osz");

    // Stage skin .osk
    let test_osk = staging_skins.join("StagedSkin.osk");
    create_test_osk_archive(&test_osk, "StagedSkin").expect("create osk");

    // Assert: Invariant that client.realm is NEVER created in write mode
    let realm_path = mock_lazer.path().join("client.realm");
    assert!(
        !realm_path.exists(),
        "client.realm must not be modified directly during staging"
    );

    // Assert staged assets exist and are valid for Drag-and-Drop or batch CLI handoff
    assert!(test_osz.exists());
    assert!(test_osk.exists());
    let osz_check = verify_osz_integrity(&test_osz).expect("verify staged osz");
    assert!(osz_check.has_osu_files);
}
