//! Spec `003-backup-collections-md5-sync` — Locked Integration Test Suite (Group B: `TC-05` → `TC-16`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::assert_is_empty
)]

use bb_core::models::backup::{
    BackupEstimateOptions, BackupOutputTarget, BackupSummaryMetadata, BbakCollectionItem,
    BbakManifestV3, ClientSourceType, CollectionExportSource, UnifiedBackupRequest,
};
use bb_core::models::beatmap::{BeatmapRecord, BeatmapSetRecord, BeatmapSource, GameMode};
use bb_core::models::collection::{CollectionSource, CollectionSyncOptions};
use bb_core::models::restore::{
    CollectionMergeMode, RestoreExecutionOptions, ScoreMergePolicy, SkinConflictPolicy,
};
use bb_core::models::settings::AppSettings;
use bb_core::status::BeatmapStatus;
use bb_downloader::OsuDirectClient;
use bb_osu_db::collection_db::{
    read_stable_collections, write_stable_collections, StableCollection, StableCollectionDatabase,
};
use bb_osu_db::lazer_realm::{
    LazerBeatmap, LazerBeatmapSet, LazerCollection, LazerData, LazerDatabaseReader, LazerScore,
    LazerSkin,
};
use bb_osu_db::stable_db::StableDatabase;
use bb_osu_db::{build_lazer_staged_collections, restore_stable_installation, OsuDbError};
use bb_sqlite::{
    init_database, list_source_collections_with_counts, query_resolved_set_ids_for_md5s,
    register_normalize_function, replace_source_collections, upsert_beatmapsets,
    upsert_md5_resolution, Md5ResolutionEntry, Md5ResolutionStatus,
};
use beatmap_backup_tauri::commands::backup::compute_backup_estimate;
use beatmap_backup_tauri::commands::collection::{
    sync_missing_collection_maps_with_client, sync_missing_collection_maps_with_lock,
};
use beatmap_backup_tauri::commands::database::{
    ingest_stable_db_into_connection, sync_lazer_with_reader,
};
use beatmap_backup_tauri::commands::multi_backup::execute_unified_backup;
use parking_lot::Mutex;
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

type MockResponse = (u16, Vec<(&'static str, String)>, String);
type MockHandler = dyn Fn(&str, usize) -> MockResponse + Send + Sync + 'static;

async fn spawn_mock_osu_direct(
    delay: Duration,
    handler: Arc<MockHandler>,
) -> (
    String,
    Arc<Mutex<HashMap<String, usize>>>,
    Arc<AtomicUsize>,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}/api/md5");
    let counts = Arc::new(Mutex::new(HashMap::<String, usize>::new()));
    let total = Arc::new(AtomicUsize::new(0));
    let counts_clone = counts.clone();
    let total_clone = total.clone();

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let counts = counts_clone.clone();
            let total = total_clone.clone();
            let handler = handler.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let Ok(n) = socket.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                let md5 = path
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();

                let req_idx = total.fetch_add(1, Ordering::SeqCst) + 1;
                {
                    let mut guard = counts.lock();
                    *guard.entry(md5.clone()).or_insert(0) += 1;
                }

                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }

                let (status, headers, body) = handler(&md5, req_idx);
                let reason = match status {
                    200 => "OK",
                    404 => "Not Found",
                    429 => "Too Many Requests",
                    _ => "Error",
                };
                let mut resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                    body.len()
                );
                for (k, v) in headers {
                    let _ = write!(resp, "{k}: {v}\r\n");
                }
                resp.push_str("\r\n");
                resp.push_str(&body);
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });

    (base_url, counts, total, handle)
}

fn open_memory_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();
    register_normalize_function(&conn).unwrap();
    conn
}

fn insert_online_set(conn: &mut Connection, set_id: i64, md5: &str, source: BeatmapSource) {
    let set = BeatmapSetRecord {
        id: set_id,
        title: format!("Title {set_id}"),
        title_unicode: format!("Title {set_id}"),
        artist: format!("Artist {set_id}"),
        artist_unicode: format!("Artist {set_id}"),
        creator: "Mapper".to_string(),
        source: String::new(),
        tags: String::new(),
        status: BeatmapStatus::Ranked,
        bpm: 180.0,
        folder_name: format!("{set_id} Artist - Title"),
        audio_filename: "audio.mp3".to_string(),
        background_file: String::new(),
        preview_time: -1,
        has_video: false,
        has_storyboard: false,
        last_updated: String::new(),
        added_at: 0,
        data_source: source,
        lazer_uuid: (source == BeatmapSource::LazerDb)
            .then(|| format!("uuid-{set_id}-0000-0000-000000000000")),
        search_text: String::new(),
        disk_size_bytes: None,
    };
    let bm = BeatmapRecord {
        md5: md5.to_string(),
        id: set_id * 10,
        beatmapset_id: set_id,
        version: "Insane".to_string(),
        mode: GameMode::Osu,
        stars: 5.0,
        ar: 9.0,
        cs: 4.0,
        hp: 6.0,
        od: 8.0,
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
        max_combo: None,
        osu_filename: "map.osu".to_string(),
        status: BeatmapStatus::Ranked,
        played: false,
        last_played: 0,
        highest_grade: None,
        data_source: source,
        is_locally_modified: false,
    };
    upsert_beatmapsets(conn, &[set], &[bm]).unwrap();
}

struct MockLazerReader {
    result: Result<LazerData, String>,
}

impl LazerDatabaseReader for MockLazerReader {
    fn read_all(&self) -> Result<LazerData, OsuDbError> {
        self.result.clone().map_err(OsuDbError::MalformedBinary)
    }
    fn read_beatmapsets(&self) -> Result<Vec<LazerBeatmapSet>, OsuDbError> {
        self.read_all().map(|d| d.beatmap_sets)
    }
    fn read_collections(&self) -> Result<Vec<LazerCollection>, OsuDbError> {
        self.read_all().map(|d| d.collections)
    }
    fn read_beatmaps_by_md5s(&self, _md5s: &[&str]) -> Result<Vec<LazerBeatmap>, OsuDbError> {
        Ok(Vec::new())
    }
    fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
        self.read_all().map(|d| d.skins)
    }
    fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError> {
        self.read_all().map(|d| d.scores)
    }
}

fn default_restore_options(mode: CollectionMergeMode) -> RestoreExecutionOptions {
    RestoreExecutionOptions {
        restore_beatmaps: false,
        restore_skins: false,
        skin_conflict_policy: SkinConflictPolicy::Skip,
        restore_scores: false,
        score_merge_policy: ScoreMergePolicy::SmartMergeDeduplicate,
        restore_collections: true,
        collection_merge_mode: mode,
        downloaded_osz_dir: None,
    }
}

// TC-05 (`FR-01`, `BUG-08`, Q3): Drains all 65 pending MD5s (> 50) in a single run, caches both
// 200 and 404 persistently (0 requests on 2nd run), and scoped `retry_not_found: true` only retries
// 404 entries belonging to `selected_collection_keys`.
#[tokio::test]
async fn tc05_sync_missing_drains_all_65_md5s_and_retries_404_within_selected_scope_only() {
    let mut conn = open_memory_db();
    let in_scope_md5s: Vec<String> = (1..=65).map(|i| format!("{i:032x}")).collect();
    let out_404_a = format!("{:032x}", 901);
    let out_404_b = format!("{:032x}", 902);
    let not_found_set: HashSet<String> = in_scope_md5s[60..].iter().cloned().collect();

    replace_source_collections(
        &mut conn,
        "stable",
        &[
            ("InScope".to_string(), in_scope_md5s.clone()),
            (
                "OutOfScope".to_string(),
                vec![out_404_a.clone(), out_404_b.clone()],
            ),
        ],
    )
    .unwrap();
    for m in [&out_404_a, &out_404_b] {
        upsert_md5_resolution(
            &conn,
            &Md5ResolutionEntry {
                md5: m.clone(),
                status: Md5ResolutionStatus::NotFound,
                beatmapset_id: None,
                beatmap_id: None,
                checked_at: 1,
            },
        )
        .unwrap();
    }

    let nf_for_srv = not_found_set.clone();
    let (base_url, counts, total, server) = spawn_mock_osu_direct(
        Duration::ZERO,
        Arc::new(move |md5, _idx| {
            if nf_for_srv.contains(md5) {
                (404, vec![], "{}".to_string())
            } else {
                let n = u64::from_str_radix(&md5[28..], 16).unwrap_or(1);
                (
                    200,
                    vec![],
                    format!(
                        r#"{{"ParentSetID":{},"BeatmapID":{}}}"#,
                        5000 + n,
                        50_000 + n
                    ),
                )
            }
        }),
    )
    .await;

    let db = Arc::new(Mutex::new(conn));
    let client = OsuDirectClient::with_base_url(base_url);

    // Run 1: drains all 65 pending MD5s (> 50)
    let r1 = sync_missing_collection_maps_with_client(
        db.clone(),
        &client,
        CollectionSyncOptions::default(),
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(r1.resolved_count, 60);
    assert_eq!(r1.not_found_count, 5);
    assert_eq!(r1.failed_count, 0);
    assert!(!r1.rate_limited);
    assert_eq!(total.load(Ordering::SeqCst), 65);

    // Run 2: 0 pending left -> 0 HTTP requests
    let r2 = sync_missing_collection_maps_with_client(
        db.clone(),
        &client,
        CollectionSyncOptions::default(),
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(r2.resolved_count, 0);
    assert_eq!(r2.not_found_count, 0);
    assert_eq!(total.load(Ordering::SeqCst), 65);

    // Run 3: scoped retry_not_found only hits the 5 404 MD5s in "stable:InScope"
    let r3 = sync_missing_collection_maps_with_client(
        db.clone(),
        &client,
        CollectionSyncOptions {
            retry_not_found: true,
            sources: Some(vec![CollectionSource::Stable]),
            selected_collection_keys: Some(vec!["stable:InScope".to_string()]),
        },
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(r3.not_found_count, 5);
    assert_eq!(total.load(Ordering::SeqCst), 70);
    {
        let c_map = counts.lock();
        assert_eq!(c_map.get(&out_404_a).copied().unwrap_or(0), 0);
        assert_eq!(c_map.get(&out_404_b).copied().unwrap_or(0), 0);
    }

    // Short-circuit: empty sources / empty keys -> 0 HTTP requests
    let r4 = sync_missing_collection_maps_with_client(
        db,
        &client,
        CollectionSyncOptions {
            retry_not_found: true,
            sources: Some(vec![]),
            selected_collection_keys: Some(vec![]),
        },
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(r4.resolved_count, 0);
    assert_eq!(total.load(Ordering::SeqCst), 70);

    server.abort();
}

// TC-06 (`FR-01`, `BUG-08`): HTTP 200 missing positive `beatmapset_id` (`null` or `0`) must be
// cached as `not_found` (never `resolved`) and must not emit invalid set ID `0`.
#[tokio::test]
async fn tc06_http_200_without_positive_beatmapset_id_is_cached_as_not_found() {
    let mut conn = open_memory_db();
    let md5_null = "cccccccccccccccccccccccccccc0001".to_string();
    let md5_zero = "cccccccccccccccccccccccccccc0002".to_string();
    replace_source_collections(
        &mut conn,
        "stable",
        &[(
            "Bad200".to_string(),
            vec![md5_null.clone(), md5_zero.clone()],
        )],
    )
    .unwrap();

    let md5_null_srv = md5_null.clone();
    let (base_url, _counts, _total, server) = spawn_mock_osu_direct(
        Duration::ZERO,
        Arc::new(move |md5, _idx| {
            if md5 == md5_null_srv {
                (
                    200,
                    vec![],
                    r#"{"ParentSetID":null,"BeatmapID":555}"#.to_string(),
                )
            } else {
                (
                    200,
                    vec![],
                    r#"{"ParentSetID":0,"BeatmapID":666}"#.to_string(),
                )
            }
        }),
    )
    .await;

    let db = Arc::new(Mutex::new(conn));
    let client = OsuDirectClient::with_base_url(base_url);
    let res = sync_missing_collection_maps_with_client(
        db.clone(),
        &client,
        CollectionSyncOptions::default(),
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(res.resolved_count, 0);
    assert_eq!(res.not_found_count, 2);

    let guard = db.lock();
    let resolved = query_resolved_set_ids_for_md5s(&guard, &[md5_null, md5_zero]).unwrap();
    assert!(resolved.is_empty());
    let cols = list_source_collections_with_counts(&guard, "stable").unwrap();
    assert_eq!(cols[0].not_found_count, 2);
    assert_eq!(cols[0].resolved_online_count, 0);
    drop(guard);

    server.abort();
}

// TC-07 (`FR-01`, Red Line #5): Mid-batch HTTP 429 (`Retry-After: 90`) stops immediately, commits
// prior partial resolutions to SQLite, and enforces cooldown on the shared `OsuDirectClient`.
#[tokio::test]
async fn tc07_mid_batch_429_persists_partial_progress_and_enforces_shared_client_cooldown() {
    let mut conn = open_memory_db();
    let md5s: Vec<String> = (1..=5).map(|i| format!("d{i:031x}")).collect();
    replace_source_collections(&mut conn, "stable", &[("Rate".to_string(), md5s.clone())]).unwrap();

    let (base_url, _counts, total, server) = spawn_mock_osu_direct(
        Duration::ZERO,
        Arc::new(|_md5, idx| {
            if idx <= 2 {
                (
                    200,
                    vec![],
                    format!(
                        r#"{{"ParentSetID":{},"BeatmapID":{}}}"#,
                        8000 + idx,
                        80_000 + idx
                    ),
                )
            } else {
                (
                    429,
                    vec![("Retry-After", "90".to_string())],
                    r#"{"error":"rate limited"}"#.to_string(),
                )
            }
        }),
    )
    .await;

    let db = Arc::new(Mutex::new(conn));
    let client = OsuDirectClient::with_base_url(base_url);

    let r1 = sync_missing_collection_maps_with_client(
        db.clone(),
        &client,
        CollectionSyncOptions::default(),
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert!(r1.rate_limited);
    assert_eq!(r1.resolved_count, 2);
    assert!(r1.retry_after_ms.unwrap_or(0) >= 85_000);
    assert_eq!(total.load(Ordering::SeqCst), 3);

    // Partial results persisted durably despite 429
    {
        let guard = db.lock();
        let saved_ids = query_resolved_set_ids_for_md5s(&guard, &md5s).unwrap();
        assert_eq!(saved_ids.len(), 2);
    }

    // Immediate second call on same shared client hits cooldown -> 0 additional HTTP requests
    let r2 = sync_missing_collection_maps_with_client(
        db,
        &client,
        CollectionSyncOptions::default(),
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert!(r2.rate_limited);
    assert_eq!(r2.resolved_count, 0);
    assert_eq!(total.load(Ordering::SeqCst), 3);

    server.abort();
}

// TC-08 (`FR-01`, Red Line #5): Concurrent sync calls sharing `collection_sync_lock` serialize
// cleanly and send exactly 1 HTTP request per MD5 (zero duplicate requests).
#[tokio::test]
async fn tc08_concurrent_sync_calls_serialize_on_lock_without_duplicate_requests() {
    let mut conn = open_memory_db();
    let md5s: Vec<String> = (1..=3).map(|i| format!("e{i:031x}")).collect();
    replace_source_collections(&mut conn, "stable", &[("Conc".to_string(), md5s.clone())]).unwrap();

    let (base_url, counts, total, server) = spawn_mock_osu_direct(
        Duration::from_millis(30),
        Arc::new(|_md5, idx| {
            (
                200,
                vec![],
                format!(
                    r#"{{"ParentSetID":{},"BeatmapID":{}}}"#,
                    7000 + idx,
                    70_000 + idx
                ),
            )
        }),
    )
    .await;

    let db = Arc::new(Mutex::new(conn));
    let sync_lock = Arc::new(tokio::sync::Mutex::new(()));
    let client = Arc::new(OsuDirectClient::with_base_url(base_url));

    let (r1, r2) = tokio::join!(
        sync_missing_collection_maps_with_lock(
            db.clone(),
            &sync_lock,
            &client,
            CollectionSyncOptions::default(),
            Duration::ZERO,
        ),
        sync_missing_collection_maps_with_lock(
            db,
            &sync_lock,
            &client,
            CollectionSyncOptions::default(),
            Duration::ZERO,
        ),
    );
    let r1 = r1.unwrap();
    let r2 = r2.unwrap();
    assert_eq!(r1.resolved_count + r2.resolved_count, 3);
    assert_eq!(total.load(Ordering::SeqCst), 3);
    let c_map = counts.lock();
    for m in &md5s {
        assert_eq!(c_map.get(m).copied().unwrap_or(0), 1);
    }
    drop(c_map);

    server.abort();
}

// TC-09 (`FR-05`, `BUG-17`): Both `ingest_stable_db_into_connection` and `sync_lazer_with_reader`
// preserve existing collections when reading fails (and skip overwriting `stable_collection_count = 0`),
// while clearing collections cleanly when the source validly contains 0 collections.
#[test]
fn tc09_stable_and_lazer_sync_preserve_collections_on_read_error_and_clear_on_true_empty() {
    let mut conn = open_memory_db();
    replace_source_collections(
        &mut conn,
        "stable",
        &[(
            "Existing".to_string(),
            vec!["11111111111111111111111111111111".to_string()],
        )],
    )
    .unwrap();
    replace_source_collections(
        &mut conn,
        "lazer",
        &[(
            "LazerExisting".to_string(),
            vec!["22222222222222222222222222222222".to_string()],
        )],
    )
    .unwrap();
    bb_sqlite::set_meta(&conn, "stable_collection_count", "1").unwrap();

    let temp = tempfile::tempdir().unwrap();
    let empty_stable_db = StableDatabase {
        version: 20_250_108,
        folder_count: 0,
        account_unlocked: true,
        unlock_date: 0,
        username: "Tester".to_string(),
        beatmaps: Vec::new(),
        permissions: 0,
    };

    // (a) Corrupt collection.db -> preserves "Existing" & meta count "1"
    fs::write(temp.path().join("collection.db"), b"\xFF\xFF\xFF\xFF").unwrap();
    ingest_stable_db_into_connection(&mut conn, temp.path(), empty_stable_db.clone()).unwrap();
    assert_eq!(
        list_source_collections_with_counts(&conn, "stable")
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        bb_sqlite::get_meta(&conn, "stable_collection_count")
            .unwrap()
            .as_deref(),
        Some("1")
    );

    // (b) Valid 0-collection collection.db -> clears "Existing"
    write_stable_collections(
        temp.path().join("collection.db"),
        &StableCollectionDatabase {
            version: 20_250_108,
            collections: Vec::new(),
        },
        false,
    )
    .unwrap();
    ingest_stable_db_into_connection(&mut conn, temp.path(), empty_stable_db).unwrap();
    assert!(list_source_collections_with_counts(&conn, "stable")
        .unwrap()
        .is_empty());

    // (c) Lazer reader error -> preserves "LazerExisting"
    let err_reader = MockLazerReader {
        result: Err("sidecar read failed".to_string()),
    };
    assert!(sync_lazer_with_reader(&mut conn, temp.path(), &err_reader).is_err());
    assert_eq!(
        list_source_collections_with_counts(&conn, "lazer")
            .unwrap()
            .len(),
        1
    );

    // (d) Lazer reader Ok(empty) -> clears "LazerExisting"
    let ok_empty_reader = MockLazerReader {
        result: Ok(LazerData {
            beatmap_sets: Vec::new(),
            collections: Vec::new(),
            skins: Vec::new(),
            scores: Vec::new(),
        }),
    };
    sync_lazer_with_reader(&mut conn, temp.path(), &ok_empty_reader).unwrap();
    assert!(list_source_collections_with_counts(&conn, "lazer")
        .unwrap()
        .is_empty());
}

// TC-10 (`FR-02`, `BUG-08`, `D-06`): Both `compute_backup_estimate` and `execute_unified_backup`
// unify and deduplicate positive `beatmapset_id`s across local Stable, `osu.direct` cache, and
// cross-client Lazer rows while keeping every MD5 (including 404) verbatim in `collection.md5_list`.
#[test]
fn tc10_estimate_and_export_unify_and_deduplicate_local_and_cached_set_ids() {
    let mut conn = open_memory_db();
    let md5_local_1001 = "1001aaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();
    let md5_cache_1001 = "1001bbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string();
    let md5_cache_2002 = "2002aaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();
    let md5_lazer_3003 = "3003aaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();
    let md5_404 = "4040aaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();

    insert_online_set(&mut conn, 1001, &md5_local_1001, BeatmapSource::OsuDb);
    insert_online_set(&mut conn, 3003, &md5_lazer_3003, BeatmapSource::LazerDb);
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: md5_cache_1001.clone(),
            status: Md5ResolutionStatus::Resolved,
            beatmapset_id: Some(1001),
            beatmap_id: Some(10_012),
            checked_at: 100,
        },
    )
    .unwrap();
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: md5_cache_2002.clone(),
            status: Md5ResolutionStatus::Resolved,
            beatmapset_id: Some(2002),
            beatmap_id: Some(20_021),
            checked_at: 100,
        },
    )
    .unwrap();
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: md5_404.clone(),
            status: Md5ResolutionStatus::NotFound,
            beatmapset_id: None,
            beatmap_id: None,
            checked_at: 100,
        },
    )
    .unwrap();

    let all_md5s = vec![
        md5_local_1001,
        md5_cache_1001,
        md5_cache_2002,
        md5_lazer_3003,
        md5_404.clone(),
    ];
    replace_source_collections(&mut conn, "stable", &[("MyCol".to_string(), all_md5s)]).unwrap();

    let est = compute_backup_estimate(
        &conn,
        &AppSettings::default(),
        &BackupEstimateOptions {
            stable: true,
            lazer: false,
            backup_online_ids: true,
            backup_local_beatmaps: false,
            backup_by_collection: true,
            selected_collections: Some(vec!["stable:MyCol".to_string()]),
            package_all_beatmaps: false,
            selected_set_ids: None,
        },
    )
    .unwrap();
    assert_eq!(est.count, 3);
    assert!(est.online_bytes.unwrap_or(0) >= 3 * 240 + 512);

    let temp = tempfile::tempdir().unwrap();
    let out_file = temp.path().join("col_export.bbak");
    let req = UnifiedBackupRequest {
        target: BackupOutputTarget::SingleManifestFile {
            file_path: out_file.to_string_lossy().to_string(),
        },
        source_client: ClientSourceType::Stable,
        include_beatmaps: false,
        backup_online_ids: true,
        backup_local_beatmaps: false,
        package_all_beatmaps: false,
        backup_selected_map_replays: false,
        include_orphaned_and_exported_replays: false,
        selected_set_ids: None,
        selected_skin_ids: None,
        merge_duplicate_skins: false,
        include_collections: true,
        filter_beatmaps_by_collections: true,
        merge_collection_names: false,
        selected_collection_keys: Some(vec!["stable:MyCol".to_string()]),
    };
    execute_unified_backup(
        &mut conn,
        &AppSettings::default(),
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        &mut |_| {},
    )
    .unwrap();

    let manifest: BbakManifestV3 =
        serde_json::from_str(&fs::read_to_string(&out_file).unwrap()).unwrap();
    let mut got_ids: Vec<i32> = manifest.sets.iter().map(|s| s.id).collect();
    got_ids.sort_unstable();
    assert_eq!(got_ids, vec![1001, 2002, 3003]);
    assert_eq!(manifest.collections.len(), 1);
    assert_eq!(manifest.collections[0].md5_list.len(), 5);
    assert!(manifest.collections[0].md5_list.contains(&md5_404));
}

// TC-11 (`FR-04`, `BUG-16`, Q2): Unified vs Standalone collection scope matrix + `0/N` selection.
#[test]
fn tc11_unified_vs_standalone_collection_scope_and_zero_selection_behave_correctly() {
    let mut conn = open_memory_db();
    let md5_9001 = "9001aaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();
    let md5_9002 = "9002aaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();
    let md5_1001 = "1001aaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();
    let md5_2002 = "2002aaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();

    insert_online_set(&mut conn, 9001, &md5_9001, BeatmapSource::OsuDb);
    insert_online_set(&mut conn, 9002, &md5_9002, BeatmapSource::OsuDb);
    insert_online_set(&mut conn, 1001, &md5_1001, BeatmapSource::OsuDb);
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: md5_2002.clone(),
            status: Md5ResolutionStatus::Resolved,
            beatmapset_id: Some(2002),
            beatmap_id: Some(20_021),
            checked_at: 100,
        },
    )
    .unwrap();
    replace_source_collections(
        &mut conn,
        "stable",
        &[
            ("Fav".to_string(), vec![md5_1001, md5_2002]),
            ("Empty".to_string(), Vec::new()),
        ],
    )
    .unwrap();

    let temp = tempfile::tempdir().unwrap();
    let run_case =
        |conn: &mut Connection, name: &str, req: UnifiedBackupRequest| -> BbakManifestV3 {
            let out = temp.path().join(name);
            let mut r = req;
            r.target = BackupOutputTarget::SingleManifestFile {
                file_path: out.to_string_lossy().to_string(),
            };
            execute_unified_backup(
                conn,
                &AppSettings::default(),
                &r,
                &[],
                &AtomicBool::new(false),
                &|_, _, _| Ok(()),
                &mut |_| {},
            )
            .unwrap();
            serde_json::from_str(&fs::read_to_string(&out).unwrap()).unwrap()
        };
    let set_ids = |m: &BbakManifestV3| -> Vec<i32> {
        let mut ids: Vec<i32> = m.sets.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids
    };
    let col_names = |m: &BbakManifestV3| -> Vec<String> {
        let mut names: Vec<String> = m.collections.iter().map(|c| c.name.clone()).collect();
        names.sort();
        names
    };

    // (a) Unified Beatmaps ON + Collections ON (`filter_beatmaps_by_collections: false`)
    let m_a = run_case(
        &mut conn,
        "case_a.bbak",
        UnifiedBackupRequest {
            target: BackupOutputTarget::SingleManifestFile {
                file_path: String::new(),
            },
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
            include_collections: true,
            filter_beatmaps_by_collections: false,
            merge_collection_names: true,
            selected_collection_keys: Some(vec![
                "stable:Fav".to_string(),
                "stable:Empty".to_string(),
            ]),
        },
    );
    assert_eq!(set_ids(&m_a), vec![1001, 2002, 9001, 9002]);
    assert_eq!(col_names(&m_a), vec!["Empty", "Fav"]);

    // (b) Unified 0/N collections selected (`Some(vec![])`) -> all library sets + 0 collections
    let m_b = run_case(
        &mut conn,
        "case_b.bbak",
        UnifiedBackupRequest {
            target: BackupOutputTarget::SingleManifestFile {
                file_path: String::new(),
            },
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
            include_collections: true,
            filter_beatmaps_by_collections: false,
            merge_collection_names: true,
            selected_collection_keys: Some(Vec::new()),
        },
    );
    assert_eq!(set_ids(&m_b), vec![1001, 9001, 9002]);
    assert!(m_b.collections.is_empty());

    // (c) Unified Beatmaps OFF + Collections ON (Q2 / D-06) -> only selected collection's online IDs
    let m_c = run_case(
        &mut conn,
        "case_c.bbak",
        UnifiedBackupRequest {
            target: BackupOutputTarget::SingleManifestFile {
                file_path: String::new(),
            },
            source_client: ClientSourceType::Stable,
            include_beatmaps: false,
            backup_online_ids: true,
            backup_local_beatmaps: false,
            package_all_beatmaps: false,
            backup_selected_map_replays: false,
            include_orphaned_and_exported_replays: false,
            selected_set_ids: None,
            selected_skin_ids: None,
            merge_duplicate_skins: false,
            include_collections: true,
            filter_beatmaps_by_collections: false,
            merge_collection_names: true,
            selected_collection_keys: Some(vec!["stable:Fav".to_string()]),
        },
    );
    assert_eq!(set_ids(&m_c), vec![1001, 2002]);
    assert_eq!(col_names(&m_c), vec!["Fav"]);

    // (d) Standalone Collections tab (`filter_beatmaps_by_collections: true`)
    let m_d = run_case(
        &mut conn,
        "case_d.bbak",
        UnifiedBackupRequest {
            target: BackupOutputTarget::SingleManifestFile {
                file_path: String::new(),
            },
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
            include_collections: true,
            filter_beatmaps_by_collections: true,
            merge_collection_names: true,
            selected_collection_keys: Some(vec!["stable:Fav".to_string()]),
        },
    );
    assert_eq!(set_ids(&m_d), vec![1001, 2002]);
    assert_eq!(col_names(&m_d), vec!["Fav"]);
}

// TC-12 (`FR-03`, `BUG-09`, Q1): Hybrid export disambiguates colliding names without colliding
// against an existing `"Favorites (stable)"`, merges cleanly with `source: Some(Both)`, and keeps
// backward compatibility deserializing legacy `.bbak` v3 JSON missing `source`.
#[test]
fn tc12_hybrid_collection_disambiguation_avoids_suffix_collision_and_supports_legacy_json() {
    let mut conn = open_memory_db();
    replace_source_collections(
        &mut conn,
        "stable",
        &[
            (
                "Favorites".to_string(),
                vec!["m1".to_string(), "m_shared".to_string()],
            ),
            (
                "Favorites (stable)".to_string(),
                vec!["m_existing_suffix".to_string()],
            ),
            ("StableOnly".to_string(), vec!["m_s".to_string()]),
        ],
    )
    .unwrap();
    replace_source_collections(
        &mut conn,
        "lazer",
        &[
            (
                "Favorites".to_string(),
                vec!["m2".to_string(), "m_shared".to_string()],
            ),
            ("LazerOnly".to_string(), vec!["m_l".to_string()]),
        ],
    )
    .unwrap();

    let temp = tempfile::tempdir().unwrap();
    let split_file = temp.path().join("split.bbak");
    execute_unified_backup(
        &mut conn,
        &AppSettings::default(),
        &UnifiedBackupRequest {
            target: BackupOutputTarget::SingleManifestFile {
                file_path: split_file.to_string_lossy().to_string(),
            },
            source_client: ClientSourceType::Hybrid,
            include_beatmaps: false,
            backup_online_ids: false,
            backup_local_beatmaps: false,
            package_all_beatmaps: false,
            backup_selected_map_replays: false,
            include_orphaned_and_exported_replays: false,
            selected_set_ids: None,
            selected_skin_ids: None,
            merge_duplicate_skins: false,
            include_collections: true,
            filter_beatmaps_by_collections: false,
            merge_collection_names: false,
            selected_collection_keys: None,
        },
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        &mut |_| {},
    )
    .unwrap();

    let split_manifest: BbakManifestV3 =
        serde_json::from_str(&fs::read_to_string(&split_file).unwrap()).unwrap();
    let split_names: HashSet<String> = split_manifest
        .collections
        .iter()
        .map(|c| c.name.clone())
        .collect();
    assert_eq!(split_names.len(), split_manifest.collections.len());
    assert!(split_names.contains("StableOnly"));
    assert!(split_names.contains("LazerOnly"));
    assert!(split_names.contains("Favorites (stable)"));
    assert!(split_names.contains("Favorites (stable) (2)"));
    assert!(split_names.contains("Favorites (lazer)"));

    let merge_file = temp.path().join("merge.bbak");
    execute_unified_backup(
        &mut conn,
        &AppSettings::default(),
        &UnifiedBackupRequest {
            target: BackupOutputTarget::SingleManifestFile {
                file_path: merge_file.to_string_lossy().to_string(),
            },
            source_client: ClientSourceType::Hybrid,
            include_beatmaps: false,
            backup_online_ids: false,
            backup_local_beatmaps: false,
            package_all_beatmaps: false,
            backup_selected_map_replays: false,
            include_orphaned_and_exported_replays: false,
            selected_set_ids: None,
            selected_skin_ids: None,
            merge_duplicate_skins: false,
            include_collections: true,
            filter_beatmaps_by_collections: false,
            merge_collection_names: true,
            selected_collection_keys: None,
        },
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        &mut |_| {},
    )
    .unwrap();
    let merge_manifest: BbakManifestV3 =
        serde_json::from_str(&fs::read_to_string(&merge_file).unwrap()).unwrap();
    let merged_fav = merge_manifest
        .collections
        .iter()
        .find(|c| c.name == "Favorites")
        .unwrap();
    assert_eq!(merged_fav.source, Some(CollectionExportSource::Both));
    assert_eq!(merged_fav.md5_list.len(), 3);

    // Legacy JSON without `source` deserializes cleanly
    let legacy_item: BbakCollectionItem =
        serde_json::from_str(r#"{"name":"Old","md5List":["abc"]}"#).unwrap();
    assert_eq!(legacy_item.source, None);
}

fn write_manifest_bundle(dir: &std::path::Path, collections: Vec<BbakCollectionItem>) {
    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: "0.1.0".to_string(),
        created_at: "2026-12-26T00:00:00Z".to_string(),
        source_client: ClientSourceType::Hybrid,
        metadata: BackupSummaryMetadata::default(),
        sets: Vec::new(),
        collections,
        skins: Vec::new(),
        scores: Vec::new(),
        pinned_dependencies: Vec::new(),
    };
    fs::write(
        dir.join("manifest.bbak"),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
}

// TC-13 (`FR-03`, `BUG-09`): Restore Stable (`CollectionMergeMode::Union`) preserves both
// disambiguated Spec-003 collections and legacy dual `source: None` duplicate collections.
#[test]
fn tc13_restore_stable_union_preserves_disambiguated_and_legacy_duplicate_collections() {
    let temp = tempfile::tempdir().unwrap();
    let bundle_dir = temp.path().join("bundle");
    let stable_dir = temp.path().join("stable");
    fs::create_dir_all(&bundle_dir).unwrap();
    fs::create_dir_all(&stable_dir).unwrap();

    write_stable_collections(
        stable_dir.join("collection.db"),
        &StableCollectionDatabase {
            version: 20_250_108,
            collections: vec![StableCollection {
                name: "Favorites (stable)".to_string(),
                beatmap_md5s: vec!["existing_md5".to_string()],
            }],
        },
        false,
    )
    .unwrap();

    write_manifest_bundle(
        &bundle_dir,
        vec![
            BbakCollectionItem {
                name: "Favorites (stable)".to_string(),
                source: Some(CollectionExportSource::Stable),
                md5_list: vec!["spec003_s".to_string()],
            },
            BbakCollectionItem {
                name: "Favorites (lazer)".to_string(),
                source: Some(CollectionExportSource::Lazer),
                md5_list: vec!["spec003_l".to_string()],
            },
            BbakCollectionItem {
                name: "LegacyDup".to_string(),
                source: None,
                md5_list: vec!["leg_1".to_string()],
            },
            BbakCollectionItem {
                name: "LegacyDup".to_string(),
                source: None,
                md5_list: vec!["leg_2".to_string()],
            },
        ],
    );

    restore_stable_installation(
        &bundle_dir,
        &stable_dir,
        &default_restore_options(CollectionMergeMode::Union),
        |_, _, _| {},
    )
    .unwrap();

    let db = read_stable_collections(stable_dir.join("collection.db"), false).unwrap();
    assert!(stable_dir.join("collection.db.bak").is_file());
    let names: HashSet<String> = db.collections.iter().map(|c| c.name.clone()).collect();
    assert_eq!(names.len(), 4);
    assert!(names.contains("Favorites (stable)"));
    assert!(names.contains("Favorites (lazer)"));
    assert!(names.contains("LegacyDup"));
    assert!(names.contains("LegacyDup (2)"));
}

// TC-14 (`FR-03`, `BUG-09`): Restore Stable (`CollectionMergeMode::SourceOnly`) does not clobber
// the first entry's MD5s when restoring duplicate-named collections.
#[test]
fn tc14_restore_stable_source_only_does_not_clobber_duplicate_collections() {
    let temp = tempfile::tempdir().unwrap();
    let bundle_dir = temp.path().join("bundle");
    let stable_dir = temp.path().join("stable");
    fs::create_dir_all(&bundle_dir).unwrap();
    fs::create_dir_all(&stable_dir).unwrap();

    write_manifest_bundle(
        &bundle_dir,
        vec![
            BbakCollectionItem {
                name: "Favorites".to_string(),
                source: None,
                md5_list: vec!["first_md5".to_string()],
            },
            BbakCollectionItem {
                name: "Favorites".to_string(),
                source: None,
                md5_list: vec!["second_md5".to_string()],
            },
        ],
    );

    restore_stable_installation(
        &bundle_dir,
        &stable_dir,
        &default_restore_options(CollectionMergeMode::SourceOnly),
        |_, _, _| {},
    )
    .unwrap();

    let db = read_stable_collections(stable_dir.join("collection.db"), false).unwrap();
    assert_eq!(db.collections.len(), 2);
    assert_eq!(
        db.collections[0].beatmap_md5s,
        vec!["first_md5".to_string()]
    );
    assert_eq!(
        db.collections[1].beatmap_md5s,
        vec!["second_md5".to_string()]
    );
    assert_ne!(db.collections[0].name, db.collections[1].name);
    assert!(stable_dir.join("collection.db.bak").is_file());
}

// TC-15 (`FR-03`, `BUG-09`): Restore Stable (`CollectionMergeMode::TargetOverride`) does not drop
// the second duplicate-named collection when target is empty.
#[test]
fn tc15_restore_stable_target_override_does_not_drop_second_duplicate_collection() {
    let temp = tempfile::tempdir().unwrap();
    let bundle_dir = temp.path().join("bundle");
    let stable_dir = temp.path().join("stable");
    fs::create_dir_all(&bundle_dir).unwrap();
    fs::create_dir_all(&stable_dir).unwrap();

    write_manifest_bundle(
        &bundle_dir,
        vec![
            BbakCollectionItem {
                name: "Favorites".to_string(),
                source: None,
                md5_list: vec!["first_md5".to_string()],
            },
            BbakCollectionItem {
                name: "Favorites".to_string(),
                source: None,
                md5_list: vec!["second_md5".to_string()],
            },
        ],
    );

    restore_stable_installation(
        &bundle_dir,
        &stable_dir,
        &default_restore_options(CollectionMergeMode::TargetOverride),
        |_, _, _| {},
    )
    .unwrap();

    let db = read_stable_collections(stable_dir.join("collection.db"), false).unwrap();
    assert_eq!(db.collections.len(), 2);
    assert_eq!(
        db.collections[0].beatmap_md5s,
        vec!["first_md5".to_string()]
    );
    assert_eq!(
        db.collections[1].beatmap_md5s,
        vec!["second_md5".to_string()]
    );
    assert_ne!(db.collections[0].name, db.collections[1].name);
}

// TC-16 (`FR-03`, `BUG-09`): `build_lazer_staged_collections` disambiguates colliding names
// including pre-existing `"Favorites (stable)"` and legacy `source: None` duplicates.
#[test]
fn tc16_lazer_staging_collections_disambiguates_duplicate_and_legacy_manifests() {
    let db = build_lazer_staged_collections(&[
        BbakCollectionItem {
            name: "Favorites (stable)".to_string(),
            source: Some(CollectionExportSource::Stable),
            md5_list: vec!["m0".to_string()],
        },
        BbakCollectionItem {
            name: "Favorites".to_string(),
            source: Some(CollectionExportSource::Stable),
            md5_list: vec!["m1".to_string()],
        },
        BbakCollectionItem {
            name: "Favorites".to_string(),
            source: Some(CollectionExportSource::Lazer),
            md5_list: vec!["m2".to_string()],
        },
        BbakCollectionItem {
            name: "Legacy".to_string(),
            source: None,
            md5_list: vec!["m3".to_string()],
        },
        BbakCollectionItem {
            name: "Legacy".to_string(),
            source: None,
            md5_list: vec!["m4".to_string()],
        },
    ]);

    let names: HashSet<String> = db.collections.iter().map(|c| c.name.clone()).collect();
    assert_eq!(names.len(), 5);
    assert_eq!(db.collections[0].beatmap_md5s, vec!["m0".to_string()]);
    assert_eq!(db.collections[1].beatmap_md5s, vec!["m1".to_string()]);
    assert_eq!(db.collections[2].beatmap_md5s, vec!["m2".to_string()]);
    assert_eq!(db.collections[3].beatmap_md5s, vec!["m3".to_string()]);
    assert_eq!(db.collections[4].beatmap_md5s, vec!["m4".to_string()]);
}
