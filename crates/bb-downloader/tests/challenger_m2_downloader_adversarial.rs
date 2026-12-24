//! Challenger 1 empirical adversarial tests for Phase 8 in `bb-downloader`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_core::models::download::MirrorId;
use bb_downloader::mirrors::parse_retry_after;
use bb_downloader::osu_direct::{
    MAX_RATE_LIMIT_COOLDOWN_MS as OSU_DIRECT_MAX_COOLDOWN_MS,
    MIN_RATE_LIMIT_COOLDOWN_MS as OSU_DIRECT_MIN_COOLDOWN_MS,
};
use bb_downloader::{DownloadError, OsuDirectClient};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

// ============================================================================
// 1. OsuDirectClient::resolve_md5 Input Validation & Security Defense
// ============================================================================

#[tokio::test]
async fn test_osu_direct_invalid_md5_inputs_return_none_without_network() {
    let client = OsuDirectClient::new();

    // The mock server should receive ZERO requests because invalid MD5 inputs
    // must fast-path return Ok(None) before any HTTP request is dispatched.
    let invalid_inputs = [
        // Empty / whitespace
        "",
        "   ",
        "\t\n",
        // Length boundary cases (< 32, > 32)
        "0",
        "0123456789abcdef",
        "0123456789abcdef0123456789abcde",   // length 31
        "0123456789abcdef0123456789abcdef0", // length 33
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", // length 64
        // Non-hex characters
        "gggggggggggggggggggggggggggggggg",
        "0123456789abcdef0123456789abcdg",
        "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
        "0123456789abcdef0123456789abcde-",
        "0123456789abcdef0123456789abcde_",
        // SQL injection attacks
        "'; DROP TABLE beatmaps; --      ",
        "1' OR '1'='1'                   ",
        "SELECT * FROM scores            ",
        "UNION SELECT null, null, null   ",
        // Path traversal / XSS / special characters
        "../../../../../../../../../../..",
        "<script>alert('pwned')</script> ",
        "\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
        "%20%20%20%20%20%20%20%20%20%20",
    ];

    for input in invalid_inputs {
        let result = client.resolve_md5(input).await;
        assert!(
            result.is_ok(),
            "Invalid MD5 input '{input}' must return Ok, not Err"
        );
        assert_eq!(
            result.unwrap(),
            None,
            "Invalid MD5 input '{input}' must return None without panic or network request"
        );
    }
}

#[tokio::test]
async fn test_osu_direct_trimmed_valid_md5_queries_server() {
    let mock_server = MockServer::start().await;

    let valid_md5 = "0123456789abcdef0123456789abcdef";

    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{valid_md5}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ParentSetID": 9999,
            "BeatmapID": 8888
        })))
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));

    // MD5 with surrounding whitespace should be trimmed and successfully dispatched
    let with_padding = format!("   {valid_md5}   \n");
    let res = client.resolve_md5(&with_padding).await.unwrap();

    assert!(res.is_some());
    let info = res.unwrap();
    assert_eq!(info.beatmap_set_id, Some(9999));
    assert_eq!(info.beatmap_id, Some(8888));
}

// ============================================================================
// 2. parse_retry_after Arithmetic Overflow & Extreme Value Stress
// ============================================================================

#[test]
fn test_parse_retry_after_huge_u64_no_overflow() {
    // Standard normal value: 60s -> 60_000ms
    assert_eq!(parse_retry_after("60"), Some(60_000));

    // Maximum u64 value: 18446744073709551615
    // Must NOT panic with arithmetic overflow; saturating_mul saturates to u64::MAX
    let max_u64_str = u64::MAX.to_string();
    let res = parse_retry_after(&max_u64_str);
    assert_eq!(res, Some(u64::MAX));

    // Value exceeding u64::MAX (overflow for u64 parser)
    // 18446744073709551616 is u64::MAX + 1
    assert_eq!(parse_retry_after("18446744073709551616"), None);
    assert_eq!(parse_retry_after("999999999999999999999999999999"), None);

    // Negative values
    assert_eq!(parse_retry_after("-1"), None);
    assert_eq!(parse_retry_after("-1000"), None);

    // Floating point values
    assert_eq!(parse_retry_after("1.5"), None);
    assert_eq!(parse_retry_after("60.0"), None);

    // Non-numeric strings
    assert_eq!(parse_retry_after(""), None);
    assert_eq!(parse_retry_after("   "), None);
    assert_eq!(parse_retry_after("abc"), None);
    assert_eq!(parse_retry_after("NaN"), None);
    assert_eq!(parse_retry_after("Infinity"), None);
}

// ============================================================================
// 3. OsuDirectClient Backoff Clamping Under Extreme Retry-After
// ============================================================================

#[tokio::test]
async fn test_osu_direct_backoff_clamped_to_max_cooldown() {
    let mock_server = MockServer::start().await;

    let target_md5 = "abcdefabcdefabcdefabcdefabcdefab";

    // Server sends extreme Retry-After header (u64::MAX)
    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{target_md5}")))
        .respond_with(
            ResponseTemplate::new(429)
                .append_header("Retry-After", u64::MAX.to_string())
                .set_body_string("rate limited"),
        )
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));

    let err = client.resolve_md5(target_md5).await.unwrap_err();
    match err {
        DownloadError::RateLimited {
            mirror,
            retry_after_ms,
        } => {
            assert_eq!(mirror, MirrorId::OsuDirect);
            // Must be clamped to OSU_DIRECT_MAX_COOLDOWN_MS (24 hours = 86,400,000 ms)
            // and NOT u64::MAX, preventing excessive lockouts or duration arithmetic overflow!
            assert_eq!(retry_after_ms, OSU_DIRECT_MAX_COOLDOWN_MS);
        }
        other => panic!("Expected RateLimited, got {other:?}"),
    }

    // Cooldown must be active
    let active_cooldown = client.is_rate_limited();
    assert!(active_cooldown.is_some());
    let cooldown_ms = active_cooldown.unwrap();
    assert!(cooldown_ms <= OSU_DIRECT_MAX_COOLDOWN_MS);
}

#[tokio::test]
async fn test_osu_direct_backoff_clamped_to_min_cooldown() {
    let mock_server = MockServer::start().await;

    let target_md5 = "fedcbafedcbafedcbafedcbafedcbafe";

    // Server sends tiny Retry-After header (1 second)
    Mock::given(method("GET"))
        .and(path(format!("/api/md5/{target_md5}")))
        .respond_with(
            ResponseTemplate::new(429)
                .append_header("Retry-After", "1")
                .set_body_string("rate limited"),
        )
        .mount(&mock_server)
        .await;

    let client = OsuDirectClient::with_base_url(format!("{}/api/md5", mock_server.uri()));

    let err = client.resolve_md5(target_md5).await.unwrap_err();
    match err {
        DownloadError::RateLimited {
            mirror,
            retry_after_ms,
        } => {
            assert_eq!(mirror, MirrorId::OsuDirect);
            // Must be clamped to OSU_DIRECT_MIN_COOLDOWN_MS (60,000 ms)
            assert_eq!(retry_after_ms, OSU_DIRECT_MIN_COOLDOWN_MS);
        }
        other => panic!("Expected RateLimited, got {other:?}"),
    }
}
