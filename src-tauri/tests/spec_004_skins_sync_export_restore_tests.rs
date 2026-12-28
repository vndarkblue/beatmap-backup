#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::similar_names,
    clippy::too_many_lines
)]

use bb_core::error::ErrorCode;
use bb_core::models::backup::{
    BackupObjectKind, BackupOutputTarget, BackupSummaryMetadata, BbakManifestV3, BbakSkinItem,
    ClientSourceType, UnifiedBackupRequest,
};
use bb_core::models::restore::{RestoreExecutionOptions, SkinConflictPolicy};
use bb_core::models::settings::AppSettings;
use bb_core::models::skin::{SkinClassification, SkinRecord};
use bb_fs::{
    build_lazer_skin_id, package_skin_osk, scan_stable_skins, stage_lazer_restore, FsError,
};
use bb_osu_db::lazer_realm::{
    LazerBeatmap, LazerBeatmapSet, LazerCollection, LazerData, LazerDatabaseReader, LazerNamedFile,
    LazerScore, LazerSkin,
};
use bb_osu_db::stable_db::StableDatabase;
use bb_osu_db::{
    classify_osk_archive_for_stable, restore_stable_installation,
    restore_stable_installation_with_guard, OsuDbError,
};
use bb_sqlite::{get_all_skins, init_database, replace_skins_by_source};
use beatmap_backup_tauri::commands::database::sync_lazer::{
    sync_lazer_with_reader, sync_lazer_with_reader_and_guard,
};
use beatmap_backup_tauri::commands::database::sync_stable::{
    ingest_stable_db_into_connection, ingest_stable_db_with_guard,
};
use beatmap_backup_tauri::commands::multi_backup::export_pipeline::ProcessGuardFn;
use beatmap_backup_tauri::commands::multi_backup::{
    execute_unified_backup_with_lazer_reader, resolve_export_skin_plan,
    scan_skins_with_lazer_reader,
};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tempfile::tempdir;

fn open_memory_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();
    conn
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn write_lazer_blob(resolved_lazer_root: &Path, content: &[u8]) -> String {
    let hash = sha256_hex(content);
    let blob_path = resolved_lazer_root
        .join("files")
        .join(&hash[0..1])
        .join(&hash[0..2])
        .join(&hash);
    fs::create_dir_all(blob_path.parent().unwrap()).unwrap();
    fs::write(&blob_path, content).unwrap();
    hash
}

#[derive(Clone)]
struct MockLazerReader {
    skins: Vec<LazerSkin>,
    fail_with: Option<String>,
}

impl MockLazerReader {
    fn with_skins(skins: Vec<LazerSkin>) -> Self {
        Self {
            skins,
            fail_with: None,
        }
    }

    fn failing(msg: &str) -> Self {
        Self {
            skins: Vec::new(),
            fail_with: Some(msg.to_string()),
        }
    }
}

impl LazerDatabaseReader for MockLazerReader {
    fn read_all(&self) -> Result<LazerData, OsuDbError> {
        if let Some(ref err) = self.fail_with {
            return Err(OsuDbError::Sidecar(err.clone()));
        }
        Ok(LazerData {
            skins: self.skins.clone(),
            ..LazerData::default()
        })
    }

    fn read_beatmapsets(&self) -> Result<Vec<LazerBeatmapSet>, OsuDbError> {
        Ok(Vec::new())
    }

    fn read_collections(&self) -> Result<Vec<LazerCollection>, OsuDbError> {
        Ok(Vec::new())
    }

    fn read_beatmaps_by_md5s(&self, _md5s: &[&str]) -> Result<Vec<LazerBeatmap>, OsuDbError> {
        Ok(Vec::new())
    }

    fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
        if let Some(ref err) = self.fail_with {
            return Err(OsuDbError::Sidecar(err.clone()));
        }
        Ok(self.skins.clone())
    }

    fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError> {
        Ok(Vec::new())
    }
}

fn empty_stable_db() -> StableDatabase {
    StableDatabase {
        version: 20_240_101,
        folder_count: 0,
        account_unlocked: true,
        unlock_date: 0,
        username: "Tester".to_string(),
        beatmaps: Vec::new(),
        permissions: 0,
    }
}

fn skin_export_request(
    parent_dir: &Path,
    source_client: ClientSourceType,
    skin_ids: Vec<String>,
    merge_duplicate_skins: bool,
) -> UnifiedBackupRequest {
    UnifiedBackupRequest {
        target: BackupOutputTarget::DirectoryBundle {
            parent_directory: parent_dir.to_string_lossy().to_string(),
        },
        source_client,
        include_beatmaps: false,
        backup_online_ids: false,
        backup_local_beatmaps: false,
        package_all_beatmaps: false,
        backup_selected_map_replays: false,
        include_orphaned_and_exported_replays: false,
        selected_set_ids: None,
        selected_skin_ids: Some(skin_ids),
        merge_duplicate_skins,
        include_collections: false,
        filter_beatmaps_by_collections: false,
        merge_collection_names: false,
        selected_collection_keys: None,
    }
}

fn make_golden_vector_records() -> Vec<SkinRecord> {
    // Shared 6-skin golden vector matching `TC-16` in TypeScript:
    // - 2 Stable (S_a, S_b) + 2 Lazer (L_a, L_b) with identical (name, fp), equal bytes & file_count -> tie-break by id ASC
    // - 1 extra Lazer (L_c) with smaller bytes (unpaired custom HUD)
    // - 1 divergent Stable skin (S_conflict) with same normalized_name but different content_fingerprint
    vec![
        SkinRecord {
            id: "stable:aaaaaaaaaaaaaaaa:WC_A".to_string(),
            name: "WhiteCat".to_string(),
            creator: "StableCreator".to_string(),
            source: ClientSourceType::Stable,
            classification: SkinClassification::Universal,
            file_count: 20,
            total_bytes: 5000,
            folder_or_hash_path: "D:/osu/Skins/WC_A".to_string(),
            is_protected: false,
            delete_pending: false,
            normalized_name: "whitecat".to_string(),
            content_fingerprint: Some("fp_shared_wc".to_string()),
        },
        SkinRecord {
            id: "stable:aaaaaaaaaaaaaaaa:WC_B".to_string(),
            name: "WhiteCat".to_string(),
            creator: "StableCreator".to_string(),
            source: ClientSourceType::Stable,
            classification: SkinClassification::Universal,
            file_count: 20,
            total_bytes: 5000,
            folder_or_hash_path: "D:/osu/Skins/WC_B".to_string(),
            is_protected: false,
            delete_pending: false,
            normalized_name: "whitecat".to_string(),
            content_fingerprint: Some("fp_shared_wc".to_string()),
        },
        SkinRecord {
            id: "lazer:11111111-1111-1111-1111-111111111111".to_string(),
            name: "WhiteCat".to_string(),
            creator: "Unknown".to_string(),
            source: ClientSourceType::Lazer,
            classification: SkinClassification::PartialStable,
            file_count: 20,
            total_bytes: 5000,
            folder_or_hash_path: "hash_a".to_string(),
            is_protected: false,
            delete_pending: false,
            normalized_name: "whitecat".to_string(),
            content_fingerprint: Some("fp_shared_wc".to_string()),
        },
        SkinRecord {
            id: "lazer:22222222-2222-2222-2222-222222222222".to_string(),
            name: "WhiteCat".to_string(),
            creator: "LazerCreator".to_string(),
            source: ClientSourceType::Lazer,
            classification: SkinClassification::PartialStable,
            file_count: 20,
            total_bytes: 5000,
            folder_or_hash_path: "hash_b".to_string(),
            is_protected: false,
            delete_pending: false,
            normalized_name: "whitecat".to_string(),
            content_fingerprint: Some("fp_shared_wc".to_string()),
        },
        SkinRecord {
            id: "lazer:33333333-3333-3333-3333-333333333333".to_string(),
            name: "WhiteCat".to_string(),
            creator: "LazerCreator".to_string(),
            source: ClientSourceType::Lazer,
            classification: SkinClassification::PartialStable,
            file_count: 20,
            total_bytes: 4000,
            folder_or_hash_path: "hash_c".to_string(),
            is_protected: false,
            delete_pending: false,
            normalized_name: "whitecat".to_string(),
            content_fingerprint: Some("fp_shared_wc".to_string()),
        },
        SkinRecord {
            id: "stable:aaaaaaaaaaaaaaaa:WC_Conflict".to_string(),
            name: "WhiteCat".to_string(),
            creator: "Modder".to_string(),
            source: ClientSourceType::Stable,
            classification: SkinClassification::Universal,
            file_count: 15,
            total_bytes: 3000,
            folder_or_hash_path: "D:/osu/Skins/WC_Conflict".to_string(),
            is_protected: false,
            delete_pending: false,
            normalized_name: "whitecat".to_string(),
            content_fingerprint: Some("fp_different_wc".to_string()),
        },
    ]
}

// TC-09 (`FR-02`, `FR-03`, `BUG-11`): `scan_skins_with_lazer_reader` respects `storage.ini`,
// matches Stable `content_fingerprint` despite reformatted `skin.ini` & HUD JSON, returns `None`
// on missing asset or `skin.ini` blob, skips junk-only skin, rejects `Hybrid`, and preserves SQLite cache on Tier-1 Err.
#[test]
fn tc09_scan_lazer_skins_respects_storage_ini_matches_stable_fingerprint_and_preserves_cache_on_error(
) {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("stable");
    let stable_skin = stable_root.join("Skins").join("WhiteCat");
    fs::create_dir_all(&stable_skin).unwrap();
    let cursor_bytes = b"shared_cursor_png_bytes";
    fs::write(
        stable_skin.join("skin.ini"),
        "[General]\n// stable comment\nName: WhiteCat\nAuthor: CK\nCursorRotate: 0\n[Colours]\nCombo1: 10,20,30\n",
    )
    .unwrap();
    fs::write(stable_skin.join("cursor.png"), cursor_bytes).unwrap();
    let stable_records = scan_stable_skins(&stable_root).unwrap();
    let stable_fp = stable_records[0].content_fingerprint.clone();
    assert!(stable_fp.is_some());

    // Relocated Lazer storage via storage.ini
    let lazer_install = temp.path().join("lazer_install");
    let lazer_relocated = temp.path().join("lazer_relocated");
    fs::create_dir_all(&lazer_install).unwrap();
    fs::create_dir_all(&lazer_relocated).unwrap();
    fs::write(
        lazer_install.join("storage.ini"),
        format!("FullPath = {}\n", lazer_relocated.display()),
    )
    .unwrap();
    fs::write(lazer_relocated.join("client.realm"), b"realm").unwrap();

    let cursor_hash = write_lazer_blob(&lazer_relocated, cursor_bytes);
    let lazer_ini_hash = write_lazer_blob(
        &lazer_relocated,
        b"[General]\r\nName: WhiteCat\r\nAuthor: Unknown\r\nCursorRotate: 0\r\n[Colours]\r\nCombo1: 10,20,30\r\n",
    );
    let hud_hash = write_lazer_blob(&lazer_relocated, br#"{"DrawableInfo":{}}"#);
    let junk_hash = write_lazer_blob(&lazer_relocated, b"thumbs");
    let legacy_skininfo_hash = write_lazer_blob(
        &lazer_relocated,
        br#"{"InstantiationInfo":"osu.Game.Skinning.LegacySkin, osu.Game"}"#,
    );
    let argon_skininfo_hash = write_lazer_blob(
        &lazer_relocated,
        br#"{"InstantiationInfo":"osu.Game.Skinning.ArgonSkin, osu.Game"}"#,
    );

    let reader = MockLazerReader::with_skins(vec![
        // 1. Healthy Lazer skin matching Stable fingerprint
        LazerSkin {
            id: "AAAAAAAA-1111-2222-3333-444444444444".to_string(),
            name: "WhiteCat".to_string(),
            creator: "Unknown".to_string(),
            instantiation_info: "osu.Game.Skinning.LegacySkin, osu.Game".to_string(),
            hash: "h1".to_string(),
            protected: false,
            delete_pending: false,
            files: vec![
                LazerNamedFile {
                    filename: "skin.ini".to_string(),
                    file_hash: lazer_ini_hash.clone(),
                },
                LazerNamedFile {
                    filename: "cursor.png".to_string(),
                    file_hash: cursor_hash.clone(),
                },
                LazerNamedFile {
                    filename: "MainHUDComponents.json".to_string(),
                    file_hash: hud_hash,
                },
            ],
        },
        // 2. Missing asset blob -> content_fingerprint = None
        LazerSkin {
            id: "bbbbbbbb-1111-2222-3333-444444444444".to_string(),
            name: "MissingAsset".to_string(),
            creator: "A".to_string(),
            instantiation_info: String::new(),
            hash: "h2".to_string(),
            protected: false,
            delete_pending: false,
            files: vec![
                LazerNamedFile {
                    filename: "skin.ini".to_string(),
                    file_hash: lazer_ini_hash.clone(),
                },
                LazerNamedFile {
                    filename: "cursor.png".to_string(),
                    file_hash: "deadbeef00000000000000000000000000000000000000000000000000000000"
                        .to_string(),
                },
            ],
        },
        // 3. Missing skin.ini blob -> content_fingerprint = None
        LazerSkin {
            id: "cccccccc-1111-2222-3333-444444444444".to_string(),
            name: "MissingIni".to_string(),
            creator: "A".to_string(),
            instantiation_info: String::new(),
            hash: "h3".to_string(),
            protected: false,
            delete_pending: false,
            files: vec![
                LazerNamedFile {
                    filename: "skin.ini".to_string(),
                    file_hash: "cafebabe00000000000000000000000000000000000000000000000000000000"
                        .to_string(),
                },
                LazerNamedFile {
                    filename: "cursor.png".to_string(),
                    file_hash: cursor_hash,
                },
            ],
        },
        // 4. OS-junk-only Lazer skin -> skipped
        LazerSkin {
            id: "dddddddd-1111-2222-3333-444444444444".to_string(),
            name: "JunkOnlyLazer".to_string(),
            creator: "A".to_string(),
            instantiation_info: String::new(),
            hash: "h4".to_string(),
            protected: false,
            delete_pending: false,
            files: vec![LazerNamedFile {
                filename: "Thumbs.db".to_string(),
                file_hash: junk_hash,
            }],
        },
        // 5. Realm instantiation_info (ArgonSkin) conflicts with root skininfo.json (LegacySkin) -> Realm wins (LazerOnly)
        LazerSkin {
            id: "eeeeeeee-1111-2222-3333-444444444444".to_string(),
            name: "RealmPrecedenceArgon".to_string(),
            creator: "A".to_string(),
            instantiation_info: "osu.Game.Skinning.ArgonSkin, osu.Game".to_string(),
            hash: "h5".to_string(),
            protected: false,
            delete_pending: false,
            files: vec![
                LazerNamedFile {
                    filename: "skin.ini".to_string(),
                    file_hash: lazer_ini_hash.clone(),
                },
                LazerNamedFile {
                    filename: "skininfo.json".to_string(),
                    file_hash: legacy_skininfo_hash,
                },
            ],
        },
        // 6. Empty Realm instantiation_info falls back to root skininfo.json (ArgonSkin) -> LazerOnly
        LazerSkin {
            id: "ffffffff-1111-2222-3333-444444444444".to_string(),
            name: "FallbackSkinInfoArgon".to_string(),
            creator: "A".to_string(),
            instantiation_info: String::new(),
            hash: "h6".to_string(),
            protected: false,
            delete_pending: false,
            files: vec![
                LazerNamedFile {
                    filename: "skin.ini".to_string(),
                    file_hash: lazer_ini_hash,
                },
                LazerNamedFile {
                    filename: "skininfo.json".to_string(),
                    file_hash: argon_skininfo_hash,
                },
            ],
        },
    ]);

    let mut conn = open_memory_db();
    let lazer_records = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Lazer,
        &lazer_install,
        Some(&reader),
        &|_, _, _| Ok(()),
    )
    .expect("scan_skins_with_lazer_reader must succeed via storage.ini");

    assert_eq!(lazer_records.len(), 5, "JunkOnlyLazer must be skipped");
    let wc = lazer_records
        .iter()
        .find(|s| s.id == build_lazer_skin_id("AAAAAAAA-1111-2222-3333-444444444444"))
        .expect("lowercase lazer:<uuid> ID expected");
    assert_eq!(wc.content_fingerprint, stable_fp);
    assert_eq!(wc.classification, SkinClassification::PartialStable);

    let realm_prec = lazer_records
        .iter()
        .find(|s| s.name == "RealmPrecedenceArgon")
        .unwrap();
    assert_eq!(
        realm_prec.classification,
        SkinClassification::LazerOnly,
        "Non-empty Realm instantiation_info must take precedence over skininfo.json"
    );

    let fallback_argon = lazer_records
        .iter()
        .find(|s| s.name == "FallbackSkinInfoArgon")
        .unwrap();
    assert_eq!(
        fallback_argon.classification,
        SkinClassification::LazerOnly,
        "Empty Realm instantiation_info must fall back to root skininfo.json"
    );

    let miss_asset = lazer_records
        .iter()
        .find(|s| s.name == "MissingAsset")
        .unwrap();
    assert_eq!(miss_asset.content_fingerprint, None);

    let miss_ini = lazer_records
        .iter()
        .find(|s| s.name == "MissingIni")
        .unwrap();
    assert_eq!(miss_ini.content_fingerprint, None);

    // Rejects Hybrid on single-path helper
    let hybrid_err = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Hybrid,
        &lazer_install,
        Some(&reader),
        &|_, _, _| Ok(()),
    );
    assert!(hybrid_err.is_err());

    // Tier-1 Sidecar failure preserves prior SQLite cache
    let failing = MockLazerReader::failing("sidecar crashed");
    let err = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Lazer,
        &lazer_install,
        Some(&failing),
        &|_, _, _| Ok(()),
    );
    assert!(err.is_err());
    assert_eq!(
        get_all_skins(&conn).unwrap().len(),
        5,
        "Prior SQLite cache must be preserved on Tier-1 scan error"
    );
}

// TC-10 (`FR-03`, `BUG-19`, `D-10`): `sync_stable` and `sync_lazer` atomically refresh `skins`
// per source without touching the other client's cached skins.
#[test]
fn tc10_sync_stable_and_sync_lazer_atomically_refresh_skins_table() {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("stable");
    let skin_keep = stable_root.join("skins").join("KeepStable");
    let skin_remove = stable_root.join("skins").join("RemoveStable");
    fs::create_dir_all(&skin_keep).unwrap();
    fs::create_dir_all(&skin_remove).unwrap();
    fs::write(skin_keep.join("cursor.png"), b"keep").unwrap();
    fs::write(skin_remove.join("cursor.png"), b"remove").unwrap();

    let lazer_root = temp.path().join("lazer");
    fs::create_dir_all(&lazer_root).unwrap();
    let blob = write_lazer_blob(&lazer_root, b"lazer_cursor");
    let lazer_reader = MockLazerReader::with_skins(vec![LazerSkin {
        id: "11111111-aaaa-bbbb-cccc-222222222222".to_string(),
        name: "FreshLazer".to_string(),
        creator: "L".to_string(),
        instantiation_info: String::new(),
        hash: "hl".to_string(),
        protected: false,
        delete_pending: false,
        files: vec![LazerNamedFile {
            filename: "cursor.png".to_string(),
            file_hash: blob,
        }],
    }]);

    let mut conn = open_memory_db();
    ingest_stable_db_into_connection(&mut conn, &stable_root, empty_stable_db()).unwrap();
    sync_lazer_with_reader(&mut conn, &lazer_root, &lazer_reader).unwrap();
    assert_eq!(get_all_skins(&conn).unwrap().len(), 3);

    // Delete RemoveStable on disk and re-sync Stable -> pruned, Lazer untouched
    fs::remove_dir_all(&skin_remove).unwrap();
    ingest_stable_db_into_connection(&mut conn, &stable_root, empty_stable_db()).unwrap();

    let all = get_all_skins(&conn).unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().any(|s| s.name == "KeepStable"));
    assert!(all.iter().any(|s| s.name == "FreshLazer"));
    assert!(all.iter().all(|s| s.name != "RemoveStable"));

    // Re-sync Lazer (FreshLazer removed, FreshLazer2 added) -> pruned/added, Stable untouched
    let blob2 = write_lazer_blob(&lazer_root, b"lazer_cursor_2");
    let lazer_reader_2 = MockLazerReader::with_skins(vec![LazerSkin {
        id: "22222222-aaaa-bbbb-cccc-333333333333".to_string(),
        name: "FreshLazer2".to_string(),
        creator: "L2".to_string(),
        instantiation_info: String::new(),
        hash: "hl2".to_string(),
        protected: false,
        delete_pending: false,
        files: vec![LazerNamedFile {
            filename: "cursor.png".to_string(),
            file_hash: blob2,
        }],
    }]);
    sync_lazer_with_reader(&mut conn, &lazer_root, &lazer_reader_2).unwrap();

    let after_lazer = get_all_skins(&conn).unwrap();
    assert_eq!(after_lazer.len(), 2);
    assert!(after_lazer.iter().any(|s| s.name == "KeepStable"));
    assert!(after_lazer.iter().any(|s| s.name == "FreshLazer2"));
    assert!(after_lazer.iter().all(|s| s.name != "FreshLazer"));
}

// TC-11 (`FR-02`, `FR-04`, `D-11`, `A6`): Deterministic 1-to-1 pairing on shared 6-skin golden vector
// (shuffled order, tie-break by id ASC, preserving extra Lazer HUD), partial selection `[S_a.id]`,
// and `source_client: Stable` filtering.
#[test]
fn tc11_export_one_to_one_pairing_is_deterministic_handles_partial_selection_and_filters_source_client(
) {
    let forward = make_golden_vector_records();
    let mut reversed = forward.clone();
    reversed.reverse();

    let all_ids: Vec<String> = forward.iter().map(|s| s.id.clone()).collect();
    let plan_fwd =
        resolve_export_skin_plan(forward.clone(), &all_ids, ClientSourceType::Hybrid, true);
    let plan_rev =
        resolve_export_skin_plan(reversed.clone(), &all_ids, ClientSourceType::Hybrid, true);

    let ids_fwd: Vec<String> = plan_fwd.iter().map(|s| s.id.clone()).collect();
    let ids_rev: Vec<String> = plan_rev.iter().map(|s| s.id.clone()).collect();
    assert_eq!(
        ids_fwd, ids_rev,
        "1-to-1 pairing must be deterministic regardless of input order"
    );
    // 2 Stable paired with L_a & L_b -> export L_a, L_b, L_c (extra HUD preserved!) + S_conflict (different fp)
    assert_eq!(
        ids_fwd,
        vec![
            "lazer:11111111-1111-1111-1111-111111111111",
            "lazer:22222222-2222-2222-2222-222222222222",
            "lazer:33333333-3333-3333-3333-333333333333",
            "stable:aaaaaaaaaaaaaaaa:WC_Conflict",
        ]
    );

    // Partial selection: [S_a.id] -> resolves pair #1 (L_a, S_a) -> exports L_a;
    // [S_b.id] -> resolves pair #2 (L_b, S_b) -> exports L_b (proving exact 1-to-1 tie-break pairing!)
    let partial_plan_a = resolve_export_skin_plan(
        reversed.clone(),
        &["stable:aaaaaaaaaaaaaaaa:WC_A".to_string()],
        ClientSourceType::Hybrid,
        true,
    );
    assert_eq!(
        partial_plan_a
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        vec!["lazer:11111111-1111-1111-1111-111111111111"]
    );
    let partial_plan_b = resolve_export_skin_plan(
        reversed,
        &["stable:aaaaaaaaaaaaaaaa:WC_B".to_string()],
        ClientSourceType::Hybrid,
        true,
    );
    assert_eq!(
        partial_plan_b
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        vec!["lazer:22222222-2222-2222-2222-222222222222"]
    );

    // source_client = Stable filters out all Lazer IDs
    let stable_only = resolve_export_skin_plan(forward, &all_ids, ClientSourceType::Stable, true);
    assert!(stable_only
        .iter()
        .all(|s| s.source == ClientSourceType::Stable));
    assert_eq!(stable_only.len(), 3);
}

// TC-12 (`FR-04`, TOCTOU 2 windows):
// (a) Window 1: S_1 modified after scan -> backend unmerges and exports BOTH L_1 and S_1.
// (b) Window 1: L_1 blob deleted after scan -> L_1 warned (`MissingSourceAsset`), S_1 still exported.
// (c) Window 2: Live single-pass `PackagedSkinStats` written to `BbakSkinItem` (never stale SQLite metadata)
//     and no partial `.osk` / `.tmp` left behind when source fails.
#[test]
fn tc12_export_reverifies_both_toctou_windows_and_writes_single_pass_live_stats() {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("stable");
    let stable_skin_dir = stable_root.join("Skins").join("WhiteCat");
    fs::create_dir_all(&stable_skin_dir).unwrap();
    let cursor_v1 = b"cursor_v1_bytes";
    fs::write(
        stable_skin_dir.join("skin.ini"),
        b"[General]\nName: WhiteCat\n",
    )
    .unwrap();
    fs::write(stable_skin_dir.join("cursor.png"), cursor_v1).unwrap();

    let lazer_root = temp.path().join("lazer");
    fs::create_dir_all(&lazer_root).unwrap();
    let ini_hash = write_lazer_blob(&lazer_root, b"[General]\nName: WhiteCat\n");
    let cursor_hash = write_lazer_blob(&lazer_root, cursor_v1);
    let lazer_skin = LazerSkin {
        id: "aaaaaaaa-0000-0000-0000-000000000001".to_string(),
        name: "WhiteCat".to_string(),
        creator: "WC".to_string(),
        instantiation_info: "osu.Game.Skinning.LegacySkin, osu.Game".to_string(),
        hash: "h".to_string(),
        protected: false,
        delete_pending: false,
        files: vec![
            LazerNamedFile {
                filename: "skin.ini".to_string(),
                file_hash: ini_hash,
            },
            LazerNamedFile {
                filename: "cursor.png".to_string(),
                file_hash: cursor_hash.clone(),
            },
        ],
    };
    let reader = MockLazerReader::with_skins(vec![lazer_skin]);

    let mut conn = open_memory_db();
    let s_recs = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Stable,
        &stable_root,
        None,
        &|_, _, _| Ok(()),
    )
    .unwrap();
    let l_recs = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Lazer,
        &lazer_root,
        Some(&reader),
        &|_, _, _| Ok(()),
    )
    .unwrap();
    assert!(
        s_recs[0].content_fingerprint.is_some(),
        "Stable skin must have a non-None SHA-256 content_fingerprint before merge check"
    );
    assert!(
        l_recs[0].content_fingerprint.is_some(),
        "Lazer skin must have a non-None SHA-256 content_fingerprint before merge check"
    );
    assert_eq!(s_recs[0].content_fingerprint, l_recs[0].content_fingerprint);

    let settings = AppSettings {
        osu_stable_dir: Some(stable_root.to_string_lossy().to_string()),
        osu_lazer_dir: Some(lazer_root.to_string_lossy().to_string()),
        ..AppSettings::default()
    };

    // (a) Window 1: modify S_1 on disk AFTER scan -> live re-verify unmerges & exports BOTH
    fs::write(stable_skin_dir.join("cursor.png"), b"cursor_v2_MODIFIED").unwrap();
    fs::write(stable_skin_dir.join("extra.png"), b"extra_live_file").unwrap();
    let out_a = temp.path().join("out_a");
    fs::create_dir_all(&out_a).unwrap();
    let req_a = skin_export_request(
        &out_a,
        ClientSourceType::Hybrid,
        vec![l_recs[0].id.clone(), s_recs[0].id.clone()],
        true,
    );
    let res_a = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &req_a,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&reader),
        &mut |_| {},
    )
    .unwrap();
    let manifest_a: BbakManifestV3 = serde_json::from_str(
        &fs::read_to_string(Path::new(&res_a.summary.output_path).join("manifest.bbak")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        manifest_a.skins.len(),
        2,
        "Modified Stable skin must unmerge and export alongside Lazer"
    );
    let stable_item = manifest_a
        .skins
        .iter()
        .find(|s| s.source == Some(ClientSourceType::Stable))
        .expect("Stable BbakSkinItem must carry source = Some(Stable)");
    assert_eq!(
        stable_item.file_count, 3,
        "BbakSkinItem.file_count must reflect live packaged entries (3), not stale cache (2)"
    );
    let osk_a = Path::new(&res_a.summary.output_path).join(&stable_item.bundled_osk_file);
    assert_eq!(stable_item.total_bytes, fs::metadata(&osk_a).unwrap().len());

    // (b) Window 1 & 2: revert S_1 back to v1, delete L_1's cursor blob -> L_1 warned, S_1 exported, no partial .osk/.tmp
    fs::remove_file(stable_skin_dir.join("extra.png")).unwrap();
    fs::write(stable_skin_dir.join("cursor.png"), cursor_v1).unwrap();
    let lazer_cursor_blob = lazer_root
        .join("files")
        .join(&cursor_hash[0..1])
        .join(&cursor_hash[0..2])
        .join(&cursor_hash);
    fs::remove_file(&lazer_cursor_blob).unwrap();

    let out_b = temp.path().join("out_b");
    fs::create_dir_all(&out_b).unwrap();
    let req_b = skin_export_request(
        &out_b,
        ClientSourceType::Hybrid,
        vec![l_recs[0].id.clone(), s_recs[0].id.clone()],
        true,
    );
    let res_b = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &req_b,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&reader),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(res_b.summary.total_skins, 1);
    assert_eq!(res_b.warnings.len(), 1);
    assert_eq!(res_b.warnings[0].kind, BackupObjectKind::Skin);
    assert_eq!(res_b.warnings[0].source, ClientSourceType::Lazer);
    assert_ne!(res_b.warnings[0].reason.trim(), "");
    let bundle_b = Path::new(&res_b.summary.output_path);
    assert!(!bundle_b.join("skins/lazer/WhiteCat.osk").exists());
    assert!(bundle_b.join("skins/stable/WhiteCat.osk").is_file());
    if bundle_b.join("skins/lazer").is_dir() {
        for entry in fs::read_dir(bundle_b.join("skins/lazer")).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().to_string();
            assert!(
                !Path::new(&name)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("tmp")),
                "No leftover .tmp file: {name}"
            );
        }
    }

    // (c) Window 2 (mid-packaging race): file vanishes AFTER live fingerprint check (during export_skins_step
    // after skin #1 completes, right before packaging skin #2) -> no .tmp / partial .osk committed, Tier-2 warning recorded.
    let race_skin_dir = stable_root.join("Skins").join("ZRaceSkin");
    fs::create_dir_all(&race_skin_dir).unwrap();
    fs::write(race_skin_dir.join("cursor.png"), b"race_bytes").unwrap();
    let s_recs_c = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Stable,
        &stable_root,
        None,
        &|_, _, _| Ok(()),
    )
    .unwrap();
    let c_ids: Vec<String> = s_recs_c.iter().map(|s| s.id.clone()).collect();
    let out_c = temp.path().join("out_c");
    fs::create_dir_all(&out_c).unwrap();
    let race_dir_for_cb = race_skin_dir.clone();
    let res_c = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &skin_export_request(&out_c, ClientSourceType::Stable, c_ids, false),
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        None,
        &mut |p| {
            if p.stage == "skins" && p.current == 1 && race_dir_for_cb.exists() {
                let _ = fs::remove_file(race_dir_for_cb.join("cursor.png"));
            }
        },
    )
    .unwrap();
    assert_eq!(res_c.summary.total_skins, 1);
    assert_eq!(res_c.warnings.len(), 1);
    assert_eq!(res_c.warnings[0].kind, BackupObjectKind::Skin);
    assert_eq!(res_c.warnings[0].source, ClientSourceType::Stable);
    let bundle_c = Path::new(&res_c.summary.output_path);
    assert!(!bundle_c.join("skins/stable/ZRaceSkin.osk").exists());
    for entry in fs::read_dir(bundle_c.join("skins/stable")).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        assert!(
            !Path::new(&name)
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tmp")),
            "No leftover .tmp file: {name}"
        );
    }
}

// TC-13 (`FR-05`, `D-03`, `#4`): Separates Tier-2 warnings (vanished/empty skin) from Tier-1 fatal
// errors (mid-flight `OsuProcessRunning`, Cancel mid-`export_skins_step`) rolling back `.partial/`.
#[test]
fn tc13_export_separates_tier2_warnings_from_tier1_destination_io_and_process_guard_rollback() {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("stable");
    let good_dir = stable_root.join("Skins").join("GoodSkin");
    let vanish_dir = stable_root.join("Skins").join("VanishSkin");
    fs::create_dir_all(&good_dir).unwrap();
    fs::create_dir_all(&vanish_dir).unwrap();
    fs::write(good_dir.join("cursor.png"), b"good").unwrap();
    fs::write(vanish_dir.join("cursor.png"), b"vanish").unwrap();

    let mut conn = open_memory_db();
    let scanned = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Stable,
        &stable_root,
        None,
        &|_, _, _| Ok(()),
    )
    .unwrap();
    let ids: Vec<String> = scanned.iter().map(|s| s.id.clone()).collect();
    let settings = AppSettings {
        osu_stable_dir: Some(stable_root.to_string_lossy().to_string()),
        ..AppSettings::default()
    };

    // (a) Vanished source folder -> Tier-2 warning, GoodSkin commits
    fs::remove_dir_all(&vanish_dir).unwrap();
    let out_a = temp.path().join("out_a");
    fs::create_dir_all(&out_a).unwrap();
    let res_a = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &skin_export_request(&out_a, ClientSourceType::Stable, ids.clone(), false),
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        None,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(res_a.summary.total_skins, 1);
    assert_eq!(res_a.warnings.len(), 1);

    // (b) Mid-flight OsuProcessRunning triggered on 2nd guard call (at export_skins_step entry)
    let out_b = temp.path().join("out_b");
    fs::create_dir_all(&out_b).unwrap();
    let calls = AtomicUsize::new(0);
    let err_b = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &skin_export_request(&out_b, ClientSourceType::Stable, ids.clone(), false),
        &[],
        &AtomicBool::new(false),
        &move |_, _, _| {
            if calls.fetch_add(1, Ordering::SeqCst) >= 1 {
                Err(FsError::OsuProcessRunning {
                    process_name: "osu!.exe".to_string(),
                })
            } else {
                Ok(())
            }
        },
        None,
        &mut |_| {},
    )
    .unwrap_err();
    assert_eq!(err_b.code, ErrorCode::OsuProcessRunning);
    assert!(
        fs::read_dir(&out_b).unwrap().next().is_none(),
        "Mid-flight OsuProcessRunning must clean up .partial/ and publish no manifest"
    );

    // (c) Cancel flag set mid-export_skins_step (after 1st skin, before 2nd skin) -> aborts and cleans .partial/
    let good_dir_2 = stable_root.join("Skins").join("GoodSkin2");
    fs::create_dir_all(&good_dir_2).unwrap();
    fs::write(good_dir_2.join("cursor.png"), b"good2").unwrap();
    let two_scanned = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Stable,
        &stable_root,
        None,
        &|_, _, _| Ok(()),
    )
    .unwrap();
    let two_ids: Vec<String> = two_scanned.iter().map(|s| s.id.clone()).collect();
    assert_eq!(two_ids.len(), 2);

    let out_c = temp.path().join("out_c");
    fs::create_dir_all(&out_c).unwrap();
    let cancel = AtomicBool::new(false);
    let err_c = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &skin_export_request(&out_c, ClientSourceType::Stable, two_ids.clone(), false),
        &[],
        &cancel,
        &|_, _, _| Ok(()),
        None,
        &mut |p| {
            if p.stage == "skins" && p.current == 1 {
                cancel.store(true, Ordering::SeqCst);
            }
        },
    )
    .unwrap_err();
    assert_eq!(err_c.code, ErrorCode::Cancelled);
    assert!(fs::read_dir(&out_c).unwrap().next().is_none());

    // (d) Pipeline-level Tier-1 DestinationIo: block `<partial_root>/skins` with a regular file after `prepare`
    // -> export_skins_step must return Tier-1 IoError (NOT warning), roll back `.partial/`, and publish no manifest.
    let out_d = temp.path().join("out_d");
    fs::create_dir_all(&out_d).unwrap();
    let out_d_for_cb = out_d.clone();
    let err_d = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &skin_export_request(&out_d, ClientSourceType::Stable, two_ids, false),
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        None,
        &mut |p| {
            if p.stage == "prepare" {
                if let Ok(entries) = fs::read_dir(&out_d_for_cb) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.is_dir() && p.to_string_lossy().ends_with(".partial") {
                            let _ = fs::write(p.join("skins"), b"block_skins_dir");
                        }
                    }
                }
            }
        },
    )
    .unwrap_err();
    assert_eq!(err_d.code, ErrorCode::IoError);
    assert!(
        fs::read_dir(&out_d).unwrap().next().is_none(),
        "Pipeline-level DestinationIo must clean up .partial/ and publish no manifest"
    );
}

// TC-14 (`FR-04`, `#10`, `NOTE-XPLAT`): Dual-target Restore:
// (a) Stable restore into lowercase `skins/` (`Skip` vs `Overwrite` against pre-existing,
//     same-manifest sibling disambiguation `(lazer)`/`(2)`, and manifestless `skins/{lazer,stable}/*.osk` skipping `LazerOnly`).
// (b) Lazer `stage_lazer_restore` copying `skins/{lazer,stable}/*.osk` without touching `client.realm`
//     or overwriting pre-existing `.osk` files already on disk in `<staging>/Skins/`.
#[test]
fn tc14_dual_target_restore_handles_stable_same_manifest_collisions_manifestless_lazer_skip_and_lazer_staging_disk_collisions(
) {
    let temp = tempdir().unwrap();

    // Build 3 test .osk archives: Stable Universal, Lazer PartialStable, and LazerOnly (ArgonSkin)
    let src_s = temp.path().join("src_s");
    let src_l = temp.path().join("src_l");
    let src_argon = temp.path().join("src_argon");
    fs::create_dir_all(&src_s).unwrap();
    fs::create_dir_all(&src_l).unwrap();
    fs::create_dir_all(&src_argon).unwrap();
    fs::write(src_s.join("skin.ini"), b"[General]\nName: WhiteCat\n").unwrap();
    fs::write(src_s.join("cursor.png"), b"stable_v").unwrap();
    fs::write(src_l.join("skin.ini"), b"[General]\nName: WhiteCat\n").unwrap();
    fs::write(src_l.join("cursor.png"), b"lazer_v").unwrap();
    fs::write(src_l.join("MainHUDComponents.json"), b"{}").unwrap();
    fs::write(src_argon.join("skin.ini"), b"[General]\nName: ArgonMod\n").unwrap();
    fs::write(
        src_argon.join("skininfo.json"),
        br#"{"InstantiationInfo":"osu.Game.Skinning.ArgonSkin, osu.Game"}"#,
    )
    .unwrap();

    let bundle_dir = temp.path().join("bundle");
    fs::create_dir_all(bundle_dir.join("skins/stable")).unwrap();
    fs::create_dir_all(bundle_dir.join("skins/lazer")).unwrap();
    let _ = package_skin_osk(&src_s, &bundle_dir.join("skins/stable/WhiteCat.osk")).unwrap();
    let _ = package_skin_osk(&src_l, &bundle_dir.join("skins/lazer/WhiteCat.osk")).unwrap();
    let _ = package_skin_osk(&src_argon, &bundle_dir.join("skins/lazer/ArgonMod.osk")).unwrap();

    assert_eq!(
        classify_osk_archive_for_stable(&bundle_dir.join("skins/lazer/ArgonMod.osk")).unwrap(),
        SkinClassification::LazerOnly
    );

    // (a1) Manifest-backed Stable restore with 2 same-named siblings into lowercase `skins/`
    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: "2026-12-26T00:00:00Z".to_string(),
        source_client: ClientSourceType::Hybrid,
        metadata: BackupSummaryMetadata::default(),
        sets: Vec::new(),
        collections: Vec::new(),
        skins: vec![
            BbakSkinItem {
                id: "s1".to_string(),
                name: "WhiteCat".to_string(),
                creator: "A".to_string(),
                classification: SkinClassification::Universal,
                bundled_osk_file: "skins/stable/WhiteCat.osk".to_string(),
                file_count: 2,
                total_bytes: 100,
                source: Some(ClientSourceType::Stable),
            },
            BbakSkinItem {
                id: "l1".to_string(),
                name: "WhiteCat".to_string(),
                creator: "B".to_string(),
                classification: SkinClassification::PartialStable,
                bundled_osk_file: "skins/lazer/WhiteCat.osk".to_string(),
                file_count: 3,
                total_bytes: 120,
                source: Some(ClientSourceType::Lazer),
            },
            BbakSkinItem {
                id: "l2".to_string(),
                name: "ArgonMod".to_string(),
                creator: "C".to_string(),
                classification: SkinClassification::LazerOnly,
                bundled_osk_file: "skins/lazer/ArgonMod.osk".to_string(),
                file_count: 2,
                total_bytes: 90,
                source: Some(ClientSourceType::Lazer),
            },
        ],
        scores: Vec::new(),
        pinned_dependencies: Vec::new(),
    };
    fs::write(
        bundle_dir.join("manifest.bbak"),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();

    let stable_target_skip = temp.path().join("stable_target_skip");
    let lower_skins_skip = stable_target_skip.join("skins");
    fs::create_dir_all(lower_skins_skip.join("WhiteCat")).unwrap();
    fs::write(
        lower_skins_skip.join("WhiteCat/cursor.png"),
        b"pre_existing_user_skin",
    )
    .unwrap();
    let opts_skip = RestoreExecutionOptions {
        restore_beatmaps: false,
        restore_skins: true,
        restore_scores: false,
        restore_collections: false,
        skin_conflict_policy: SkinConflictPolicy::Skip,
        ..Default::default()
    };
    let res_skip =
        restore_stable_installation(&bundle_dir, &stable_target_skip, &opts_skip, |_, _, _| {})
            .unwrap();
    assert_eq!(res_skip.skins_restored, 1);
    assert_eq!(res_skip.skins_skipped, 2);
    assert_eq!(
        fs::read(lower_skins_skip.join("WhiteCat/cursor.png")).unwrap(),
        b"pre_existing_user_skin",
        "Skip policy must preserve pre-existing WhiteCat folder"
    );
    assert_eq!(
        fs::read(lower_skins_skip.join("WhiteCat (lazer)/cursor.png")).unwrap(),
        b"lazer_v"
    );

    let stable_target = temp.path().join("stable_target");
    let lower_skins = stable_target.join("skins");
    fs::create_dir_all(lower_skins.join("WhiteCat")).unwrap();
    fs::write(
        lower_skins.join("WhiteCat/cursor.png"),
        b"pre_existing_user_skin",
    )
    .unwrap();
    let opts = RestoreExecutionOptions {
        restore_beatmaps: false,
        restore_skins: true,
        restore_scores: false,
        restore_collections: false,
        skin_conflict_policy: SkinConflictPolicy::Overwrite,
        ..Default::default()
    };
    let res =
        restore_stable_installation(&bundle_dir, &stable_target, &opts, |_, _, _| {}).unwrap();
    assert_eq!(res.skins_restored, 2);
    assert_eq!(res.skins_skipped, 1);
    assert_eq!(
        fs::read(lower_skins.join("WhiteCat/cursor.png")).unwrap(),
        b"stable_v"
    );
    assert_eq!(
        fs::read(lower_skins.join("WhiteCat (lazer)/cursor.png")).unwrap(),
        b"lazer_v"
    );
    assert!(!lower_skins.join("ArgonMod").exists());

    // (a2) Manifestless structured fallback skips LazerOnly & restores both skins/{lazer,stable}
    fs::remove_file(bundle_dir.join("manifest.bbak")).unwrap();
    let stable_target_2 = temp.path().join("stable_target_manifestless");
    fs::create_dir_all(stable_target_2.join("skins")).unwrap();
    let res2 =
        restore_stable_installation(&bundle_dir, &stable_target_2, &opts, |_, _, _| {}).unwrap();
    assert_eq!(res2.skins_restored, 2);
    assert_eq!(res2.skins_skipped, 1);
    assert!(!stable_target_2.join("skins/ArgonMod").exists());

    // (b) Lazer staging: pre-existing WhiteCat.osk on disk must NOT be overwritten
    let staging_dir = temp.path().join("lazer_staging");
    fs::create_dir_all(staging_dir.join("Skins")).unwrap();
    fs::write(staging_dir.join("Skins/WhiteCat.osk"), b"pre_existing_osk").unwrap();
    let staged = stage_lazer_restore(&bundle_dir, &staging_dir, &opts, |_, _, _| {}).unwrap();
    assert_eq!(staged.staged_skins.len(), 3);
    assert_eq!(
        fs::read(staging_dir.join("Skins/WhiteCat.osk")).unwrap(),
        b"pre_existing_osk",
        "stage_lazer_restore must never overwrite pre-existing .osk files on disk"
    );
    assert!(!staging_dir.join("client.realm").exists());
}

// TC-15 (`FR-04`, `FR-05`): Comprehensive Process Guard across scan, sync, export (including
// Hybrid with ONLY Stable or ONLY Lazer running vs single-source isolation), and Stable restore
// vs Lazer staging without mutating SQLite cache or `Skins/`.
#[test]
fn tc15_process_guard_enforces_client_scope_across_scan_sync_export_hybrid_single_running_and_restore_without_side_effects(
) {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("stable");
    let stable_skin = stable_root.join("Skins").join("S1");
    fs::create_dir_all(&stable_skin).unwrap();
    fs::write(stable_skin.join("cursor.png"), b"s1").unwrap();

    let lazer_root = temp.path().join("lazer");
    fs::create_dir_all(&lazer_root).unwrap();
    let blob = write_lazer_blob(&lazer_root, b"l1");
    let reader = MockLazerReader::with_skins(vec![LazerSkin {
        id: "aaaaaaaa-0000-0000-0000-000000000015".to_string(),
        name: "L1".to_string(),
        creator: "L".to_string(),
        instantiation_info: String::new(),
        hash: "h15".to_string(),
        protected: false,
        delete_pending: false,
        files: vec![LazerNamedFile {
            filename: "cursor.png".to_string(),
            file_hash: blob,
        }],
    }]);

    let mut conn = open_memory_db();
    let seed = SkinRecord {
        id: "stable:seed:KeepMe".to_string(),
        name: "KeepMe".to_string(),
        creator: "Seed".to_string(),
        source: ClientSourceType::Stable,
        classification: SkinClassification::Universal,
        file_count: 1,
        total_bytes: 10,
        folder_or_hash_path: stable_skin.to_string_lossy().to_string(),
        is_protected: false,
        delete_pending: false,
        normalized_name: "keepme".to_string(),
        content_fingerprint: None,
    };
    replace_skins_by_source(
        &mut conn,
        ClientSourceType::Stable,
        std::slice::from_ref(&seed),
    )
    .unwrap();

    let only_stable_running = |client: ClientSourceType, _s: Option<&Path>, _l: Option<&Path>| {
        if matches!(client, ClientSourceType::Stable | ClientSourceType::Hybrid) {
            Err(FsError::OsuProcessRunning {
                process_name: "osu!.exe".to_string(),
            })
        } else {
            Ok(())
        }
    };
    let only_lazer_running = |client: ClientSourceType, _s: Option<&Path>, _l: Option<&Path>| {
        if matches!(client, ClientSourceType::Lazer | ClientSourceType::Hybrid) {
            Err(FsError::OsuProcessRunning {
                process_name: "osu-lazer".to_string(),
            })
        } else {
            Ok(())
        }
    };

    // (a) Scan & Sync blocked when target client is running, leaving SQLite cache untouched
    assert_eq!(
        scan_skins_with_lazer_reader(
            &mut conn,
            ClientSourceType::Stable,
            &stable_root,
            None,
            &only_stable_running,
        )
        .unwrap_err()
        .code,
        ErrorCode::OsuProcessRunning
    );
    assert_eq!(
        ingest_stable_db_with_guard(
            &mut conn,
            &stable_root,
            empty_stable_db(),
            &only_stable_running,
        )
        .unwrap_err()
        .code,
        ErrorCode::OsuProcessRunning
    );
    assert_eq!(
        sync_lazer_with_reader_and_guard(&mut conn, &lazer_root, &reader, &only_lazer_running)
            .unwrap_err()
            .code,
        ErrorCode::OsuProcessRunning
    );
    assert_eq!(get_all_skins(&conn).unwrap(), vec![seed]);

    // (b) Hybrid export blocked when ONLY Stable OR ONLY Lazer is running; single-source export succeeds when OTHER runs
    let settings = AppSettings {
        osu_stable_dir: Some(stable_root.to_string_lossy().to_string()),
        osu_lazer_dir: Some(lazer_root.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    let out_hybrid = temp.path().join("out_hybrid");
    fs::create_dir_all(&out_hybrid).unwrap();
    let guards: [&ProcessGuardFn; 2] = [&only_stable_running, &only_lazer_running];
    for guard in guards {
        let err = execute_unified_backup_with_lazer_reader(
            &mut conn,
            &settings,
            &skin_export_request(&out_hybrid, ClientSourceType::Hybrid, Vec::new(), false),
            &[],
            &AtomicBool::new(false),
            guard,
            Some(&reader),
            &mut |_| {},
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::OsuProcessRunning);
        assert!(fs::read_dir(&out_hybrid).unwrap().next().is_none());
    }

    let out_stable_ok = temp.path().join("out_stable_ok");
    fs::create_dir_all(&out_stable_ok).unwrap();
    assert!(execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &skin_export_request(&out_stable_ok, ClientSourceType::Stable, Vec::new(), false),
        &[],
        &AtomicBool::new(false),
        &only_lazer_running,
        Some(&reader),
        &mut |_| {},
    )
    .is_ok());

    // (c) Stable restore rejected when Stable running without mutating target `Skins/`
    let restore_target = temp.path().join("restore_target");
    fs::create_dir_all(restore_target.join("Skins")).unwrap();
    let restore_err = restore_stable_installation_with_guard(
        &out_stable_ok,
        &restore_target,
        &RestoreExecutionOptions::default(),
        |_| {
            Err(FsError::OsuProcessRunning {
                process_name: "osu!.exe".to_string(),
            })
        },
        |_, _, _| {},
    );
    assert!(matches!(
        restore_err,
        Err(OsuDbError::Fs(FsError::OsuProcessRunning { .. }))
    ));
    assert!(fs::read_dir(restore_target.join("Skins"))
        .unwrap()
        .next()
        .is_none());
}

// TC-22 (`FR-02`, `FR-04`, `FR-05`): A newly invalid Lazer entry must not
// be omitted from the live fingerprint and cause the healthy Stable copy to be lost.
#[test]
fn tc22_invalid_lazer_entry_preserves_selected_stable_copy() {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("stable");
    let skin_dir = stable_root.join("Skins/WhiteCat");
    fs::create_dir_all(&skin_dir).unwrap();
    let ini = b"[General]\nName: WhiteCat\n";
    fs::write(skin_dir.join("skin.ini"), ini).unwrap();
    fs::write(skin_dir.join("cursor.png"), b"cursor").unwrap();
    let lazer_root = temp.path().join("lazer");
    let ini_hash = write_lazer_blob(&lazer_root, ini);
    let cursor_hash = write_lazer_blob(&lazer_root, b"cursor");
    let healthy = LazerSkin {
        id: "aaaaaaaa-0000-0000-0000-000000000022".to_string(),
        name: "WhiteCat".to_string(),
        creator: "Author".to_string(),
        instantiation_info: "LegacySkin".to_string(),
        hash: "skin_hash".to_string(),
        protected: false,
        delete_pending: false,
        files: vec![
            LazerNamedFile {
                filename: "skin.ini".to_string(),
                file_hash: ini_hash,
            },
            LazerNamedFile {
                filename: "cursor.png".to_string(),
                file_hash: cursor_hash.clone(),
            },
        ],
    };
    let mut conn = open_memory_db();
    let stable = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Stable,
        &stable_root,
        None,
        &|_, _, _| Ok(()),
    )
    .unwrap();
    let initial_reader = MockLazerReader::with_skins(vec![healthy.clone()]);
    let lazer = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Lazer,
        &lazer_root,
        Some(&initial_reader),
        &|_, _, _| Ok(()),
    )
    .unwrap();
    assert!(stable[0].content_fingerprint.is_some());
    assert_eq!(stable[0].content_fingerprint, lazer[0].content_fingerprint);

    let mut invalid = healthy;
    invalid.files.push(LazerNamedFile {
        filename: "../outside.png".to_string(),
        file_hash: cursor_hash,
    });
    let bad_reader = MockLazerReader::with_skins(vec![invalid.clone()]);
    let live = bb_osu_db::build_lazer_skin_records(&lazer_root, vec![invalid]).unwrap();
    let settings = AppSettings {
        osu_stable_dir: Some(stable_root.to_string_lossy().to_string()),
        osu_lazer_dir: Some(lazer_root.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    let out = temp.path().join("out");
    fs::create_dir_all(&out).unwrap();
    let result = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &skin_export_request(
            &out,
            ClientSourceType::Hybrid,
            vec![stable[0].id.clone(), lazer[0].id.clone()],
            true,
        ),
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&bad_reader),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(
        result.summary.total_skins, 1,
        "The valid Stable copy must survive"
    );
    let manifest: BbakManifestV3 = serde_json::from_str(
        &fs::read_to_string(Path::new(&result.summary.output_path).join("manifest.bbak")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest.skins[0].source, Some(ClientSourceType::Stable));
    assert!(result
        .warnings
        .iter()
        .any(|w| w.source == ClientSourceType::Lazer));
    assert_eq!(
        live[0].content_fingerprint, None,
        "Invalid entries must disable merging"
    );
}

// TC-23 (`FR-04`): Overwrite must not follow a pre-existing skin directory link.
#[cfg(any(unix, windows))]
#[test]
fn tc23_restore_never_writes_through_existing_skin_link() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("skin.ini"), b"[General]\nName: WhiteCat\n").unwrap();
    fs::write(source.join("cursor.png"), b"backup").unwrap();
    let bundle = temp.path().join("bundle");
    fs::create_dir_all(bundle.join("skins/stable")).unwrap();
    package_skin_osk(&source, &bundle.join("skins/stable/WhiteCat.osk")).unwrap();
    let target = temp.path().join("target");
    let outside = temp.path().join("outside");
    fs::create_dir_all(target.join("Skins")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("cursor.png"), b"user data").unwrap();
    let link = target.join("Skins").join("WhiteCat");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    #[cfg(windows)]
    {
        let out = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(out.status.success(), "junction creation failed: {out:?}");
    }
    let options = RestoreExecutionOptions {
        restore_beatmaps: false,
        restore_skins: true,
        restore_scores: false,
        restore_collections: false,
        skin_conflict_policy: SkinConflictPolicy::Overwrite,
        ..Default::default()
    };
    let result = restore_stable_installation_with_guard(
        &bundle,
        &target,
        &options,
        |_| Ok(()),
        |_, _, _| {},
    );
    assert_eq!(fs::read(outside.join("cursor.png")).unwrap(), b"user data");
    assert!(!outside.join("skin.ini").exists());
    assert!(
        result.is_err() || result.unwrap().skins_skipped > 0,
        "Unsafe destination must be rejected"
    );
}

// TC-24 (`FR-04`, atomic writes): A pre-existing sibling temporary file is not owned by
// this export and must survive both successful exports and source failures.
#[test]
fn tc24_lazer_export_preserves_unrelated_temp_files_and_existing_target_on_failure() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("lazer");
    let hash = write_lazer_blob(&root, b"cursor");
    let mut skin = LazerSkin {
        id: "aaaaaaaa-0000-0000-0000-000000000024".to_string(),
        name: "WhiteCat".to_string(),
        creator: "Author".to_string(),
        instantiation_info: "LegacySkin".to_string(),
        hash: "skin_hash".to_string(),
        protected: false,
        delete_pending: false,
        files: vec![LazerNamedFile {
            filename: "cursor.png".to_string(),
            file_hash: hash,
        }],
    };
    let dest = temp.path().join("WhiteCat.osk");
    let unrelated_tmp = temp.path().join("WhiteCat.osk.tmp");
    fs::write(&unrelated_tmp, b"unrelated data").unwrap();
    bb_osu_db::lazer_export::export_lazer_skin_osk_to_path(&root, &skin, &dest).unwrap();
    assert_eq!(fs::read(&unrelated_tmp).unwrap(), b"unrelated data");
    let original = fs::read(&dest).unwrap();
    skin.files[0].file_hash =
        "0000000000000000000000000000000000000000000000000000000000000000".to_string();
    assert!(bb_osu_db::lazer_export::export_lazer_skin_osk_to_path(&root, &skin, &dest).is_err());
    assert_eq!(fs::read(&dest).unwrap(), original);
    assert_eq!(fs::read(&unrelated_tmp).unwrap(), b"unrelated data");
}

// TC-29 bundle coverage: A missing blob must produce a warning and leave only
// the healthy skin in the manifest. The unit test covers deletion at open time.
#[test]
fn tc29_missing_lazer_blob_is_omitted_from_bundle_manifest() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("lazer");
    let output = temp.path().join("out");
    fs::create_dir_all(&output).unwrap();
    let ini = write_lazer_blob(&root, b"[General]\nName: Test\n");
    let good_hash = write_lazer_blob(&root, b"good cursor");
    let bad_hash = write_lazer_blob(&root, b"removed cursor");
    let make_skin = |id: &str, name: &str, hash: String| LazerSkin {
        id: id.into(),
        name: name.into(),
        creator: "Author".into(),
        instantiation_info: "LegacySkin".into(),
        hash: "skin".into(),
        protected: false,
        delete_pending: false,
        files: vec![
            LazerNamedFile {
                filename: "skin.ini".into(),
                file_hash: ini.clone(),
            },
            LazerNamedFile {
                filename: "cursor.png".into(),
                file_hash: hash,
            },
        ],
    };
    let reader = MockLazerReader::with_skins(vec![
        make_skin("aaaaaaaa-0000-0000-0000-000000000001", "Good", good_hash),
        make_skin(
            "bbbbbbbb-0000-0000-0000-000000000002",
            "Bad",
            bad_hash.clone(),
        ),
    ]);
    let mut conn = open_memory_db();
    let records = scan_skins_with_lazer_reader(
        &mut conn,
        ClientSourceType::Lazer,
        &root,
        Some(&reader),
        &|_, _, _| Ok(()),
    )
    .unwrap();
    assert_eq!(records.len(), 2);
    let ids = records.iter().map(|record| record.id.clone()).collect();
    let settings = AppSettings {
        osu_lazer_dir: Some(root.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    let missing = root
        .join("files")
        .join(&bad_hash[0..1])
        .join(&bad_hash[0..2])
        .join(&bad_hash);
    let mut removed = false;
    let result = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &skin_export_request(&output, ClientSourceType::Lazer, ids, false),
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&reader),
        &mut |progress| {
            if progress.stage == "skins" && progress.current == 1 && !removed {
                fs::remove_file(&missing).unwrap();
                removed = true;
            }
        },
    )
    .unwrap();
    assert!(removed);
    assert_eq!(result.summary.total_skins, 1);
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning.kind == BackupObjectKind::Skin && warning.display_name == "Bad"));
    let bundle = Path::new(&result.summary.output_path);
    let manifest: BbakManifestV3 =
        serde_json::from_str(&fs::read_to_string(bundle.join("manifest.bbak")).unwrap()).unwrap();
    assert_eq!(manifest.skins.len(), 1);
    assert!(bundle.join("skins/lazer/Good.osk").is_file());
    assert!(!bundle.join("skins/lazer/Bad.osk").exists());
    assert!(fs::read_dir(bundle.join("skins/lazer"))
        .unwrap()
        .all(|entry| entry
            .unwrap()
            .path()
            .extension()
            .is_some_and(|ext| ext == "osk")));
}
