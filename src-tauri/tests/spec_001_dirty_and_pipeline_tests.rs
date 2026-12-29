//! Spec `001-backup-core-pipeline` — Locked Acceptance & Safety Test Suite (Group C: `TC-11` → `TC-16`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_core::error::ErrorCode;
use bb_core::models::backup::{
    BackupObjectKind, BackupOutputTarget, BbakManifestV3, ClientSourceType, UnifiedBackupRequest,
};
use bb_core::models::beatmap::{BeatmapRecord, BeatmapSetRecord, BeatmapSource, GameMode};
use bb_core::models::download::{DownloadStatus, MirrorId, QueueItem};
use bb_core::models::settings::AppSettings;
use bb_core::models::system::ShellOpenTarget;
use bb_core::status::BeatmapStatus;
use bb_fs::FsError;
use bb_osu_db::collection_db::{
    serialize_collection_db, StableCollection, StableCollectionDatabase,
};
use bb_sqlite::{init_database, register_normalize_function, upsert_beatmapsets};
use beatmap_backup_tauri::commands::database::{
    is_client_source_dirty, record_client_sync_fingerprint,
};
use beatmap_backup_tauri::commands::multi_backup::execute_unified_backup;
use beatmap_backup_tauri::commands::system::build_shell_open_command;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Writes a valid 0-beatmap `osu!.db` binary file (`version = 20250108`).
fn write_minimal_stable_osu_db(path: &Path) {
    let mut bytes = Vec::with_capacity(32);
    bytes.extend_from_slice(&20_250_108_i32.to_le_bytes()); // version
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // folder_count
    bytes.push(1_u8); // account_unlocked = true
    bytes.extend_from_slice(&0_i64.to_le_bytes()); // unlock_date
    bytes.push(0x00_u8); // empty username osu string
    bytes.extend_from_slice(&0_i32.to_le_bytes()); // num_beatmaps = 0
    bytes.extend_from_slice(&4_i32.to_le_bytes()); // permissions
    fs::write(path, bytes).unwrap();
}

fn open_test_db(path: &Path) -> rusqlite::Connection {
    let conn = rusqlite::Connection::open(path).unwrap();
    register_normalize_function(&conn).unwrap();
    init_database(&conn).unwrap();
    conn
}

fn default_manifest_request(target: BackupOutputTarget) -> UnifiedBackupRequest {
    UnifiedBackupRequest {
        target,
        source_client: ClientSourceType::Stable,
        include_beatmaps: true,
        backup_online_ids: true,
        backup_local_beatmaps: false,
        package_all_beatmaps: false,
        backup_selected_map_replays: false,
        include_orphaned_and_exported_replays: false,
        selected_set_ids: None,
        selected_skin_ids: None,
        merge_duplicate_skins: false,
        include_collections: false,
        filter_beatmaps_by_collections: false,
        merge_collection_names: true,
        selected_collection_keys: None,
    }
}

fn sample_set_record(id: i64, artist: &str, title: &str, folder_name: &str) -> BeatmapSetRecord {
    BeatmapSetRecord {
        id,
        title: title.to_string(),
        title_unicode: title.to_string(),
        artist: artist.to_string(),
        artist_unicode: artist.to_string(),
        creator: "Mapper".to_string(),
        source: String::new(),
        tags: String::new(),
        status: if id > 0 {
            BeatmapStatus::Ranked
        } else {
            BeatmapStatus::Unranked
        },
        bpm: 180.0,
        folder_name: folder_name.to_string(),
        audio_filename: "audio.mp3".to_string(),
        background_file: String::new(),
        preview_time: 0,
        has_video: false,
        has_storyboard: false,
        last_updated: String::new(),
        added_at: 0,
        data_source: BeatmapSource::OsuDb,
        lazer_uuid: None,
        search_text: String::new(),
        disk_size_bytes: None,
    }
}

fn sample_beatmap_record(md5: &str, id: i64, set_id: i64, diff: &str) -> BeatmapRecord {
    BeatmapRecord {
        md5: md5.to_string(),
        id,
        beatmapset_id: set_id,
        version: diff.to_string(),
        mode: GameMode::Osu,
        stars: 5.5,
        ar: 9.2,
        cs: 4.0,
        hp: 6.0,
        od: 8.5,
        bpm: 180.0,
        min_bpm: 180.0,
        max_bpm: 180.0,
        total_length: 120,
        hit_length: 110,
        total_duration_ms: Some(120_000),
        playable_duration_ms: None,
        drain_duration_ms: Some(110_000),
        circles: 200,
        sliders: 100,
        spinners: 2,
        max_combo: Some(450),
        osu_filename: format!("map_{md5}.osu"),
        status: if id > 0 {
            BeatmapStatus::Ranked
        } else {
            BeatmapStatus::Unranked
        },
        played: true,
        last_played: 0,
        highest_grade: None,
        data_source: BeatmapSource::OsuDb,
        is_locally_modified: false,
    }
}

// TC-11 (`FR-05`, `BUG-04`): Dirty tracker detects `osu!.db` / `collection.db` changes, flips `is_dirty = true`,
// emits `stage == "sync"` during `execute_unified_backup`, and refreshes SQLite before exporting.
#[test]
fn tc11_dirty_tracker_detects_file_mutation_and_triggers_pre_backup_sync() {
    let temp = tempfile::tempdir().unwrap();
    let stable_dir = temp.path().join("osu_stable");
    fs::create_dir_all(stable_dir.join("Songs")).unwrap();

    write_minimal_stable_osu_db(&stable_dir.join("osu!.db"));
    let initial_colls = StableCollectionDatabase {
        version: 20_250_108,
        collections: vec![StableCollection {
            name: "Warmup".to_string(),
            beatmap_md5s: vec!["11111111111111111111111111111111".to_string()],
        }],
    };
    fs::write(
        stable_dir.join("collection.db"),
        serialize_collection_db(&initial_colls).unwrap(),
    )
    .unwrap();

    let mut conn = open_test_db(&temp.path().join("test.db"));
    let settings = AppSettings {
        osu_stable_dir: Some(stable_dir.to_string_lossy().to_string()),
        ..AppSettings::default()
    };

    // Never synced -> must report dirty
    assert!(is_client_source_dirty(
        &conn,
        ClientSourceType::Stable,
        &settings
    ));

    // Record fingerprint -> clean
    record_client_sync_fingerprint(&conn, ClientSourceType::Stable, &settings).unwrap();
    assert!(!is_client_source_dirty(
        &conn,
        ClientSourceType::Stable,
        &settings
    ));

    // Mutate collection.db on disk (adds second collection -> size changes)
    let updated_colls = StableCollectionDatabase {
        version: 20_250_108,
        collections: vec![
            StableCollection {
                name: "Warmup".to_string(),
                beatmap_md5s: vec!["11111111111111111111111111111111".to_string()],
            },
            StableCollection {
                name: "StreamPractice".to_string(),
                beatmap_md5s: vec!["22222222222222222222222222222222".to_string()],
            },
        ],
    };
    fs::write(
        stable_dir.join("collection.db"),
        serialize_collection_db(&updated_colls).unwrap(),
    )
    .unwrap();

    assert!(is_client_source_dirty(
        &conn,
        ClientSourceType::Stable,
        &settings
    ));

    let out_bbak = temp.path().join("synced_backup.bbak");
    let mut req = default_manifest_request(BackupOutputTarget::SingleManifestFile {
        file_path: out_bbak.to_string_lossy().to_string(),
    });
    req.include_collections = true;

    let cancel_flag = AtomicBool::new(false);
    let mut observed_stages = Vec::new();
    let res = execute_unified_backup(
        &mut conn,
        &settings,
        &req,
        &[],
        &cancel_flag,
        &|_, _, _| Ok(()),
        &mut |p| observed_stages.push(p.stage),
    )
    .unwrap();

    assert!(
        observed_stages.iter().any(|s| s == "sync"),
        "Expected progress stream to emit stage='sync', got: {observed_stages:?}"
    );
    assert_eq!(res.auto_synced_sources, vec![ClientSourceType::Stable]);
    assert!(!is_client_source_dirty(
        &conn,
        ClientSourceType::Stable,
        &settings
    ));

    let manifest: BbakManifestV3 = serde_json::from_slice(&fs::read(&out_bbak).unwrap()).unwrap();
    let coll_names: Vec<&str> = manifest
        .collections
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert!(coll_names.contains(&"StreamPractice"));
}

// TC-12 (`FR-04`, `BUG-02`): Pipeline blocks ALL backup modes (`SingleManifestFile` and `DirectoryBundle`)
// with `ErrorCode::OsuProcessRunning` before creating any output file or `.partial` folder.
#[test]
fn tc12_pipeline_blocks_all_backup_modes_when_target_osu_client_is_running() {
    let temp = tempfile::tempdir().unwrap();
    let mut conn = open_test_db(&temp.path().join("test.db"));
    let settings = AppSettings {
        osu_stable_dir: Some(temp.path().to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    let cancel_flag = AtomicBool::new(false);

    let running_guard = |_: ClientSourceType, _: Option<&Path>, _: Option<&Path>| {
        Err(FsError::OsuProcessRunning {
            process_name: "osu!".to_string(),
        })
    };

    // 1. SingleManifestFile mode
    let target_file = temp.path().join("should_not_exist.bbak");
    let req_single = default_manifest_request(BackupOutputTarget::SingleManifestFile {
        file_path: target_file.to_string_lossy().to_string(),
    });
    let err_single = execute_unified_backup(
        &mut conn,
        &settings,
        &req_single,
        &[],
        &cancel_flag,
        &running_guard,
        &mut |_| {},
    )
    .unwrap_err();
    assert_eq!(err_single.code, ErrorCode::OsuProcessRunning);
    assert!(!target_file.exists());

    // 2. DirectoryBundle mode
    let bundle_parent = temp.path().join("bundle_out");
    fs::create_dir_all(&bundle_parent).unwrap();
    let mut req_bundle = default_manifest_request(BackupOutputTarget::DirectoryBundle {
        parent_directory: bundle_parent.to_string_lossy().to_string(),
    });
    req_bundle.backup_local_beatmaps = true;

    let err_bundle = execute_unified_backup(
        &mut conn,
        &settings,
        &req_bundle,
        &[],
        &cancel_flag,
        &running_guard,
        &mut |_| {},
    )
    .unwrap_err();
    assert_eq!(err_bundle.code, ErrorCode::OsuProcessRunning);
    assert_eq!(fs::read_dir(&bundle_parent).unwrap().count(), 0);
}

// TC-13 (`FR-01`): `SingleManifestFile` atomically writes `.bbak` v3 and enriches uninstalled `selected_set_ids`
// from download queue fallback items (supporting `exportFailedBackup`).
#[test]
fn tc13_single_manifest_target_writes_atomic_v3_bbak_with_queue_fallback() {
    let temp = tempfile::tempdir().unwrap();
    let stable_dir = temp.path().join("stable");
    fs::create_dir_all(&stable_dir).unwrap();
    write_minimal_stable_osu_db(&stable_dir.join("osu!.db"));

    let mut conn = open_test_db(&temp.path().join("test.db"));
    let settings = AppSettings {
        osu_stable_dir: Some(stable_dir.to_string_lossy().to_string()),
        ..AppSettings::default()
    };

    let sets = vec![sample_set_record(
        1001,
        "xi",
        "Freedom Dive",
        "1001 xi - Freedom Dive",
    )];
    let maps = vec![sample_beatmap_record(
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        10_001,
        1001,
        "FOUR DIMENSIONS",
    )];
    upsert_beatmapsets(&mut conn, &sets, &maps).unwrap();
    record_client_sync_fingerprint(&conn, ClientSourceType::Stable, &settings).unwrap();

    let queue_items = vec![QueueItem {
        beatmapset_id: 2002,
        title: "Exit This Earth's Atomosphere".to_string(),
        artist: "Camellia".to_string(),
        creator: "rrtyui".to_string(),
        status: DownloadStatus::Failed,
        progress: 0.0,
        bytes_downloaded: 0,
        total_bytes: 0,
        speed_bytes_per_sec: 0,
        current_mirror: Some(MirrorId::Catboy),
        retries: 3,
        error_message: Some("HTTP 404".to_string()),
        queued_at: 1_700_000_000,
        file_name: None,
        file_path: None,
        last_used_mirror: None,
    }];

    let out_dir = temp.path().join("single_out");
    fs::create_dir_all(&out_dir).unwrap();
    let target_file = out_dir.join("failed_and_installed.bbak");

    let mut req = default_manifest_request(BackupOutputTarget::SingleManifestFile {
        file_path: target_file.to_string_lossy().to_string(),
    });
    req.selected_set_ids = Some(vec![1001, 2002]);

    let cancel_flag = AtomicBool::new(false);
    let res = execute_unified_backup(
        &mut conn,
        &settings,
        &req,
        &queue_items,
        &cancel_flag,
        &|_, _, _| Ok(()),
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(res.summary.total_beatmapsets, 2);
    assert!(target_file.is_file());
    // Must not create any sibling bundle directories in `out_dir`
    assert_eq!(fs::read_dir(&out_dir).unwrap().count(), 1);

    let parsed: BbakManifestV3 = serde_json::from_slice(&fs::read(&target_file).unwrap()).unwrap();
    assert_eq!(parsed.format_version, 3);
    assert_eq!(parsed.sets.len(), 2);
    assert!(parsed
        .sets
        .iter()
        .any(|s| s.id == 2002 && s.artist == "Camellia"));
}

// TC-14 (`FR-06`, `BUG-03`): Tier-2 non-fatal missing asset folder records a `BackupSkippedItem` warning
// while completing the rest of the `DirectoryBundle` without phantom `bundled_osz_file` references.
#[test]
fn tc14_missing_individual_asset_records_warning_without_aborting_bundle() {
    let temp = tempfile::tempdir().unwrap();
    let stable_dir = temp.path().join("stable");
    let valid_folder = stable_dir.join("Songs").join("local Valid - CustomMap");
    fs::create_dir_all(&valid_folder).unwrap();
    write_minimal_stable_osu_db(&stable_dir.join("osu!.db"));
    fs::write(valid_folder.join("custom.osu"), b"osu file format v14\n").unwrap();
    fs::write(valid_folder.join("audio.mp3"), b"AUDIO").unwrap();

    let mut conn = open_test_db(&temp.path().join("test.db"));
    let settings = AppSettings {
        osu_stable_dir: Some(stable_dir.to_string_lossy().to_string()),
        ..AppSettings::default()
    };

    let sets = vec![
        sample_set_record(-1, "Valid", "CustomMap", "local Valid - CustomMap"),
        sample_set_record(-2, "Deleted", "GhostMap", "local Deleted - GhostMap"),
    ];
    let maps = vec![
        sample_beatmap_record("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", -11, -1, "Custom"),
        sample_beatmap_record("cccccccccccccccccccccccccccccccc", -22, -2, "Ghost"),
    ];
    upsert_beatmapsets(&mut conn, &sets, &maps).unwrap();
    record_client_sync_fingerprint(&conn, ClientSourceType::Stable, &settings).unwrap();

    let bundle_parent = temp.path().join("exports");
    fs::create_dir_all(&bundle_parent).unwrap();
    let mut req = default_manifest_request(BackupOutputTarget::DirectoryBundle {
        parent_directory: bundle_parent.to_string_lossy().to_string(),
    });
    req.backup_local_beatmaps = true;

    let cancel_flag = AtomicBool::new(false);
    let res = execute_unified_backup(
        &mut conn,
        &settings,
        &req,
        &[],
        &cancel_flag,
        &|_, _, _| Ok(()),
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(res.warnings.len(), 1);
    assert_eq!(res.warnings[0].kind, BackupObjectKind::BeatmapSet);
    assert_eq!(res.warnings[0].source, ClientSourceType::Stable);

    let bundle_dir = Path::new(&res.summary.output_path);
    assert!(bundle_dir.is_dir());
    assert!(
        !fs::read_dir(&bundle_parent)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".partial")),
        "No .partial directory may remain after commit"
    );

    let manifest: BbakManifestV3 =
        serde_json::from_slice(&fs::read(bundle_dir.join("manifest.bbak")).unwrap()).unwrap();
    assert_eq!(manifest.sets.len(), 1);
    let rel_osz = manifest.sets[0].bundled_osz_file.as_deref().unwrap();
    assert!(
        rel_osz.starts_with("beatmaps/stable/"),
        "Expected beatmaps/stable/ prefix, got {rel_osz}"
    );
    assert!(bundle_dir.join(rel_osz).is_file());
}

// TC-15 (`FR-02`, `FR-06`): Cancellation or Tier-1 fatal error aborts immediately and leaves zero `.partial` artifacts.
#[test]
#[allow(clippy::too_many_lines)]
fn tc15_cancellation_or_fatal_error_aborts_and_leaves_zero_partial_artifacts() {
    let temp = tempfile::tempdir().unwrap();
    let stable_dir = temp.path().join("stable");
    let valid_folder = stable_dir.join("Songs").join("local Cancel - Test");
    let second_folder = stable_dir.join("Songs").join("local Cancel - Second");
    fs::create_dir_all(&valid_folder).unwrap();
    fs::create_dir_all(&second_folder).unwrap();
    write_minimal_stable_osu_db(&stable_dir.join("osu!.db"));
    fs::write(valid_folder.join("test.osu"), b"osu file format v14\n").unwrap();
    fs::write(second_folder.join("test2.osu"), b"osu file format v14\n").unwrap();

    let mut conn = open_test_db(&temp.path().join("test.db"));
    let settings = AppSettings {
        osu_stable_dir: Some(stable_dir.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    upsert_beatmapsets(
        &mut conn,
        &[
            sample_set_record(-10, "Cancel", "Test", "local Cancel - Test"),
            sample_set_record(-11, "Cancel", "Second", "local Cancel - Second"),
        ],
        &[
            sample_beatmap_record("dddddddddddddddddddddddddddddddd", -101, -10, "Hard"),
            sample_beatmap_record("eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", -111, -11, "Insane"),
        ],
    )
    .unwrap();
    record_client_sync_fingerprint(&conn, ClientSourceType::Stable, &settings).unwrap();

    // 1a. Pre-flight cancellation (flag already true before start)
    let cancel_parent = temp.path().join("cancel_out");
    fs::create_dir_all(&cancel_parent).unwrap();
    let mut req_cancel = default_manifest_request(BackupOutputTarget::DirectoryBundle {
        parent_directory: cancel_parent.to_string_lossy().to_string(),
    });
    req_cancel.backup_local_beatmaps = true;

    let cancel_flag = AtomicBool::new(true);
    let cancel_err = execute_unified_backup(
        &mut conn,
        &settings,
        &req_cancel,
        &[],
        &cancel_flag,
        &|_, _, _| Ok(()),
        &mut |_| {},
    )
    .unwrap_err();
    assert_eq!(cancel_err.code, ErrorCode::Cancelled);
    assert_eq!(
        fs::read_dir(&cancel_parent).unwrap().count(),
        0,
        "Cancelled export must leave zero .partial or final folders"
    );

    // 1b. Genuine mid-flight cancellation after `.partial` has already been created on disk
    let mid_cancel_parent = temp.path().join("mid_cancel_out");
    fs::create_dir_all(&mid_cancel_parent).unwrap();
    let mut req_mid_cancel = default_manifest_request(BackupOutputTarget::DirectoryBundle {
        parent_directory: mid_cancel_parent.to_string_lossy().to_string(),
    });
    req_mid_cancel.backup_local_beatmaps = true;

    let mid_cancel_flag = AtomicBool::new(false);
    let mut saw_live_partial_on_disk = false;
    let mid_cancel_err = execute_unified_backup(
        &mut conn,
        &settings,
        &req_mid_cancel,
        &[],
        &mid_cancel_flag,
        &|_, _, _| Ok(()),
        &mut |_progress| {
            let has_partial = fs::read_dir(&mid_cancel_parent)
                .unwrap()
                .filter_map(Result::ok)
                .any(|e| e.file_name().to_string_lossy().ends_with(".partial"));
            if has_partial {
                saw_live_partial_on_disk = true;
                mid_cancel_flag.store(true, Ordering::SeqCst);
            }
        },
    )
    .unwrap_err();
    assert!(
        saw_live_partial_on_disk,
        "Mid-flight test must observe a live .partial directory on disk before cancelling"
    );
    assert_eq!(mid_cancel_err.code, ErrorCode::Cancelled);
    assert_eq!(
        fs::read_dir(&mid_cancel_parent).unwrap().count(),
        0,
        "Mid-flight cancelled export must wipe .partial and leave zero artifacts"
    );

    // 2. Tier-1 Fatal error (Lazer selected as source with corrupt/missing `client.realm`)
    let broken_lazer_dir = temp.path().join("broken_lazer");
    fs::create_dir_all(&broken_lazer_dir).unwrap();
    let fatal_parent = temp.path().join("fatal_out");
    fs::create_dir_all(&fatal_parent).unwrap();

    let lazer_settings = AppSettings {
        osu_lazer_dir: Some(broken_lazer_dir.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    let mut req_fatal = default_manifest_request(BackupOutputTarget::DirectoryBundle {
        parent_directory: fatal_parent.to_string_lossy().to_string(),
    });
    req_fatal.source_client = ClientSourceType::Lazer;
    req_fatal.backup_local_beatmaps = true;

    cancel_flag.store(false, Ordering::SeqCst);
    let fatal_res = execute_unified_backup(
        &mut conn,
        &lazer_settings,
        &req_fatal,
        &[],
        &cancel_flag,
        &|_, _, _| Ok(()),
        &mut |_| {},
    );
    assert!(
        fatal_res.is_err(),
        "Missing/corrupt Lazer client.realm must abort as Tier-1 Fatal error"
    );
    assert_eq!(
        fs::read_dir(&fatal_parent).unwrap().count(),
        0,
        "Fatal error must clean up .partial directory completely"
    );
}

// TC-16 (`FR-07`, `BUG-15`): Cross-platform `build_shell_open_command` supports Windows (`explorer`),
// Linux (`xdg-open` revealing parent directory for `Item`), and macOS (`open` / `open -R`) while enforcing guards.
#[test]
fn tc16_shell_open_command_supports_windows_linux_and_macos_safely() {
    let temp = tempfile::tempdir().unwrap();
    let bundle_dir = temp.path().join("osu!backup_2026-12-19_15-00-00");
    fs::create_dir_all(&bundle_dir).unwrap();
    let manifest_file = bundle_dir.join("manifest.bbak");
    fs::write(&manifest_file, br#"{"formatVersion":3}"#).unwrap();
    let blocked_exe = bundle_dir.join("evil.exe");
    fs::write(&blocked_exe, b"MZ").unwrap();

    let folder_str = bundle_dir.to_string_lossy().to_string();
    let item_str = manifest_file.to_string_lossy().to_string();
    let blocked_str = blocked_exe.to_string_lossy().to_string();

    // 1. Folder target across Windows, Linux, macOS
    let (win_prog, win_args) =
        build_shell_open_command(&ShellOpenTarget::Folder(folder_str.clone()), "windows").unwrap();
    assert_eq!(win_prog, "explorer");
    assert_eq!(win_args, vec![folder_str.clone()]);

    let (lin_prog, lin_args) =
        build_shell_open_command(&ShellOpenTarget::Folder(folder_str.clone()), "linux").unwrap();
    assert_eq!(lin_prog, "xdg-open");
    assert_eq!(lin_args, vec![folder_str.clone()]);

    let (mac_prog, mac_args) =
        build_shell_open_command(&ShellOpenTarget::Folder(folder_str.clone()), "macos").unwrap();
    assert_eq!(mac_prog, "open");
    assert_eq!(mac_args, vec![folder_str.clone()]);

    // 2. Item target: Linux `xdg-open` MUST open parent directory rather than executing/launching the file
    let (win_item_p, win_item_a) =
        build_shell_open_command(&ShellOpenTarget::Item(item_str.clone()), "windows").unwrap();
    assert_eq!(win_item_p, "explorer");
    assert_eq!(win_item_a, vec![format!("/select,{item_str}")]);

    let (mac_item_p, mac_item_a) =
        build_shell_open_command(&ShellOpenTarget::Item(item_str.clone()), "macos").unwrap();
    assert_eq!(mac_item_p, "open");
    assert_eq!(mac_item_a, vec!["-R".to_string(), item_str.clone()]);

    let (lin_item_p, lin_item_a) =
        build_shell_open_command(&ShellOpenTarget::Item(item_str), "linux").unwrap();
    assert_eq!(lin_item_p, "xdg-open");
    assert_eq!(lin_item_a, vec![folder_str]);

    // 3. Security guards remain strictly enforced across all OSes
    let blocked_err =
        build_shell_open_command(&ShellOpenTarget::Item(blocked_str), "linux").unwrap_err();
    assert_eq!(blocked_err.code, ErrorCode::ShellExecutionBlocked);

    assert!(build_shell_open_command(
        &ShellOpenTarget::Url("https://osu.ppy.sh/beatmapsets/1".to_string()),
        "linux"
    )
    .is_ok());

    let bad_url_err = build_shell_open_command(
        &ShellOpenTarget::Url("https://untrusted.example.org/phish".to_string()),
        "linux",
    )
    .unwrap_err();
    assert_eq!(bad_url_err.code, ErrorCode::InvalidUrl);
}

#[test]
#[allow(clippy::too_many_lines)]
fn f11_dirty_tracker_catches_secondary_db_same_size_older_mtime_deletion_and_dir_switch() {
    use std::time::{Duration, SystemTime};

    let temp = tempfile::tempdir().unwrap();
    let dir_a = temp.path().join("stable_a");
    let dir_b = temp.path().join("stable_b");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();

    let osu_db_a = dir_a.join("osu!.db");
    let coll_db_a = dir_a.join("collection.db");
    write_minimal_stable_osu_db(&osu_db_a);

    let colls_v1 = StableCollectionDatabase {
        version: 20_250_108,
        collections: vec![StableCollection {
            name: "Alpha".to_string(),
            beatmap_md5s: vec!["11111111111111111111111111111111".to_string()],
        }],
    };
    let bytes_v1 = serialize_collection_db(&colls_v1).unwrap();
    fs::write(&coll_db_a, &bytes_v1).unwrap();

    // Set deterministic timestamps where osu!.db is NEWER than collection.db (`mtime_coll < mtime_osu`).
    let base_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_750_000_000);
    let t_osu = base_time + Duration::from_secs(100);
    let t_coll_1 = base_time + Duration::from_secs(10);
    let t_coll_2 = base_time + Duration::from_secs(20); // still <= t_osu!

    fs::OpenOptions::new()
        .write(true)
        .open(&osu_db_a)
        .unwrap()
        .set_modified(t_osu)
        .unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&coll_db_a)
        .unwrap()
        .set_modified(t_coll_1)
        .unwrap();

    let conn = open_test_db(&temp.path().join("dirty_f11.db"));
    let settings_a = AppSettings {
        osu_stable_dir: Some(dir_a.to_string_lossy().to_string()),
        ..AppSettings::default()
    };

    record_client_sync_fingerprint(&conn, ClientSourceType::Stable, &settings_a).unwrap();
    assert!(!is_client_source_dirty(
        &conn,
        ClientSourceType::Stable,
        &settings_a
    ));

    // 1. Secondary DB modified with IDENTICAL byte size AND mtime <= max_mtime (`t_coll_2 < t_osu`)
    let colls_v2 = StableCollectionDatabase {
        version: 20_250_108,
        collections: vec![StableCollection {
            name: "Brav0".to_string(),
            beatmap_md5s: vec!["22222222222222222222222222222222".to_string()],
        }],
    };
    let bytes_v2 = serialize_collection_db(&colls_v2).unwrap();
    assert_eq!(bytes_v1.len(), bytes_v2.len());
    fs::write(&coll_db_a, &bytes_v2).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&coll_db_a)
        .unwrap()
        .set_modified(t_coll_2)
        .unwrap();

    assert!(
        is_client_source_dirty(&conn, ClientSourceType::Stable, &settings_a),
        "Secondary DB mutation with identical size and mtime <= max_mtime must be detected as dirty"
    );

    // Re-record fingerprint on dir_a
    record_client_sync_fingerprint(&conn, ClientSourceType::Stable, &settings_a).unwrap();
    assert!(!is_client_source_dirty(
        &conn,
        ClientSourceType::Stable,
        &settings_a
    ));

    // 2. Switching directory to dir_b containing identical bytes & identical mtimes must be dirty
    let osu_db_b = dir_b.join("osu!.db");
    let coll_db_b = dir_b.join("collection.db");
    fs::copy(&osu_db_a, &osu_db_b).unwrap();
    fs::copy(&coll_db_a, &coll_db_b).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&osu_db_b)
        .unwrap()
        .set_modified(t_osu)
        .unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&coll_db_b)
        .unwrap()
        .set_modified(t_coll_2)
        .unwrap();

    let settings_b = AppSettings {
        osu_stable_dir: Some(dir_b.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    assert!(
        is_client_source_dirty(&conn, ClientSourceType::Stable, &settings_b),
        "Switching osu_stable_dir to another folder with identical mtimes/sizes must be dirty"
    );

    // 3. Deleting collection.db and then deleting ALL DB files must stay dirty
    fs::remove_file(&coll_db_a).unwrap();
    assert!(
        is_client_source_dirty(&conn, ClientSourceType::Stable, &settings_a),
        "Deleting secondary collection.db must mark source dirty"
    );

    record_client_sync_fingerprint(&conn, ClientSourceType::Stable, &settings_a).unwrap();
    fs::remove_file(&osu_db_a).unwrap();
    assert!(
        is_client_source_dirty(&conn, ClientSourceType::Stable, &settings_a),
        "Deleting all watched DB files after sync must mark source dirty"
    );

    // 4. Lazer directory switch & deleted client.realm checks
    let lazer_a = temp.path().join("lazer_a");
    let lazer_b = temp.path().join("lazer_b");
    fs::create_dir_all(&lazer_a).unwrap();
    fs::create_dir_all(&lazer_b).unwrap();
    fs::write(lazer_a.join("client.realm"), b"realm-bytes").unwrap();
    fs::write(lazer_b.join("client.realm"), b"realm-bytes").unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(lazer_a.join("client.realm"))
        .unwrap()
        .set_modified(t_osu)
        .unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(lazer_b.join("client.realm"))
        .unwrap()
        .set_modified(t_osu)
        .unwrap();

    let lazer_settings_a = AppSettings {
        osu_lazer_dir: Some(lazer_a.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    let lazer_settings_b = AppSettings {
        osu_lazer_dir: Some(lazer_b.to_string_lossy().to_string()),
        ..AppSettings::default()
    };

    record_client_sync_fingerprint(&conn, ClientSourceType::Lazer, &lazer_settings_a).unwrap();
    assert!(!is_client_source_dirty(
        &conn,
        ClientSourceType::Lazer,
        &lazer_settings_a
    ));
    assert!(is_client_source_dirty(
        &conn,
        ClientSourceType::Lazer,
        &lazer_settings_b
    ));

    fs::remove_file(lazer_a.join("client.realm")).unwrap();
    assert!(is_client_source_dirty(
        &conn,
        ClientSourceType::Lazer,
        &lazer_settings_a
    ));
}

#[test]
fn f02_sync_lazer_enforces_process_guard() {
    use bb_osu_db::lazer_realm::{
        LazerBeatmap, LazerBeatmapSet, LazerCollection, LazerData, LazerDatabaseReader, LazerScore,
        LazerSkin,
    };
    use bb_osu_db::OsuDbError;
    use beatmap_backup_tauri::commands::database::sync_lazer_with_reader_and_guard;

    struct EmptyLazerReader;
    impl LazerDatabaseReader for EmptyLazerReader {
        fn read_all(&self) -> Result<LazerData, OsuDbError> {
            Ok(LazerData::default())
        }
        fn read_beatmapsets(&self) -> Result<Vec<LazerBeatmapSet>, OsuDbError> {
            Ok(Vec::new())
        }
        fn read_collections(&self) -> Result<Vec<LazerCollection>, OsuDbError> {
            Ok(Vec::new())
        }
        fn read_beatmaps_by_md5s(&self, _: &[&str]) -> Result<Vec<LazerBeatmap>, OsuDbError> {
            Ok(Vec::new())
        }
        fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
            Ok(Vec::new())
        }
        fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError> {
            Ok(Vec::new())
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let mut conn = open_test_db(&temp.path().join("sync_lazer_guard.db"));

    let err = sync_lazer_with_reader_and_guard(
        &mut conn,
        temp.path(),
        &EmptyLazerReader,
        &|kind, _, _| {
            assert_eq!(kind, ClientSourceType::Lazer);
            Err(FsError::OsuProcessRunning {
                process_name: "osu-lazer".to_string(),
            })
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::OsuProcessRunning);
}
