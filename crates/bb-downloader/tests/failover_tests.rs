#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines
)]

use bb_core::models::download::{DownloadRequest, DownloadStatus, MirrorId};
use bb_downloader::error::DownloadError;
use bb_downloader::http_client::download_beatmapset_from_url;
use bb_downloader::queue_manager::DownloadQueueManager;
use std::io::Write;
use tempfile::tempdir;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn create_valid_osz_bytes(set_id: i64, artist: &str, title: &str) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buf);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file(format!("{artist} - {title}.osu"), options)
            .unwrap();
        let osu_content = format!(
            "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:{title}\nTitleUnicode:{title}\nArtist:{artist}\nArtistUnicode:{artist}\nCreator:TestMapper\nVersion:Normal\nSource:\nTags:\nBeatmapID:1\nBeatmapSetID:{set_id}\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:6\nApproachRate:7\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,2,0,60,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"
        );
        zip.write_all(osu_content.as_bytes()).unwrap();
        zip.finish().unwrap();
    }
    buf.into_inner()
}

#[tokio::test]
async fn test_fake_html_response_rejected() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();

    Mock::given(method("GET"))
        .and(path("/api/d/100"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(b"<html><body>Cloudflare Blocked</body></html>")
                .insert_header("content-type", "text/html; charset=utf-8"),
        )
        .mount(&server)
        .await;

    let client = reqwest::Client::new();
    let url = format!("{}/api/d/100", server.uri());

    let res = download_beatmapset_from_url(
        &client,
        MirrorId::OsuDirect,
        100,
        &url,
        None,
        dir.path(),
        Some("Fallback Title"),
        Some("Fallback Artist"),
        None,
        None,
    )
    .await;

    match res {
        Err(DownloadError::FakeHtmlPage { mirror }) => {
            assert_eq!(mirror, MirrorId::OsuDirect);
        }
        other => panic!("Expected FakeHtmlPage error, got: {:?}", other),
    }

    // Part file must be deleted on failure
    let part_file = dir.path().join("100.osz.part");
    assert!(!part_file.exists());
}

#[tokio::test]
async fn test_429_rate_limited_with_retry_after() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();

    Mock::given(method("GET"))
        .and(path("/d/200"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("retry-after", "12")
                .set_body_string("Rate limit exceeded"),
        )
        .mount(&server)
        .await;

    let client = reqwest::Client::new();
    let url = format!("{}/d/200", server.uri());

    let res = download_beatmapset_from_url(
        &client,
        MirrorId::Catboy,
        200,
        &url,
        None,
        dir.path(),
        None,
        None,
        None,
        None,
    )
    .await;

    match res {
        Err(DownloadError::RateLimited {
            mirror,
            retry_after_ms,
        }) => {
            assert_eq!(mirror, MirrorId::Catboy);
            assert_eq!(retry_after_ms, 12_000);
        }
        other => panic!("Expected RateLimited error, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_401_auth_invalid_on_beatconnect() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();

    Mock::given(method("GET"))
        .and(path("/b/300"))
        .respond_with(ResponseTemplate::new(401).set_body_string("Unauthorized API Key"))
        .mount(&server)
        .await;

    let client = reqwest::Client::new();
    let url = format!("{}/b/300", server.uri());

    let res = download_beatmapset_from_url(
        &client,
        MirrorId::Beatconnect,
        300,
        &url,
        Some("expired_token"),
        dir.path(),
        None,
        None,
        None,
        None,
    )
    .await;

    match res {
        Err(DownloadError::AuthInvalid { mirror }) => {
            assert_eq!(mirror, MirrorId::Beatconnect);
        }
        other => panic!("Expected AuthInvalid error, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_404_not_found_on_mirror() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();

    Mock::given(method("GET"))
        .and(path("/api/download/404"))
        .respond_with(ResponseTemplate::new(404).set_body_string("Beatmap not found"))
        .mount(&server)
        .await;

    let client = reqwest::Client::new();
    let url = format!("{}/api/download/404", server.uri());

    let res = download_beatmapset_from_url(
        &client,
        MirrorId::Nekoha,
        404,
        &url,
        None,
        dir.path(),
        None,
        None,
        None,
        None,
    )
    .await;

    match res {
        Err(DownloadError::NotFoundOnMirror {
            mirror,
            beatmapset_id,
        }) => {
            assert_eq!(mirror, MirrorId::Nekoha);
            assert_eq!(beatmapset_id, 404);
        }
        other => panic!("Expected NotFoundOnMirror error, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_successful_download_with_metadata_and_atomic_rename() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let osz_bytes = create_valid_osz_bytes(2_153_425, "Megumin", "Make It Funky Now");

    Mock::given(method("GET"))
        .and(path("/api/d/2153425"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/octet-stream")
                .insert_header("content-length", osz_bytes.len().to_string())
                .set_body_bytes(osz_bytes),
        )
        .mount(&server)
        .await;

    let client = reqwest::Client::new();
    let url = format!("{}/api/d/2153425", server.uri());

    let res = download_beatmapset_from_url(
        &client,
        MirrorId::OsuDirect,
        2_153_425,
        &url,
        None,
        dir.path(),
        None,
        None,
        None,
        None,
    )
    .await
    .unwrap();

    assert_eq!(res.artist, "Megumin");
    assert_eq!(res.title, "Make It Funky Now");
    assert_eq!(res.filename, "2153425 Megumin - Make It Funky Now.osz");
    assert!(res.final_path.exists());

    // Part file must no longer exist
    let part_file = dir.path().join("2153425.osz.part");
    assert!(!part_file.exists());
}

#[tokio::test]
async fn test_queue_lifecycle_pause_resume_cancel() {
    let dir = tempdir().unwrap();
    let snapshot_file = dir.path().join("queue.json");

    let manager = DownloadQueueManager::new(
        dir.path().to_path_buf(),
        Some(snapshot_file.clone()),
        &[MirrorId::OsuDirect, MirrorId::Nerinyan],
        true,
    )
    .unwrap();

    // 1. Enqueue
    let reqs = vec![
        DownloadRequest {
            beatmapset_id: 1001,
            title: Some("Song One".to_string()),
            artist: Some("Artist One".to_string()),
            creator: Some("Creator One".to_string()),
        },
        DownloadRequest {
            beatmapset_id: 1002,
            title: Some("Song Two".to_string()),
            artist: Some("Artist Two".to_string()),
            creator: Some("Creator Two".to_string()),
        },
    ];

    let enq_res = manager.enqueue_downloads(reqs, &[9_999]);
    assert_eq!(enq_res.enqueued_count, 2);
    assert_eq!(enq_res.skipped_existing_count, 0);

    // 2. Pause & Resume single
    manager.pause_download(1001);
    let q = manager.get_queue();
    assert_eq!(q[0].status, DownloadStatus::Paused);
    assert_eq!(q[1].status, DownloadStatus::Queued);

    manager.resume_download(1001);
    let q = manager.get_queue();
    assert_eq!(q[0].status, DownloadStatus::Queued);

    // 3. Pause all & Resume all
    manager.pause_all();
    let q = manager.get_queue();
    assert_eq!(q[0].status, DownloadStatus::Paused);
    assert_eq!(q[1].status, DownloadStatus::Paused);

    manager.resume_all();
    let q = manager.get_queue();
    assert_eq!(q[0].status, DownloadStatus::Queued);
    assert_eq!(q[1].status, DownloadStatus::Queued);

    // 4. Cancel
    manager.cancel_download(1001);
    let q = manager.get_queue();
    assert_eq!(q.len(), 1);
    assert_eq!(q[0].beatmapset_id, 1002);

    // 5. Persistence verified
    assert!(snapshot_file.exists());
}

#[tokio::test]
async fn test_concurrent_workers_and_mirror_load_balancing() {
    let mirror1 = MockServer::start().await;
    let mirror2 = MockServer::start().await;
    let dir = tempdir().unwrap();

    for set_id in [1001_i64, 1002, 1003, 1004] {
        let osz_bytes = create_valid_osz_bytes(set_id, "Artist", &format!("Title {set_id}"));
        Mock::given(method("GET"))
            .and(path(format!("/d/{set_id}")))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(std::time::Duration::from_millis(80))
                    .insert_header("content-type", "application/octet-stream")
                    .insert_header("content-length", osz_bytes.len().to_string())
                    .set_body_bytes(osz_bytes.clone()),
            )
            .mount(&mirror1)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/d/{set_id}")))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(std::time::Duration::from_millis(80))
                    .insert_header("content-type", "application/octet-stream")
                    .insert_header("content-length", osz_bytes.len().to_string())
                    .set_body_bytes(osz_bytes),
            )
            .mount(&mirror2)
            .await;
    }

    let manager = std::sync::Arc::new(
        DownloadQueueManager::new(
            dir.path().to_path_buf(),
            None,
            &[MirrorId::OsuDirect, MirrorId::Nerinyan],
            true,
        )
        .unwrap(),
    );
    manager.set_max_parallel_downloads(3);
    manager.set_mirror_url_override(MirrorId::OsuDirect, format!("{}/d/{{id}}", mirror1.uri()));
    manager.set_mirror_url_override(MirrorId::Nerinyan, format!("{}/d/{{id}}", mirror2.uri()));

    let completed_notify = std::sync::Arc::new(tokio::sync::Notify::new());
    let notify_clone = completed_notify.clone();
    let summary_slot = std::sync::Arc::new(parking_lot::Mutex::new(None));
    let summary_clone = summary_slot.clone();
    manager.set_on_queue_completed(Some(std::sync::Arc::new(move |summary| {
        *summary_clone.lock() = Some(summary);
        notify_clone.notify_one();
    })));

    let reqs = (1001_i64..=1004)
        .map(|id| DownloadRequest {
            beatmapset_id: id,
            title: Some(format!("Title {id}")),
            artist: Some("Artist".to_string()),
            creator: Some("Mapper".to_string()),
        })
        .collect();

    let enq = manager.enqueue_downloads(reqs, &[]);
    assert_eq!(enq.enqueued_count, 4);

    manager.start_workers();
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        completed_notify.notified(),
    )
    .await
    .expect("queue should finish concurrently within timeout");

    let queue = manager.get_queue();
    assert_eq!(queue.len(), 4);
    for item in &queue {
        assert_eq!(item.status, DownloadStatus::Completed);
        assert!(item
            .file_path
            .as_ref()
            .is_some_and(|p| std::path::Path::new(p).exists()));
        assert!(item.file_name.is_some());
        assert!(item.last_used_mirror.is_some());
    }

    let used_mirrors: std::collections::HashSet<_> =
        queue.iter().filter_map(|q| q.last_used_mirror).collect();
    assert!(
        used_mirrors.contains(&MirrorId::OsuDirect) && used_mirrors.contains(&MirrorId::Nerinyan),
        "Expected concurrent load balancing across both mirrors, got: {:?}",
        used_mirrors
    );

    let summary = summary_slot
        .lock()
        .clone()
        .expect("summary must be emitted");
    assert_eq!(summary.total, 4);
    assert_eq!(summary.success, 4);
    assert_eq!(summary.failed, 0);
}

#[tokio::test]
async fn test_transient_500_and_corrupt_zip_failover_succeeds_on_next_mirror() {
    let mirror1 = MockServer::start().await;
    let mirror2 = MockServer::start().await;
    let dir = tempdir().unwrap();

    let osz_10 = create_valid_osz_bytes(10, "Artist10", "Song10");
    let osz_20 = create_valid_osz_bytes(20, "Artist20", "Song20");

    // Mirror 1 returns 500 for set 10 and corrupt non-ZIP bytes for set 20
    Mock::given(method("GET"))
        .and(path("/d/10"))
        .respond_with(ResponseTemplate::new(500).set_body_string("Upstream error"))
        .mount(&mirror1)
        .await;
    Mock::given(method("GET"))
        .and(path("/d/20"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/octet-stream")
                .set_body_bytes(b"corrupted non-zip payload"),
        )
        .mount(&mirror1)
        .await;

    // Mirror 2 returns valid .osz for both
    Mock::given(method("GET"))
        .and(path("/d/10"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/octet-stream")
                .insert_header("content-length", osz_10.len().to_string())
                .set_body_bytes(osz_10),
        )
        .mount(&mirror2)
        .await;
    Mock::given(method("GET"))
        .and(path("/d/20"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/octet-stream")
                .insert_header("content-length", osz_20.len().to_string())
                .set_body_bytes(osz_20),
        )
        .mount(&mirror2)
        .await;

    let manager = DownloadQueueManager::new(
        dir.path().to_path_buf(),
        None,
        &[MirrorId::OsuDirect, MirrorId::Nerinyan],
        true,
    )
    .unwrap();
    manager.set_mirror_url_override(MirrorId::OsuDirect, format!("{}/d/{{id}}", mirror1.uri()));
    manager.set_mirror_url_override(MirrorId::Nerinyan, format!("{}/d/{{id}}", mirror2.uri()));

    let _ = manager.enqueue_downloads(
        vec![
            DownloadRequest {
                beatmapset_id: 10,
                title: None,
                artist: None,
                creator: None,
            },
            DownloadRequest {
                beatmapset_id: 20,
                title: None,
                artist: None,
                creator: None,
            },
        ],
        &[],
    );

    assert!(manager.process_next_task().await);
    assert!(manager.process_next_task().await);

    let queue = manager.get_queue();
    assert_eq!(queue[0].status, DownloadStatus::Completed);
    assert_eq!(queue[0].last_used_mirror, Some(MirrorId::Nerinyan));
    assert!(queue[0].file_path.is_some());

    assert_eq!(queue[1].status, DownloadStatus::Completed);
    assert_eq!(queue[1].last_used_mirror, Some(MirrorId::Nerinyan));
    assert!(queue[1].file_path.is_some());
}

#[tokio::test]
async fn test_beatconnect_401_downgrades_and_retries_guest_mode() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let osz_bytes = create_valid_osz_bytes(300, "GuestArtist", "GuestSong");

    // Request with Token header -> 401
    Mock::given(method("GET"))
        .and(path("/b/300"))
        .and(wiremock::matchers::header_exists("token"))
        .respond_with(ResponseTemplate::new(401).set_body_string("Invalid API key"))
        .mount(&server)
        .await;

    // Fallback Guest request without Token header -> 200
    Mock::given(method("GET"))
        .and(path("/b/300"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/octet-stream")
                .insert_header("content-length", osz_bytes.len().to_string())
                .set_body_bytes(osz_bytes),
        )
        .mount(&server)
        .await;

    let manager = DownloadQueueManager::new(
        dir.path().to_path_buf(),
        None,
        &[MirrorId::Beatconnect],
        true,
    )
    .unwrap();
    manager.set_beatconnect_token(Some("expired-token".to_string()));
    manager.set_mirror_url_override(MirrorId::Beatconnect, format!("{}/b/{{id}}", server.uri()));

    let _ = manager.enqueue_downloads(
        vec![DownloadRequest {
            beatmapset_id: 300,
            title: None,
            artist: None,
            creator: None,
        }],
        &[],
    );

    assert!(manager.process_next_task().await);
    assert!(!manager.has_beatconnect_token());

    let queue = manager.get_queue();
    assert_eq!(queue[0].status, DownloadStatus::Completed);
    assert_eq!(queue[0].last_used_mirror, Some(MirrorId::Beatconnect));
}

#[tokio::test]
async fn test_pause_retry_failed_and_recovery_lifecycle() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let snapshot_file = dir.path().join("download-queue.json");

    // Initially return 404 for set 500
    let guard = Mock::given(method("GET"))
        .and(path("/d/500"))
        .respond_with(ResponseTemplate::new(404))
        .mount_as_scoped(&server)
        .await;

    let manager = std::sync::Arc::new(
        DownloadQueueManager::new(
            dir.path().to_path_buf(),
            Some(snapshot_file.clone()),
            &[MirrorId::OsuDirect],
            true,
        )
        .unwrap(),
    );
    manager.set_mirror_url_override(MirrorId::OsuDirect, format!("{}/d/{{id}}", server.uri()));

    let _ = manager.enqueue_downloads(
        vec![DownloadRequest {
            beatmapset_id: 500,
            title: Some("Recoverable Song".to_string()),
            artist: Some("Recoverable Artist".to_string()),
            creator: None,
        }],
        &[],
    );

    assert!(manager.process_next_task().await);
    assert_eq!(manager.get_queue()[0].status, DownloadStatus::Failed);

    // Replace 404 mock with 200 valid .osz and test retry_failed
    drop(guard);
    let osz_bytes = create_valid_osz_bytes(500, "Recoverable Artist", "Recoverable Song");
    Mock::given(method("GET"))
        .and(path("/d/500"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/octet-stream")
                .insert_header("content-length", osz_bytes.len().to_string())
                .set_body_bytes(osz_bytes),
        )
        .mount(&server)
        .await;

    let retried = manager.retry_failed();
    assert_eq!(retried, 1);
    assert_eq!(manager.get_queue()[0].status, DownloadStatus::Queued);

    // Pause before processing
    manager.set_wait_for_downloads_on_pause(false);
    manager.pause_all();
    assert_eq!(manager.get_queue()[0].status, DownloadStatus::Paused);
    assert!(!manager.process_next_task().await);

    // Simulate restart from persisted snapshot -> recovery_pending must be true
    let recovered = DownloadQueueManager::new(
        dir.path().to_path_buf(),
        Some(snapshot_file),
        &[MirrorId::OsuDirect],
        true,
    )
    .unwrap();
    recovered.set_mirror_url_override(MirrorId::OsuDirect, format!("{}/d/{{id}}", server.uri()));

    let state = recovered.get_engine_state();
    assert!(state.recovery.can_resume);
    assert!(!state.runtime.has_queue);
    assert_eq!(recovered.get_active_queue().len(), 0);

    assert!(recovered.resolve_recovery(true));
    assert!(!recovered.get_engine_state().recovery.can_resume);
    assert_eq!(recovered.get_active_queue().len(), 1);
    assert!(recovered.process_next_task().await);
    assert_eq!(recovered.get_queue()[0].status, DownloadStatus::Completed);
}
