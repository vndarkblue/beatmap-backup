#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_core::models::download::MirrorId;
use bb_downloader::{DownloadError, OsuDirectClient, ResolvedMd5Info};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn test_osu_direct_200_ok_success() {
    let mock_server = MockServer::start().await;

    let response_body = serde_json::json!({
        "ParentSetID": 12345,
        "BeatmapID": 67890
    });

    let valid_md5 = "0123456789abcdef0123456789abcdef";

    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{valid_md5}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(response_body))
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));
    let result = client.resolve_md5(valid_md5).await.unwrap();

    assert_eq!(
        result,
        Some(ResolvedMd5Info {
            beatmap_id: Some(67890),
            beatmap_set_id: Some(12345),
        })
    );
}

#[tokio::test]
async fn test_osu_direct_404_not_found() {
    let mock_server = MockServer::start().await;

    let missing_md5 = "abcdef0123456789abcdef0123456789";

    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{missing_md5}")))
        .respond_with(ResponseTemplate::new(404))
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));
    let result = client.resolve_md5(missing_md5).await.unwrap();

    assert_eq!(result, None);
}

#[tokio::test]
async fn test_osu_direct_429_rate_limited_with_retry_after() {
    let mock_server = MockServer::start().await;

    let throttled_md5 = "11112222333344445555666677778888";

    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{throttled_md5}")))
        .respond_with(
            ResponseTemplate::new(429)
                .append_header("Retry-After", "90")
                .set_body_string("rate limit exceeded"),
        )
        .expect(1)
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));

    // 1. First call triggers 429
    let err = client.resolve_md5(throttled_md5).await.unwrap_err();
    match err {
        DownloadError::RateLimited {
            mirror,
            retry_after_ms,
        } => {
            assert_eq!(mirror, MirrorId::OsuDirect);
            assert_eq!(retry_after_ms, 90_000);
        }
        other => panic!("Expected RateLimited error, got {other:?}"),
    }

    assert!(client.is_rate_limited().is_some());

    // 2. Second call should immediately fail from local backoff without hitting the server
    let second_err = client.resolve_md5(throttled_md5).await.unwrap_err();
    match second_err {
        DownloadError::RateLimited { mirror, .. } => {
            assert_eq!(mirror, MirrorId::OsuDirect);
        }
        other => panic!("Expected RateLimited error on pre-check, got {other:?}"),
    }
}

#[tokio::test]
async fn test_osu_direct_429_minimum_60s_backoff() {
    let mock_server = MockServer::start().await;

    let short_md5 = "22223333444455556666777788889999";

    // Server says 5s, but policy requires minimum 60s
    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{short_md5}")))
        .respond_with(
            ResponseTemplate::new(429)
                .append_header("Retry-After", "5")
                .set_body_string("rate limited"),
        )
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));

    let err = client.resolve_md5(short_md5).await.unwrap_err();
    match err {
        DownloadError::RateLimited {
            mirror,
            retry_after_ms,
        } => {
            assert_eq!(mirror, MirrorId::OsuDirect);
            assert!(
                retry_after_ms >= 60_000,
                "Expected >= 60000ms, got {retry_after_ms}"
            );
        }
        other => panic!("Expected RateLimited error, got {other:?}"),
    }
}

#[tokio::test]
async fn test_osu_direct_empty_or_whitespace_md5() {
    let client = OsuDirectClient::new();

    let res1 = client.resolve_md5("").await.unwrap();
    assert_eq!(res1, None);

    let res2 = client.resolve_md5("   ").await.unwrap();
    assert_eq!(res2, None);

    // Invalid format / length / non-hex must return Ok(None) without network request
    let res3 = client.resolve_md5("12345").await.unwrap();
    assert_eq!(res3, None);

    let res4 = client
        .resolve_md5("not_a_hex_string_32_chars_long!!")
        .await
        .unwrap();
    assert_eq!(res4, None);

    let res5 = client
        .resolve_md5("0123456789abcdef0123456789abcdef0")
        .await
        .unwrap();
    assert_eq!(res5, None);
}

#[tokio::test]
async fn test_osu_direct_non_positive_ids_returns_none() {
    let mock_server = MockServer::start().await;

    let invalid_ids_md5 = "33334444555566667777888899990000";

    let response_body = serde_json::json!({
        "ParentSetID": -1,
        "BeatmapID": 0
    });

    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{invalid_ids_md5}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(response_body))
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));
    let result = client.resolve_md5(invalid_ids_md5).await.unwrap();

    assert_eq!(result, None);
}

#[tokio::test]
async fn test_osu_direct_500_server_error() {
    let mock_server = MockServer::start().await;

    let server_err_md5 = "44445555666677778888999900001111";

    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{server_err_md5}")))
        .respond_with(ResponseTemplate::new(500).set_body_string("Internal server error"))
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));
    let err = client.resolve_md5(server_err_md5).await.unwrap_err();

    match err {
        DownloadError::HttpStatus { status, .. } => {
            assert_eq!(status, 500);
        }
        other => panic!("Expected HttpStatus error, got {other:?}"),
    }
}
