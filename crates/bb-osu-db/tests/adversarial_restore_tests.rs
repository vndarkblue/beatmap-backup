#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::cast_possible_truncation
)]

use bb_core::models::backup::{
    BackupSummaryMetadata, BbakBeatmapItem, BbakCollectionItem, BbakManifestV3, BbakScoreItem,
    BbakSetItemV3, BbakSkinItem, ClientSourceType, DependencyPinReason, PinnedDependencyItem,
};
use bb_core::models::restore::{
    CollectionMergeMode, RestoreExecutionOptions, ScoreMergePolicy, SkinConflictPolicy,
};
use bb_core::models::skin::SkinClassification;
use bb_fs::{
    dispatch_lazer_cli_import, is_osu_process_running, stage_lazer_restore, FsError, PathGuardError,
};
use bb_osu_db::{
    compute_osu_md5, inspect_restore_bundle_logic, read_stable_collections, read_stable_db_header,
    read_stable_scores_db, restore_stable_installation, write_osu_string, OsuDbError,
};
use byteorder::{LittleEndian, WriteBytesExt};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

// =========================================================================
// Helpers for Adversarial Test Setup
// =========================================================================

fn create_mock_osk(
    osk_path: &Path,
    skin_name: &str,
    version_str: &str,
    extra_file: Option<(&str, &[u8])>,
) {
    let file = File::create(osk_path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("skin.ini", options).unwrap();
    let ini = format!("[General]\nName: {skin_name}\nAuthor: TestAuthor\nVersion: {version_str}\n");
    zip.write_all(ini.as_bytes()).unwrap();

    if let Some((name, data)) = extra_file {
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

fn create_mock_osz(osz_path: &Path, title: &str) {
    let file = File::create(osz_path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    let osu_file = format!("{title} - Test.osu");
    zip.start_file(&osu_file, options).unwrap();
    let content = format!("osu file format v14\n\n[General]\nTitle:{title}\n");
    zip.write_all(content.as_bytes()).unwrap();
    zip.finish().unwrap();
}

fn create_mock_osr(osr_path: &Path, beatmap_md5: &str, player: &str, replay_hash: &str) {
    let mut bytes = Vec::new();
    bytes.write_u8(0).unwrap(); // play_mode standard
    bytes.write_i32::<LittleEndian>(20_200_101).unwrap(); // version
    write_osu_string(&mut bytes, beatmap_md5);
    write_osu_string(&mut bytes, player);
    write_osu_string(&mut bytes, replay_hash);
    bytes.write_i16::<LittleEndian>(300).unwrap(); // c300
    bytes.write_i16::<LittleEndian>(0).unwrap(); // c100
    bytes.write_i16::<LittleEndian>(0).unwrap(); // c50
    bytes.write_i16::<LittleEndian>(50).unwrap(); // geki
    bytes.write_i16::<LittleEndian>(0).unwrap(); // katu
    bytes.write_i16::<LittleEndian>(0).unwrap(); // miss
    bytes.write_i32::<LittleEndian>(1_000_000).unwrap(); // total_score
    bytes.write_i16::<LittleEndian>(500).unwrap(); // max_combo
    bytes.write_u8(1).unwrap(); // perfect
    bytes.write_i32::<LittleEndian>(0).unwrap(); // mods
    write_osu_string(&mut bytes, ""); // hp_graph
    bytes
        .write_i64::<LittleEndian>(638_000_000_000_000_000)
        .unwrap(); // date_ticks

    // Dummy compressed LZMA replay data (4 bytes)
    bytes.write_i32::<LittleEndian>(4).unwrap();
    bytes.extend_from_slice(&[0x01, 0x02, 0x03, 0x04]);

    // Online score id
    bytes.write_i64::<LittleEndian>(123_456_789).unwrap();

    fs::write(osr_path, bytes).unwrap();
}

// =========================================================================
// 1a. dispatch_lazer_cli_import Validation & Security
// =========================================================================

#[test]
fn test_adversarial_dispatch_lazer_cli_import_executable_security() {
    let temp = tempdir().unwrap();

    // 1. Non-existent executable path
    let non_existent_exe = temp.path().join("does_not_exist_osu!.exe");
    let dummy_osz = temp.path().join("test.osz");
    fs::write(&dummy_osz, b"dummy").unwrap();

    let err =
        dispatch_lazer_cli_import(&non_existent_exe, std::slice::from_ref(&dummy_osz)).unwrap_err();
    assert!(
        matches!(err, FsError::Io(ref io_err) if io_err.kind() == std::io::ErrorKind::NotFound),
        "Expected Io::NotFound for missing exe, got: {err:?}"
    );

    // 2. Directory with allowed executable name (not a file)
    let dir_exe = temp.path().join("osu!.exe");
    fs::create_dir(&dir_exe).unwrap();
    let err2 = dispatch_lazer_cli_import(&dir_exe, std::slice::from_ref(&dummy_osz)).unwrap_err();
    assert!(
        matches!(err2, FsError::Io(ref io_err) if io_err.kind() == std::io::ErrorKind::NotFound),
        "Expected Io::NotFound for directory named osu!.exe, got: {err2:?}"
    );

    // 3. Dangerous & Unauthorized Executable Names
    let dangerous_names = [
        "cmd.exe",
        "powershell.exe",
        "bad_app.exe",
        "sh",
        "bash",
        "python.exe",
        "calc.exe",
        "osu!.exe.bat",
        "osu!.exe.lnk",
        "malicious_osu.exe",
        "osu_lazer.cmd",
        "exploit.vbs",
    ];

    for name in &dangerous_names {
        let fake_exe = temp.path().join(name);
        fs::write(&fake_exe, b"malicious binary payload").unwrap();

        let res = dispatch_lazer_cli_import(&fake_exe, std::slice::from_ref(&dummy_osz));
        match res {
            Err(FsError::InvalidExecutable(msg)) => {
                assert!(
                    msg.contains("not an authorized osu! executable")
                        || msg.contains("Empty or invalid"),
                    "Expected unauthorized message for '{name}', got: {msg}"
                );
            }
            other => panic!("Expected FsError::InvalidExecutable for '{name}', got: {other:?}"),
        }
    }

    // 4. Disallowed File Extensions Passed for Import
    let valid_named_exe = temp.path().join("osu.exe");
    fs::write(&valid_named_exe, b"dummy binary").unwrap();

    let disallowed_files = [
        "script.bat",
        "payload.ps1",
        "run.sh",
        "macro.vbs",
        "hack.dll",
        "readme.txt",
        "data.json",
        "image.png",
        "binary_no_ext",
    ];

    for file_name in &disallowed_files {
        let file_path = temp.path().join(file_name);
        fs::write(&file_path, b"test content").unwrap();

        let res = dispatch_lazer_cli_import(&valid_named_exe, std::slice::from_ref(&file_path));
        match res {
            Err(FsError::PathGuard(PathGuardError::DisallowedFileType)) => {
                // PASS: correctly blocked before process spawning
            }
            other => panic!("Expected DisallowedFileType for file '{file_name}', got: {other:?}"),
        }
    }

    // 5. Non-existent file passed with valid extension
    let missing_file = temp.path().join("missing.osz");
    let res_missing =
        dispatch_lazer_cli_import(&valid_named_exe, std::slice::from_ref(&missing_file));
    assert!(
        matches!(res_missing, Err(FsError::Io(ref io_err)) if io_err.kind() == std::io::ErrorKind::NotFound),
        "Expected Io::NotFound for missing file, got: {res_missing:?}"
    );
}

// =========================================================================
// 1b. restore_stable_installation Process Locking Guard
// =========================================================================

#[test]
#[cfg(windows)]
fn test_adversarial_restore_stable_process_locking_guard() {
    let temp_env = tempdir().unwrap();
    let stable_root = temp_env.path();

    let temp_bundle = tempdir().unwrap();
    let bundle_dir = temp_bundle.path();

    // Create minimal valid bundle manifest
    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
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

    let options = RestoreExecutionOptions::default();

    // Baseline: When osu! is not running, process check succeeds
    let baseline_check = is_osu_process_running(Some(stable_root)).unwrap();
    assert!(
        !baseline_check.running,
        "Baseline check should report running=false"
    );

    // Adversarial empirical test: Copy a Windows system executable (cmd.exe) to <stable_root>/osu!.exe
    // and launch it with a sleep command.
    let comspec =
        std::env::var("COMSPEC").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".to_string());
    let fake_osu_exe = stable_root.join("osu!.exe");
    fs::copy(&comspec, &fake_osu_exe).expect("Failed to copy cmd.exe to mock osu!.exe");

    // Spawn mock osu!.exe process that sleeps for 10 seconds
    let mut child = std::process::Command::new(&fake_osu_exe)
        .args(["/C", "ping", "127.0.0.1", "-n", "10"])
        .spawn()
        .expect("Failed to spawn mock osu!.exe process");

    // Allow process to register in OS table
    std::thread::sleep(std::time::Duration::from_millis(300));

    // Verify is_osu_process_running accurately detects it
    let active_check = is_osu_process_running(Some(stable_root)).unwrap();
    assert!(
        active_check.running,
        "Expected is_osu_process_running to detect mock osu!.exe"
    );
    assert_eq!(
        active_check.process_name.as_deref().unwrap_or(""),
        "osu!.exe"
    );

    // Test restore_stable_installation: MUST REJECT immediately with OsuProcessRunning error
    let restore_attempt =
        restore_stable_installation(bundle_dir, stable_root, &options, |_, _, _| {});
    match restore_attempt {
        Err(
            OsuDbError::Fs(FsError::OsuProcessRunning { process_name })
            | OsuDbError::OsuProcessRunning { process_name },
        ) => {
            assert_eq!(process_name, "osu!.exe");
        }
        other => {
            panic!("Expected OsuProcessRunning error while osu!.exe is running, got: {other:?}")
        }
    }

    // F-02 caller guards on binary DB readers must also reject while osu!.exe is running.
    for guard_res in [
        read_stable_db_header(stable_root.join("osu!.db"), true).map(|_| ()),
        read_stable_collections(stable_root.join("collection.db"), true).map(|_| ()),
        read_stable_scores_db(stable_root.join("scores.db"), true).map(|_| ()),
        read_stable_scores_db(Path::new("scores.db"), true).map(|_| ()),
    ] {
        assert!(
            matches!(
                guard_res,
                Err(OsuDbError::Fs(FsError::OsuProcessRunning { .. })
                    | OsuDbError::OsuProcessRunning { .. })
            ),
            "Expected OsuProcessRunning from F-02 DB guard caller, got: {guard_res:?}"
        );
    }

    // Terminate mock process
    let _ = child.kill();
    let _ = child.wait();
    std::thread::sleep(std::time::Duration::from_millis(200));

    // Clean up mock executable
    let _ = fs::remove_file(&fake_osu_exe);

    // Verify: After termination, restore_stable_installation proceeds past process locking guard
    let restore_after =
        restore_stable_installation(bundle_dir, stable_root, &options, |_, _, _| {});
    assert!(
        restore_after.is_ok(),
        "Expected restore_stable_installation to succeed after process termination"
    );
}

// =========================================================================
// 1c. Skin Conflict Policy: Skip vs Overwrite & Lazer-Only Defense
// =========================================================================

#[test]
fn test_adversarial_skin_conflict_policies() {
    let temp_env = tempdir().unwrap();
    let stable_root = temp_env.path();
    let skins_target = stable_root.join("Skins");

    // 1. Setup pre-existing skin in target directory
    let skin_name = "ChallengerSkin";
    let target_skin_dir = skins_target.join(skin_name);
    fs::create_dir_all(&target_skin_dir).unwrap();

    let existing_ini = target_skin_dir.join("skin.ini");
    fs::write(
        &existing_ini,
        b"[General]\nName: ChallengerSkin\nAuthor: OldAuthor\nVersion: 1.0\n",
    )
    .unwrap();
    let canary_file = target_skin_dir.join("existing_canary.txt");
    fs::write(&canary_file, b"CANARY_PRESERVED").unwrap();

    // 2. Setup bundle with updated skin package
    let temp_bundle = tempdir().unwrap();
    let bundle_dir = temp_bundle.path();
    let bundle_skins_dir = bundle_dir.join("skins");
    fs::create_dir_all(&bundle_skins_dir).unwrap();

    let osk_file = bundle_skins_dir.join("ChallengerSkin.osk");
    create_mock_osk(
        &osk_file,
        skin_name,
        "2.0",
        Some(("new_payload.txt", b"NEW_SKIN_PAYLOAD")),
    );

    // Also add a Lazer-Only skin to the manifest
    let lazer_only_osk = bundle_skins_dir.join("LazerOnlySkin.osk");
    create_mock_osk(&lazer_only_osk, "LazerOnlySkin", "lazer", None);

    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![],
        collections: vec![],
        skins: vec![
            BbakSkinItem {
                id: "skin-1".to_string(),
                name: skin_name.to_string(),
                creator: "NewAuthor".to_string(),
                classification: SkinClassification::Universal,
                bundled_osk_file: "skins/ChallengerSkin.osk".to_string(),
                file_count: 2,
                total_bytes: 500,
                source: None,
            },
            BbakSkinItem {
                id: "skin-2".to_string(),
                name: "LazerOnlySkin".to_string(),
                creator: "LazerAuthor".to_string(),
                classification: SkinClassification::LazerOnly,
                bundled_osk_file: "skins/LazerOnlySkin.osk".to_string(),
                file_count: 1,
                total_bytes: 250,
                source: None,
            },
        ],
        scores: vec![],
        pinned_dependencies: vec![],
    };
    fs::write(
        bundle_dir.join("manifest.bbak"),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();

    // ---------------------------------------------------------------------
    // Subtest A: Policy = Skip
    // ---------------------------------------------------------------------
    let skip_options = RestoreExecutionOptions {
        restore_skins: true,
        skin_conflict_policy: SkinConflictPolicy::Skip,
        ..Default::default()
    };

    let res_skip =
        restore_stable_installation(bundle_dir, stable_root, &skip_options, |_, _, _| {}).unwrap();

    // Skin 1 skipped due to conflict, Skin 2 skipped due to LazerOnly
    assert_eq!(res_skip.skins_skipped, 2);
    assert_eq!(res_skip.skins_restored, 0);

    // Verify existing skin files were NOT touched or overwritten
    let ini_after_skip = fs::read_to_string(&existing_ini).unwrap();
    assert!(ini_after_skip.contains("Version: 1.0"));
    assert!(canary_file.exists());
    assert!(!target_skin_dir.join("new_payload.txt").exists());

    // ---------------------------------------------------------------------
    // Subtest B: Policy = Overwrite
    // ---------------------------------------------------------------------
    let overwrite_options = RestoreExecutionOptions {
        restore_skins: true,
        skin_conflict_policy: SkinConflictPolicy::Overwrite,
        ..Default::default()
    };

    let res_overwrite =
        restore_stable_installation(bundle_dir, stable_root, &overwrite_options, |_, _, _| {})
            .unwrap();

    // Skin 1 restored/overwritten, Skin 2 still skipped because it is LazerOnly
    assert_eq!(res_overwrite.skins_restored, 1);
    assert_eq!(res_overwrite.skins_skipped, 1);

    // Verify skin.ini was overwritten with Version: 2.0
    let ini_after_overwrite = fs::read_to_string(&existing_ini).unwrap();
    assert!(ini_after_overwrite.contains("Version: 2.0"));
    assert!(target_skin_dir.join("new_payload.txt").exists());

    // Verify LazerOnly skin directory was NEVER created in stable
    assert!(!skins_target.join("LazerOnlySkin").exists());
}

// =========================================================================
// 1d. Replay Quarantine & Diagnostic Report (Chốt chặn 2)
// =========================================================================

#[test]
fn test_adversarial_replay_quarantine_and_diagnostic_report() {
    let temp_env = tempdir().unwrap();
    let stable_root = temp_env.path();

    // 1. Copy real golden osu!.db to stable_root
    let golden_osu_db = Path::new(r"D:\coding\osu resources\osu!.db");
    if !golden_osu_db.exists() {
        println!("Golden osu!.db not found at expected path, skipping test");
        return;
    }
    fs::copy(golden_osu_db, stable_root.join("osu!.db")).unwrap();

    // MD5 present in golden osu!.db
    let valid_installed_md5 = "983a6860be7943e42248d9725c9cf127";
    // Unresolvable missing MD5 not in golden osu!.db
    let missing_unresolvable_md5 = "deadbeef000000000000000000000000";

    // 2. Setup bundle with 2 scores: 1 valid and 1 orphan
    let temp_bundle = tempdir().unwrap();
    let bundle_dir = temp_bundle.path();
    let replays_dir = bundle_dir.join("replays");
    fs::create_dir_all(&replays_dir).unwrap();

    let valid_osr_file = replays_dir.join("valid_replay.osr");
    create_mock_osr(
        &valid_osr_file,
        valid_installed_md5,
        "PlayerOne",
        "hash_valid_replay_12345",
    );

    let orphan_osr_file = replays_dir.join("orphan_replay.osr");
    create_mock_osr(
        &orphan_osr_file,
        missing_unresolvable_md5,
        "PlayerTwo",
        "hash_orphan_replay_67890",
    );

    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![],
        collections: vec![],
        skins: vec![],
        scores: vec![
            BbakScoreItem {
                id: "score-1".to_string(),
                beatmap_md5: valid_installed_md5.to_string(),
                beatmap_online_id: 101,
                beatmap_set_id: 1,
                beatmap_set_uuid: None,
                ruleset_id: 0,
                player_name: "PlayerOne".to_string(),
                total_score: 1_000_000,
                max_combo: 500,
                accuracy: 100.0,
                rank: "S".to_string(),
                date: "2026-10-28T00:00:00Z".to_string(),
                date_ticks: 0,
                mods: 0,
                mods_json: None,
                replay_hash: "hash_valid_replay_12345".to_string(),
                bundled_osr_file: Some("replays/valid_replay.osr".to_string()),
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
            },
            BbakScoreItem {
                id: "score-2".to_string(),
                beatmap_md5: missing_unresolvable_md5.to_string(),
                beatmap_online_id: 0,
                beatmap_set_id: 0,
                beatmap_set_uuid: None,
                ruleset_id: 0,
                player_name: "PlayerTwo".to_string(),
                total_score: 500_000,
                max_combo: 200,
                accuracy: 95.0,
                rank: "A".to_string(),
                date: "2026-10-28T00:00:00Z".to_string(),
                date_ticks: 0,
                mods: 0,
                mods_json: None,
                replay_hash: "hash_orphan_replay_67890".to_string(),
                bundled_osr_file: Some("replays/orphan_replay.osr".to_string()),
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
            },
        ],
        pinned_dependencies: vec![],
    };
    fs::write(
        bundle_dir.join("manifest.bbak"),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();

    let options = RestoreExecutionOptions {
        restore_scores: true,
        score_merge_policy: ScoreMergePolicy::SmartMergeDeduplicate,
        ..Default::default()
    };

    let res = restore_stable_installation(bundle_dir, stable_root, &options, |_, _, _| {}).unwrap();

    // Verify counts: 1 restored, 1 quarantined
    assert_eq!(res.replays_restored, 1);
    assert_eq!(res.replays_quarantined, 1);
    assert_eq!(res.scores_restored, 1);

    // Verify valid replay placed in <stable_root>/Data/r/<replay_hash>.osr
    let data_r = stable_root.join("Data").join("r");
    assert!(data_r.join("hash_valid_replay_12345.osr").exists());
    assert!(!data_r.join("hash_orphan_replay_67890.osr").exists());

    // Verify quarantined replay placed in <stable_root>/Orphaned_Replays/
    let orphaned_dir = stable_root.join("Orphaned_Replays");
    assert!(orphaned_dir.exists());
    assert!(orphaned_dir.join("orphan_replay.osr").exists());

    // Verify structured JSON diagnostic report
    assert!(res.orphaned_report_path.is_some());
    let report_path = PathBuf::from(res.orphaned_report_path.unwrap());
    assert!(report_path.is_file());

    let report_content = fs::read_to_string(&report_path).unwrap();
    let report_json: serde_json::Value = serde_json::from_str(&report_content).unwrap();
    assert_eq!(report_json["totalOrphans"], 1);

    let quarantined_list = report_json["orphanedReplays"].as_array().unwrap();
    assert_eq!(quarantined_list.len(), 1);
    assert_eq!(
        quarantined_list[0]["missingBeatmapMd5"],
        missing_unresolvable_md5
    );

    // Verify scores.db: valid score is present, orphaned score is absent!
    let scores_file = stable_root.join("scores.db");
    let target_scores_db = read_stable_scores_db(&scores_file, false).unwrap();
    assert!(target_scores_db
        .scores_by_beatmap
        .contains_key(valid_installed_md5));
    assert!(!target_scores_db
        .scores_by_beatmap
        .contains_key(missing_unresolvable_md5));
}

// =========================================================================
// 1e. Lazer Staging & Strict Realm Read-Only Invariant
// =========================================================================

#[test]
fn test_adversarial_lazer_staging_and_realm_read_only_invariant() {
    let temp_bundle = tempdir().unwrap();
    let bundle_dir = temp_bundle.path();

    // Create bundle items
    let beatmaps_dir = bundle_dir.join("beatmaps");
    let skins_dir = bundle_dir.join("skins");
    let replays_dir = bundle_dir.join("replays");
    let collections_dir = bundle_dir.join("collections");
    fs::create_dir_all(&beatmaps_dir).unwrap();
    fs::create_dir_all(&skins_dir).unwrap();
    fs::create_dir_all(&replays_dir).unwrap();
    fs::create_dir_all(&collections_dir).unwrap();

    create_mock_osz(&beatmaps_dir.join("map1.osz"), "Beatmap 1");
    create_mock_osk(&skins_dir.join("skin1.osk"), "Skin 1", "2.0", None);
    create_mock_osr(&replays_dir.join("rep1.osr"), "md5_1", "Player", "hash_1");
    fs::write(collections_dir.join("collection.db"), b"MOCK_COLLECTION_DB").unwrap();

    let temp_staging = tempdir().unwrap();
    let staging_dir = temp_staging.path();

    // Adversarial canary: simulate an existing client.realm in the target directory
    let canary_realm = staging_dir.join("client.realm");
    let canary_bytes = b"REALM_READ_ONLY_CANARY_DO_NOT_TOUCH_OR_OVERWRITE";
    fs::write(&canary_realm, canary_bytes).unwrap();

    let options = RestoreExecutionOptions {
        restore_beatmaps: true,
        restore_skins: true,
        restore_scores: true,
        restore_collections: true,
        ..Default::default()
    };

    let mut progress_count = 0;
    let res = stage_lazer_restore(bundle_dir, staging_dir, &options, |_stage, _cur, _tot| {
        progress_count += 1;
    })
    .unwrap();

    // 1. Verify all 4 required subdirectories were created
    let beatmaps_staging = staging_dir.join("Beatmaps");
    let skins_staging = staging_dir.join("Skins");
    let replays_staging = staging_dir.join("Replays");
    let collections_staging = staging_dir.join("Collections");

    assert!(beatmaps_staging.is_dir());
    assert!(skins_staging.is_dir());
    assert!(replays_staging.is_dir());
    assert!(collections_staging.is_dir());

    // 2. Verify files were properly staged
    assert!(beatmaps_staging.join("map1.osz").is_file());
    assert!(skins_staging.join("skin1.osk").is_file());
    assert!(replays_staging.join("rep1.osr").is_file());
    assert!(collections_staging.join("collection.db").is_file());

    assert_eq!(res.staged_beatmaps.len(), 1);
    assert_eq!(res.staged_skins.len(), 1);
    assert_eq!(res.staged_replays.len(), 1);
    assert!(res.staged_collection_path.is_some());
    assert_eq!(res.total_files, 4);
    assert!(progress_count >= 4);

    // 3. Strictly Verify Realm Read-Only Invariant:
    // client.realm content must be 100% UNTOUCHED
    let realm_content_after = fs::read(&canary_realm).unwrap();
    assert_eq!(
        realm_content_after, canary_bytes,
        "VIOLATION: client.realm was modified during Lazer staging!"
    );

    // No temporary realm files or locks were created
    assert!(!staging_dir.join("client.realm.lock").exists());
    assert!(!staging_dir.join("client.realm.note").exists());

    // 4. Test with clean empty staging directory: client.realm is NEVER created
    let temp_empty_staging = tempdir().unwrap();
    let empty_staging = temp_empty_staging.path();
    let _ = stage_lazer_restore(bundle_dir, empty_staging, &options, |_, _, _| {}).unwrap();
    assert!(
        !empty_staging.join("client.realm").exists(),
        "VIOLATION: stage_lazer_restore created client.realm!"
    );
}

// =========================================================================
// 1f. Score Deduplication & Collection Merge Modes
// =========================================================================

#[test]
fn test_adversarial_score_smart_deduplication_and_collection_merges() {
    let temp_env = tempdir().unwrap();
    let stable_root = temp_env.path();

    // Copy golden osu!.db so beatmap is recognized as installed and safe to restore
    let golden_osu_db = Path::new(r"D:\coding\osu resources\osu!.db");
    if !golden_osu_db.exists() {
        println!("Golden osu!.db not found at expected path, skipping test");
        return;
    }
    fs::copy(golden_osu_db, stable_root.join("osu!.db")).unwrap();

    let temp_bundle = tempdir().unwrap();
    let bundle_dir = temp_bundle.path();

    // MD5 present in golden osu!.db
    let installed_md5 = "983a6860be7943e42248d9725c9cf127";

    // Create manifest with 1 score and 1 collection
    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![],
        collections: vec![BbakCollectionItem {
            name: "Favorites".to_string(),
            source: None,
            md5_list: vec!["md5_a".to_string(), "md5_b".to_string()],
        }],
        skins: vec![],
        scores: vec![BbakScoreItem {
            id: "score-1".to_string(),
            beatmap_md5: installed_md5.to_string(),
            beatmap_online_id: 101,
            beatmap_set_id: 1,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "DedupPlayer".to_string(),
            total_score: 999_000,
            max_combo: 400,
            accuracy: 99.5,
            rank: "S".to_string(),
            date: "2026-10-28T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 1 << 3,
            mods_json: None,
            replay_hash: "unique_replay_hash_111".to_string(),
            bundled_osr_file: None,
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

    // First restoration: inserts score and collection
    let options1 = RestoreExecutionOptions {
        restore_scores: true,
        score_merge_policy: ScoreMergePolicy::SmartMergeDeduplicate,
        restore_collections: true,
        collection_merge_mode: CollectionMergeMode::Union,
        ..Default::default()
    };
    let res1 =
        restore_stable_installation(bundle_dir, stable_root, &options1, |_, _, _| {}).unwrap();
    assert_eq!(res1.scores_restored, 1);
    assert_eq!(res1.scores_deduplicated, 0);
    assert_eq!(res1.collections_restored, 1);

    // Second restoration of identical bundle: smart deduplication must trigger!
    let res2 =
        restore_stable_installation(bundle_dir, stable_root, &options1, |_, _, _| {}).unwrap();
    assert_eq!(
        res2.scores_restored, 0,
        "Duplicate score should not be re-inserted"
    );
    assert_eq!(
        res2.scores_deduplicated, 1,
        "Expected score to be counted as deduplicated"
    );

    // Verify .bak files were created
    assert!(stable_root.join("scores.db.bak").exists());
    assert!(stable_root.join("collection.db.bak").exists());
}

// =========================================================================
// 1g. Bundled .osz Extraction + Replay Pinning without Pre-existing osu!.db
// =========================================================================

#[test]
fn test_adversarial_bundled_osz_extraction_satisfies_chot_chan_2() {
    let temp_env = tempdir().unwrap();
    let stable_root = temp_env.path();

    let temp_bundle = tempdir().unwrap();
    let bundle_dir = temp_bundle.path();
    let beatmaps_dir = bundle_dir.join("beatmaps");
    let replays_dir = bundle_dir.join("replays");
    fs::create_dir_all(&beatmaps_dir).unwrap();
    fs::create_dir_all(&replays_dir).unwrap();

    // Create a real .osz zip containing a .osu file and compute its exact MD5
    let osu_content = b"osu file format v14\n\n[General]\nAudioFilename: audio.mp3\n\n[Metadata]\nTitle:Custom Trainer Map\nArtist:Camellia\nCreator:Mapper\nVersion:Insane 1.2x (180bpm)\nBeatmapID:0\nBeatmapSetID:-1\n";
    let computed_md5 = compute_osu_md5(osu_content);

    let osz_path = beatmaps_dir.join("custom_trainer_map.osz");
    {
        let file = File::create(&osz_path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        zip.start_file(
            "Camellia - Custom Trainer Map (Mapper) [Insane 1.2x].osu",
            options,
        )
        .unwrap();
        zip.write_all(osu_content).unwrap();
        zip.finish().unwrap();
    }

    let osr_path = replays_dir.join("trainer_replay.osr");
    create_mock_osr(
        &osr_path,
        &computed_md5,
        "TrainerPlayer",
        "trainer_replay_hash_999",
    );

    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![BbakSetItemV3 {
            id: -1,
            artist: "Camellia".to_string(),
            title: "Custom Trainer Map".to_string(),
            creator: "Mapper".to_string(),
            folder_name: Some("Custom Trainer Map".to_string()),
            bundled_osz_file: Some("beatmaps/custom_trainer_map.osz".to_string()),
            beatmaps: vec![BbakBeatmapItem {
                md5: computed_md5.clone(),
                diff_name: "Insane 1.2x (180bpm)".to_string(),
                mode: 0,
                online_id: 0,
                star_rating: 6.5,
            }],
        }],
        collections: vec![],
        skins: vec![],
        scores: vec![BbakScoreItem {
            id: "score-trainer".to_string(),
            beatmap_md5: computed_md5.clone(),
            beatmap_online_id: 0,
            beatmap_set_id: -1,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "TrainerPlayer".to_string(),
            total_score: 1_000_000,
            max_combo: 500,
            accuracy: 100.0,
            rank: "X".to_string(),
            date: "2026-10-28T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "trainer_replay_hash_999".to_string(),
            bundled_osr_file: Some("replays/trainer_replay.osr".to_string()),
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
            beatmap_md5: computed_md5.clone(),
            beatmap_set_id: -1,
            beatmap_title: Some("Custom Trainer Map".to_string()),
            diff_name: Some("Insane 1.2x (180bpm)".to_string()),
            reason: DependencyPinReason::TrainerDiff,
            bundled_osz_file: Some("beatmaps/custom_trainer_map.osz".to_string()),
            online_resolved: false,
        }],
    };
    fs::write(
        bundle_dir.join("manifest.bbak"),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();

    // 1. Inspect bundle on fresh stable_root (no osu!.db yet):
    // Since the .osz is bundled in the backup, Chốt chặn 2 inspection must recognize it as safe!
    let inspection =
        inspect_restore_bundle_logic(bundle_dir, ClientSourceType::Stable, stable_root).unwrap();
    assert_eq!(inspection.step1.bundled_osz_count, 1);
    assert_eq!(inspection.step2.replays_safe, 1);
    assert_eq!(inspection.step2.replays_missing_md5, 0);

    // 2. Execute restore: Step 3 extracts .osz into Songs/, Step 5 scans Songs/ and restores replay!
    let options = RestoreExecutionOptions {
        restore_beatmaps: true,
        restore_scores: true,
        score_merge_policy: ScoreMergePolicy::SmartMergeDeduplicate,
        ..Default::default()
    };
    let res = restore_stable_installation(bundle_dir, stable_root, &options, |_, _, _| {}).unwrap();
    assert_eq!(res.beatmaps_restored, 1);
    assert_eq!(res.replays_restored, 1);
    assert_eq!(res.replays_quarantined, 0);
    assert_eq!(res.scores_restored, 1);

    // Verify replay exists under both {replay_hash}.osr and {beatmap_md5}-{file_time}.osr
    let data_r = stable_root.join("Data").join("r");
    assert!(data_r.join("trainer_replay_hash_999.osr").is_file());
    let expected_file_time = 638_000_000_000_000_000_i64 - 504_911_232_000_000_000_i64;
    assert!(data_r
        .join(format!("{computed_md5}-{expected_file_time}.osr"))
        .is_file());
}

// =========================================================================
// 1h. Adversarial Manifest Path Traversal Defense (Red Line #3)
// =========================================================================

#[test]
fn test_adversarial_manifest_path_traversal_blocked() {
    let root_temp = tempdir().unwrap();
    let outside_dir = root_temp.path().join("outside_secret");
    let bundle_dir = root_temp.path().join("bundle");
    let stable_root = root_temp.path().join("stable_target");
    fs::create_dir_all(&outside_dir).unwrap();
    fs::create_dir_all(&bundle_dir).unwrap();
    fs::create_dir_all(&stable_root).unwrap();

    // Create secret files outside bundle_dir
    let outside_osk = outside_dir.join("secret_skin.osk");
    create_mock_osk(&outside_osk, "SecretSkin", "1.0", None);

    let outside_osr = outside_dir.join("secret_replay.osr");
    create_mock_osr(&outside_osr, "deadbeef", "Hacker", "evil_hash");

    // Craft a malicious manifest attempting "../outside_secret/..." traversal
    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        source_client: ClientSourceType::Stable,
        metadata: BackupSummaryMetadata::default(),
        sets: vec![],
        collections: vec![],
        skins: vec![BbakSkinItem {
            id: "evil-skin".to_string(),
            name: "../../EvilSkinTraversal".to_string(),
            creator: "Attacker".to_string(),
            classification: SkinClassification::Universal,
            bundled_osk_file: "../outside_secret/secret_skin.osk".to_string(),
            file_count: 1,
            total_bytes: 100,
            source: None,
        }],
        scores: vec![BbakScoreItem {
            id: "evil-score".to_string(),
            beatmap_md5: "deadbeef".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Attacker".to_string(),
            total_score: 100,
            max_combo: 10,
            accuracy: 50.0,
            rank: "D".to_string(),
            date: "2026-10-28T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "../../evil_hash".to_string(),
            bundled_osr_file: Some("../outside_secret/secret_replay.osr".to_string()),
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
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();

    let options = RestoreExecutionOptions {
        restore_skins: true,
        restore_scores: true,
        ..Default::default()
    };

    let res =
        restore_stable_installation(&bundle_dir, &stable_root, &options, |_, _, _| {}).unwrap();

    // Because bundled_osk_file and bundled_osr_file point outside bundle_dir,
    // resolve_safe_child_path MUST reject them!
    assert_eq!(res.skins_restored, 0);
    assert_eq!(res.skins_skipped, 1);
    assert_eq!(res.replays_quarantined, 0);
    assert!(!stable_root
        .join("Orphaned_Replays")
        .join("secret_replay.osr")
        .exists());
}

// =========================================================================
// 1i. All ScoreMergePolicy & CollectionMergeMode Variants
// =========================================================================

#[test]
fn test_all_score_merge_policies_and_collection_merge_modes() {
    let temp_env = tempdir().unwrap();
    let stable_root = temp_env.path();

    let songs_dir = stable_root.join("Songs").join("MapFolder");
    fs::create_dir_all(&songs_dir).unwrap();
    let osu_bytes = b"osu file format v14\n[Metadata]\nTitle:PolicyTest\n";
    let md5_hex = compute_osu_md5(osu_bytes);
    fs::write(songs_dir.join("diff.osu"), osu_bytes).unwrap();

    let temp_bundle = tempdir().unwrap();
    let bundle_dir = temp_bundle.path();

    let make_manifest =
        |score_val: i64, replay_hash: &str, coll_md5s: Vec<String>| BbakManifestV3 {
            format_version: 3,
            app_version: "0.1.0".to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
            source_client: ClientSourceType::Stable,
            metadata: BackupSummaryMetadata::default(),
            sets: vec![],
            collections: vec![BbakCollectionItem {
                name: "Stream Practice".to_string(),
                source: None,
                md5_list: coll_md5s,
            }],
            skins: vec![],
            scores: vec![BbakScoreItem {
                id: "s1".to_string(),
                beatmap_md5: md5_hex.clone(),
                beatmap_online_id: 1,
                beatmap_set_id: 1,
                beatmap_set_uuid: None,
                ruleset_id: 0,
                player_name: "Tester".to_string(),
                total_score: score_val,
                max_combo: 200,
                accuracy: 99.0,
                rank: "S".to_string(),
                date: "2026-10-28T00:00:00Z".to_string(),
                date_ticks: 0,
                mods: 0,
                mods_json: None,
                replay_hash: replay_hash.to_string(),
                bundled_osr_file: None,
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

    // 1. Initial restore: 1 score (500_000, hash_1), Collection ["md5_1"]
    let m1 = make_manifest(500_000, "hash_1", vec!["md5_1".to_string()]);
    fs::write(
        bundle_dir.join("manifest.bbak"),
        serde_json::to_string(&m1).unwrap(),
    )
    .unwrap();

    let res1 = restore_stable_installation(
        bundle_dir,
        stable_root,
        &RestoreExecutionOptions {
            restore_scores: true,
            score_merge_policy: ScoreMergePolicy::KeepAll,
            restore_collections: true,
            collection_merge_mode: CollectionMergeMode::Union,
            ..Default::default()
        },
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!(res1.scores_restored, 1);
    assert_eq!(res1.collections_restored, 1);

    // 2. KeepAll: restoring identical score again appends a second entry
    let res_keep_all = restore_stable_installation(
        bundle_dir,
        stable_root,
        &RestoreExecutionOptions {
            restore_scores: true,
            score_merge_policy: ScoreMergePolicy::KeepAll,
            restore_collections: true,
            collection_merge_mode: CollectionMergeMode::TargetOverride,
            ..Default::default()
        },
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!(res_keep_all.scores_restored, 1);
    assert_eq!(
        res_keep_all.collections_restored, 0,
        "TargetOverride must not overwrite existing collection"
    );

    // 3. OverwriteExisting + SourceOnly: replaces existing scores for that beatmap and replaces collection MD5s
    let m2 = make_manifest(900_000, "hash_2", vec!["md5_replaced".to_string()]);
    fs::write(
        bundle_dir.join("manifest.bbak"),
        serde_json::to_string(&m2).unwrap(),
    )
    .unwrap();

    let res_overwrite = restore_stable_installation(
        bundle_dir,
        stable_root,
        &RestoreExecutionOptions {
            restore_scores: true,
            score_merge_policy: ScoreMergePolicy::OverwriteExisting,
            restore_collections: true,
            collection_merge_mode: CollectionMergeMode::SourceOnly,
            ..Default::default()
        },
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!(res_overwrite.scores_restored, 1);
    assert_eq!(res_overwrite.collections_restored, 1);

    let scores_db = read_stable_scores_db(stable_root.join("scores.db"), false).unwrap();
    let entries = &scores_db.scores_by_beatmap[&md5_hex];
    assert_eq!(
        entries.len(),
        1,
        "OverwriteExisting should clear old scores and leave only the new one"
    );
    assert_eq!(entries[0].total_score, 900_000);

    let coll_db = read_stable_collections(stable_root.join("collection.db"), false).unwrap();
    assert_eq!(coll_db.collections.len(), 1);
    assert_eq!(coll_db.collections[0].beatmap_md5s, vec!["md5_replaced"]);
}
