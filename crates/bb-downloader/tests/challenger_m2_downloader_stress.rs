#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_core::models::download::MirrorId;
use bb_downloader::{mirrors::parse_retry_after, DownloadError, OsuDirectClient};
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn test_stress_malformed_md5_inputs() {
    let mock_server = MockServer::start().await;

    // Standard 404 for unknown MD5
    Mock::given(method("GET"))
        .and(path("/api/md5/not_a_real_md5_hex"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));

    // 1. Empty and whitespace-only strings
    assert_eq!(client.resolve_md5("").await.unwrap(), None);
    assert_eq!(client.resolve_md5("   ").await.unwrap(), None);
    assert_eq!(client.resolve_md5("\t \n \r").await.unwrap(), None);

    // 2. Non-hex string that hits server and returns 404 -> Ok(None)
    let non_hex_result = client.resolve_md5("not_a_real_md5_hex").await.unwrap();
    assert_eq!(non_hex_result, None);

    // 3. String with raw spaces in the middle: "invalid md5 with spaces"
    // reqwest percent-encodes spaces in URL paths (%20) and sends to server.
    // When server returns 404, resolve_md5 gracefully returns Ok(None).
    let space_result = client.resolve_md5("invalid md5 with spaces").await;
    assert!(space_result.is_err() || space_result.unwrap().is_none());

    // 4. Path traversal attempt: "../../etc/passwd"
    // Should be safely handled by reqwest / HTTP layer without crashing
    let traversal_result = client.resolve_md5("../../etc/passwd").await;
    assert!(traversal_result.is_err() || traversal_result.unwrap().is_none());

    // 5. Extremely long string (10,000 characters)
    let long_hash = "a".repeat(10_000);
    let long_result = client.resolve_md5(&long_hash).await;
    assert!(long_result.is_err() || long_result.unwrap().is_none());
}

#[tokio::test]
async fn test_stress_server_timeout() {
    let mock_server = MockServer::start().await;

    let slow_md5 = "aaaa0000bbbb1111cccc2222dddd3333";

    // Simulate slow server that delays 500ms
    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{slow_md5}")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(500))
                .set_body_json(serde_json::json!({ "ParentSetID": 100, "BeatmapID": 200 })),
        )
        .mount(&mock_server)
        .await;

    // Create client with strict 50ms timeout
    let reqwest_client = reqwest::Client::builder()
        .timeout(Duration::from_millis(50))
        .build()
        .unwrap();

    let client =
        OsuDirectClient::with_client(reqwest_client, format!("{}/api/md5", mock_server.uri()));

    let start = std::time::Instant::now();
    let result = client.resolve_md5(slow_md5).await;
    let elapsed = start.elapsed();

    // Verify it timed out quickly
    assert!(
        elapsed < Duration::from_millis(300),
        "Expected timeout in < 300ms, took {elapsed:?}"
    );

    match result {
        Err(DownloadError::Http(e)) => {
            assert!(e.is_timeout(), "Expected reqwest timeout error, got: {e:?}");
        }
        other => panic!("Expected DownloadError::Http with timeout, got: {other:?}"),
    }
}

#[tokio::test]
async fn test_stress_429_retry_after_header_formats() {
    let mock_server = MockServer::start().await;

    // Test cases for 429 Retry-After headers:
    // (Header value, expected cooldown in ms)
    let test_cases = vec![
        // Standard integer seconds
        ("120", 120_000),
        ("90", 90_000),
        // Below minimum (60s) -> should be clamped to 60_000
        ("10", 60_000),
        ("1", 60_000),
        // Zero seconds -> should be clamped to 60_000
        ("0", 60_000),
        // Negative seconds -> parse fails -> fallback to 60_000
        ("-10", 60_000),
        ("-60", 60_000),
        // Whitespace around number
        ("  75  ", 75_000),
        // Decimal / float -> parse fails -> fallback to 60_000
        ("45.5", 60_000),
        // RFC 7231 HTTP-Date format -> fallback to 60_000
        ("Wed, 21 Oct 2026 07:28:00 GMT", 60_000),
        // Arbitrary non-numeric text -> fallback to 60_000
        ("too-many-requests", 60_000),
        // Empty header -> fallback to 60_000
        ("", 60_000),
        // Large valid value (24 hours)
        ("86400", 86_400_000),
    ];

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));

    for (idx, (header_val, expected_ms)) in test_cases.into_iter().enumerate() {
        let md5_input = format!("{:0>32x}", idx + 1);
        let test_path = format!("/api/md5/{md5_input}");

        let mut template = ResponseTemplate::new(429);
        if !header_val.is_empty() {
            template = template.append_header("Retry-After", header_val);
        }

        Mock::given(method("GET"))
            .and(path(&test_path))
            .respond_with(template)
            .expect(1)
            .mount(&mock_server)
            .await;

        // Reset rate limit before each test case
        client.reset_rate_limit();
        assert!(client.is_rate_limited().is_none());

        let result = client.resolve_md5(&md5_input).await;

        match result {
            Err(DownloadError::RateLimited {
                mirror,
                retry_after_ms,
            }) => {
                assert_eq!(mirror, MirrorId::OsuDirect);
                assert_eq!(
                    retry_after_ms, expected_ms,
                    "For header '{header_val}', expected {expected_ms}ms but got {retry_after_ms}ms"
                );
            }
            other => panic!("For header '{header_val}', expected RateLimited, got {other:?}"),
        }

        // Verify pre-request check rejects next call immediately
        assert!(client.is_rate_limited().is_some());
    }
}

#[tokio::test]
async fn test_stress_500_server_errors_and_malformed_json() {
    let mock_server = MockServer::start().await;

    // HTTP 500
    Mock::given(method("GET"))
        .and(path("/api/md5/50000000000000000000000000000000"))
        .respond_with(ResponseTemplate::new(500).set_body_string("Internal Server Error"))
        .mount(&mock_server)
        .await;

    // HTTP 502 Bad Gateway
    Mock::given(method("GET"))
        .and(path("/api/md5/50200000000000000000000000000000"))
        .respond_with(ResponseTemplate::new(502).set_body_string("Bad Gateway"))
        .mount(&mock_server)
        .await;

    // HTTP 503 Service Unavailable
    Mock::given(method("GET"))
        .and(path("/api/md5/50300000000000000000000000000000"))
        .respond_with(ResponseTemplate::new(503).set_body_string("Service Unavailable"))
        .mount(&mock_server)
        .await;

    // HTTP 504 Gateway Timeout
    Mock::given(method("GET"))
        .and(path("/api/md5/50400000000000000000000000000000"))
        .respond_with(ResponseTemplate::new(504).set_body_string("Gateway Timeout"))
        .mount(&mock_server)
        .await;

    // HTTP 200 with invalid JSON body
    Mock::given(method("GET"))
        .and(path("/api/md5/11111111111111111111111111111111"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not a json payload"))
        .mount(&mock_server)
        .await;

    // HTTP 200 with non-positive / null IDs
    Mock::given(method("GET"))
        .and(path("/api/md5/22222222222222222222222222222222"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ParentSetID": 0,
            "BeatmapID": -10
        })))
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));

    // Test 500
    match client.resolve_md5("50000000000000000000000000000000").await {
        Err(DownloadError::HttpStatus { status: 500, .. }) => {}
        other => panic!("Expected HttpStatus 500, got {other:?}"),
    }

    // Test 502
    match client.resolve_md5("50200000000000000000000000000000").await {
        Err(DownloadError::HttpStatus { status: 502, .. }) => {}
        other => panic!("Expected HttpStatus 502, got {other:?}"),
    }

    // Test 503
    match client.resolve_md5("50300000000000000000000000000000").await {
        Err(DownloadError::HttpStatus { status: 503, .. }) => {}
        other => panic!("Expected HttpStatus 503, got {other:?}"),
    }

    // Test 504
    match client.resolve_md5("50400000000000000000000000000000").await {
        Err(DownloadError::HttpStatus { status: 504, .. }) => {}
        other => panic!("Expected HttpStatus 504, got {other:?}"),
    }

    // Test invalid JSON (decode error)
    match client.resolve_md5("11111111111111111111111111111111").await {
        Err(DownloadError::Http(e)) => {
            assert!(e.is_decode());
        }
        other => panic!("Expected DownloadError::Http(decode error), got {other:?}"),
    }

    // Test non-positive IDs -> returns Ok(None)
    let zero_res = client
        .resolve_md5("22222222222222222222222222222222")
        .await
        .unwrap();
    assert_eq!(zero_res, None);
}

#[test]
fn test_stress_parse_retry_after_extremes_and_overflow_protection() {
    // 1. Valid numbers
    assert_eq!(parse_retry_after("15"), Some(15_000));
    assert_eq!(parse_retry_after("0"), Some(0));
    assert_eq!(parse_retry_after("  60  "), Some(60_000));

    // 2. Non-numeric and malformed
    assert_eq!(parse_retry_after(""), None);
    assert_eq!(parse_retry_after("   "), None);
    assert_eq!(parse_retry_after("-10"), None);
    assert_eq!(parse_retry_after("abc"), None);
    assert_eq!(parse_retry_after("12.34"), None);

    // 3. Large values that fit within u64 after * 1000
    // 86,400s (1 day) -> 86,400,000ms
    assert_eq!(parse_retry_after("86400"), Some(86_400_000));
    // 1,000,000s -> 1,000,000,000ms
    assert_eq!(parse_retry_after("1000000"), Some(1_000_000_000));

    // 4. Adversarial Challenge: Extremely large values
    // What happens if the server returns u64::MAX or 999999999999999999?
    // Using checked_mul(1000).unwrap_or(u64::MAX) prevents multiplication overflow!
    let overflow_input = "18446744073709551615"; // u64::MAX
    let result = parse_retry_after(overflow_input);
    assert_eq!(
        result,
        Some(u64::MAX),
        "parse_retry_after must return Some(u64::MAX) on overflow"
    );
}

#[tokio::test]
async fn test_stress_429_overflow_in_resolve_md5() {
    let mock_server = MockServer::start().await;

    let overflow_md5 = "42900000000000000000000000000000";

    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{overflow_md5}")))
        .respond_with(
            ResponseTemplate::new(429)
                .append_header("Retry-After", "18446744073709551615")
                .set_body_string("rate limited"),
        )
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));

    let res = client.resolve_md5(overflow_md5).await;
    match res {
        Err(DownloadError::RateLimited {
            mirror,
            retry_after_ms,
        }) => {
            assert_eq!(mirror, MirrorId::OsuDirect);
            assert_eq!(
                retry_after_ms, 86_400_000,
                "Should clamp huge Retry-After to MAX_RATE_LIMIT_COOLDOWN_MS (86400000 ms)"
            );
        }
        other => panic!("Expected RateLimited with clamped 86400000ms, got {other:?}"),
    }
}
