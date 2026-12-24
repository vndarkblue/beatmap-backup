use crate::error::DownloadError;
use crate::mirrors::{
    build_mirror_headers, get_download_url, parse_retry_after, USER_AGENT_STRING,
};
use crate::speed_tracker::SpeedTracker;
use bb_core::models::download::{DownloadProgressPayload, MirrorId};
use bb_core::models::system::UpdateCheckResultDto;
use bb_fs::path_guards::sanitize_archive_filename;
use bb_fs::zip_verify::verify_osz_with_expected_len;
use bb_osu_db::osz_metadata::parse_osu_content;
use futures_util::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_TYPE, USER_AGENT};
use reqwest::StatusCode;
use serde::Deserialize;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use zip::ZipArchive;

pub const CONNECT_TIMEOUT_SEC: u64 = 15;
pub const CHUNK_READ_TIMEOUT_SEC: u64 = 30;
pub const TOTAL_TIMEOUT_SEC: u64 = 300;

/// Metadata and destination result of a completed, verified beatmap download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedBeatmapset {
    pub final_path: PathBuf,
    pub filename: String,
    pub artist: String,
    pub title: String,
    pub creator: String,
    pub bytes_written: u64,
}

/// Progress callback handler.
pub type ProgressCallback = Arc<dyn Fn(DownloadProgressPayload) + Send + Sync>;

/// Constructs a preconfigured `reqwest::Client` suitable for mirror streaming.
///
/// # Errors
/// Returns error if client building fails.
pub fn create_http_client() -> Result<reqwest::Client, DownloadError> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SEC))
        .timeout(Duration::from_secs(TOTAL_TIMEOUT_SEC))
        .build()
        .map_err(DownloadError::Http)
}

/// Downloads a single beatmapset from `mirror` to `<dest_dir>/<beatmapset_id>.osz.part`,
/// verifies its ZIP structure and byte integrity, extracts metadata from inner `.osu` file,
/// and atomically finalizes the `.osz` archive.
///
/// # Errors
/// Returns `DownloadError` on network, rate limit, fake HTML, or integrity failure.
#[allow(clippy::too_many_arguments)]
pub async fn download_beatmapset(
    client: &reqwest::Client,
    mirror: MirrorId,
    beatmapset_id: i64,
    no_video: bool,
    beatconnect_token: Option<&str>,
    dest_dir: &Path,
    initial_title: Option<&str>,
    initial_artist: Option<&str>,
    cancel_signal: Option<Arc<AtomicBool>>,
    on_progress: Option<ProgressCallback>,
) -> Result<DownloadedBeatmapset, DownloadError> {
    let download_url = get_download_url(mirror, beatmapset_id, no_video);
    download_beatmapset_from_url(
        client,
        mirror,
        beatmapset_id,
        &download_url,
        beatconnect_token,
        dest_dir,
        initial_title,
        initial_artist,
        cancel_signal,
        on_progress,
    )
    .await
}

fn parse_content_disposition_filename(header_val: &str) -> Option<String> {
    for part in header_val.split(';') {
        let trimmed = part.trim();
        if let Some(rest) = trimmed
            .strip_prefix("filename=")
            .or_else(|| trimmed.strip_prefix("FILENAME="))
        {
            let unquoted = rest.trim().trim_matches(['"', '\'']).trim();
            if !unquoted.is_empty() {
                return Some(unquoted.to_string());
            }
        }
    }
    None
}

fn parse_artist_title_from_filename(
    filename: &str,
    beatmapset_id: i64,
) -> (Option<String>, Option<String>) {
    let without_ext = filename
        .strip_suffix(".osz")
        .or_else(|| filename.strip_suffix(".OSZ"))
        .unwrap_or(filename)
        .trim();

    let id_str = beatmapset_id.to_string();
    let stripped = without_ext
        .strip_prefix(&id_str)
        .map_or(without_ext, |s| s.trim_start_matches([' ', '-', '_']))
        .trim();

    if stripped.is_empty() || stripped.chars().all(|c| c.is_ascii_digit()) {
        return (None, None);
    }

    if let Some((artist, title)) = stripped.split_once(" - ") {
        let a = artist.trim();
        let t = title.trim();
        return (
            (!a.is_empty()).then(|| a.to_string()),
            (!t.is_empty()).then(|| t.to_string()),
        );
    }

    (None, Some(stripped.to_string()))
}

/// Downloads a beatmapset from a specific URL. Useful for mirror redirection and mock integration tests.
///
/// # Errors
/// Returns `DownloadError` on network, rate limit, fake HTML, or integrity failure.
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub async fn download_beatmapset_from_url(
    client: &reqwest::Client,
    mirror: MirrorId,
    beatmapset_id: i64,
    download_url: &str,
    beatconnect_token: Option<&str>,
    dest_dir: &Path,
    initial_title: Option<&str>,
    initial_artist: Option<&str>,
    cancel_signal: Option<Arc<AtomicBool>>,
    on_progress: Option<ProgressCallback>,
) -> Result<DownloadedBeatmapset, DownloadError> {
    let effective_dest_dir = if !dest_dir.as_os_str().is_empty() && dest_dir.parent().is_none() {
        dest_dir.join("osu-beatmaps")
    } else {
        dest_dir.to_path_buf()
    };
    tokio::fs::create_dir_all(&effective_dest_dir).await?;

    let headers = build_mirror_headers(mirror, beatconnect_token);
    let part_path = effective_dest_dir.join(format!("{beatmapset_id}.osz.part"));

    // 1. Dispatch HTTP GET
    let response = client
        .get(download_url)
        .headers(headers)
        .send()
        .await
        .map_err(DownloadError::Http)?;

    let status = response.status();

    // 2. Classify HTTP Status
    if status == StatusCode::UNAUTHORIZED {
        return Err(DownloadError::AuthInvalid { mirror });
    }

    if status == StatusCode::TOO_MANY_REQUESTS {
        let retry_after_ms = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(parse_retry_after)
            .unwrap_or(crate::mirrors::BASE_RATE_LIMIT_COOLDOWN_MS);

        return Err(DownloadError::RateLimited {
            mirror,
            retry_after_ms,
        });
    }

    if status == StatusCode::NOT_FOUND
        || status == StatusCode::GONE
        || status == StatusCode::BAD_REQUEST
        || status == StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS
    {
        return Err(DownloadError::NotFoundOnMirror {
            mirror,
            beatmapset_id,
        });
    }

    if !status.is_success() {
        return Err(DownloadError::HttpStatus {
            status: status.as_u16(),
            message: status.to_string(),
            retry_after_ms: None,
        });
    }

    // 3. Inspect Content-Type: reject fake HTML maintenance pages
    if let Some(ct) = response.headers().get(CONTENT_TYPE) {
        if let Ok(ct_str) = ct.to_str() {
            let lower = ct_str.to_ascii_lowercase();
            if lower.contains("text/html") || lower.contains("application/xhtml") {
                return Err(DownloadError::FakeHtmlPage { mirror });
            }
        }
    }

    let content_disposition_filename = response
        .headers()
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_disposition_filename);

    let expected_len = response.content_length();

    // 4. Stream to .part file
    let mut file = tokio::fs::File::create(&part_path).await?;
    let mut stream = response.bytes_stream();
    let mut speed_tracker = SpeedTracker::new(0.3);
    let mut last_progress_emit = Instant::now();

    let stream_result: Result<(), DownloadError> = async {
        loop {
            // Check cancellation signal
            if let Some(ref cancel) = cancel_signal {
                if cancel.load(Ordering::Relaxed) {
                    return Err(DownloadError::Cancelled);
                }
            }

            // Read chunk with 30-second stall timeout
            let chunk_opt =
                tokio::time::timeout(Duration::from_secs(CHUNK_READ_TIMEOUT_SEC), stream.next())
                    .await
                    .map_err(|_| DownloadError::HttpStatus {
                        status: 408,
                        message: "Download stalled (no data received in 30 seconds)".to_string(),
                        retry_after_ms: None,
                    })?;

            match chunk_opt {
                Some(chunk_res) => {
                    let chunk = chunk_res.map_err(DownloadError::Http)?;
                    file.write_all(&chunk).await?;
                    speed_tracker.record_bytes(chunk.len() as u64);

                    let now = Instant::now();
                    if now.duration_since(last_progress_emit) >= Duration::from_millis(250) {
                        last_progress_emit = now;
                        let tick_stats = speed_tracker.tick(expected_len.unwrap_or(0), now);
                        if let Some(ref cb) = on_progress {
                            cb(DownloadProgressPayload {
                                beatmapset_id,
                                bytes_downloaded: tick_stats.downloaded_bytes,
                                total_bytes: expected_len.unwrap_or(0),
                                speed_bytes_per_sec: tick_stats.speed_bytes_per_sec,
                                progress: tick_stats.progress_pct,
                            });
                        }
                    }
                }
                None => break,
            }
        }

        file.flush().await?;
        drop(file);
        Ok(())
    }
    .await;

    if let Err(e) = stream_result {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(e);
    }

    let downloaded_bytes = speed_tracker.total_bytes();

    // 5. Verification: ZIP structure and expected byte count
    let verify_res = verify_osz_with_expected_len(&part_path, expected_len);
    if let Err(err) = verify_res {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(DownloadError::Fs(err));
    }

    // 6. Extract metadata from first `.osu` file in archive
    let mut artist = initial_artist.unwrap_or("").to_string();
    let mut title = initial_title.unwrap_or("").to_string();
    let mut creator = String::new();

    if let Ok(file_std) = File::open(&part_path) {
        if let Ok(mut archive) = ZipArchive::new(file_std) {
            for i in 0..archive.len() {
                if let Ok(mut entry) = archive.by_index(i) {
                    if entry.name().to_ascii_lowercase().ends_with(".osu") {
                        let mut content = String::new();
                        if entry.read_to_string(&mut content).is_ok() {
                            if let Ok(meta) = parse_osu_content(&content) {
                                if artist.is_empty() {
                                    artist = meta.artist;
                                }
                                if title.is_empty() {
                                    title = meta.title;
                                }
                                if creator.is_empty() {
                                    creator = meta.creator;
                                }
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    if (artist.is_empty() || title.is_empty()) && content_disposition_filename.is_some() {
        if let Some(ref cd_name) = content_disposition_filename {
            let (cd_artist, cd_title) = parse_artist_title_from_filename(cd_name, beatmapset_id);
            if artist.is_empty() {
                if let Some(a) = cd_artist {
                    artist = a;
                }
            }
            if title.is_empty() {
                if let Some(t) = cd_title {
                    title = t;
                }
            }
        }
    }

    if artist.is_empty() {
        artist = "Unknown".to_string();
    }
    if title.is_empty() {
        title = format!("Beatmapset {beatmapset_id}");
    }

    // 7. Atomic Rename to final .osz filename
    let raw_name = format!("{beatmapset_id} {artist} - {title}.osz");
    let safe_filename = sanitize_archive_filename(&raw_name);
    let final_path = effective_dest_dir.join(&safe_filename);

    if let Err(err) = std::fs::rename(&part_path, &final_path) {
        let _ = std::fs::remove_file(&part_path);
        return Err(DownloadError::Io(err));
    }

    // Final 100% progress notification
    if let Some(ref cb) = on_progress {
        cb(DownloadProgressPayload {
            beatmapset_id,
            bytes_downloaded: downloaded_bytes,
            total_bytes: downloaded_bytes,
            speed_bytes_per_sec: 0,
            progress: 100.0,
        });
    }

    Ok(DownloadedBeatmapset {
        final_path,
        filename: safe_filename,
        artist,
        title,
        creator,
        bytes_written: downloaded_bytes,
    })
}

pub const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/vndarkblue/beatmap-backup/releases/latest";

#[derive(Debug, Deserialize)]
struct GithubReleaseResponse {
    tag_name: String,
    html_url: Option<String>,
    body: Option<String>,
    published_at: Option<String>,
}

/// Compares two semantic version strings (`"v1.2.3"` or `"1.2.3"`) and returns `true` if `candidate` > `current`.
#[must_use]
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let parse_parts = |v: &str| -> (u64, u64, u64) {
        let cleaned = v
            .trim()
            .trim_start_matches(['v', 'V'])
            .split(['-', '+'])
            .next()
            .unwrap_or("");
        let mut iter = cleaned.split('.').map(|s| s.parse::<u64>().unwrap_or(0));
        (
            iter.next().unwrap_or(0),
            iter.next().unwrap_or(0),
            iter.next().unwrap_or(0),
        )
    };

    parse_parts(candidate) > parse_parts(current)
}

/// Queries GitHub Releases API to check whether a newer release is available.
///
/// # Errors
/// Returns `DownloadError` if the HTTP client fails or GitHub API returns an error status.
pub async fn check_github_release(
    current_version: &str,
) -> Result<UpdateCheckResultDto, DownloadError> {
    let client = create_http_client()?;
    let resp = client
        .get(GITHUB_LATEST_RELEASE_URL)
        .header(USER_AGENT, USER_AGENT_STRING)
        .header(ACCEPT, "application/vnd.github+json")
        .timeout(Duration::from_secs(10))
        .send()
        .await?;

    let status = resp.status();
    if status == StatusCode::NOT_FOUND {
        return Ok(UpdateCheckResultDto {
            update_available: false,
            current_version: current_version.to_string(),
            latest_version: Some(current_version.to_string()),
            release_url: None,
            release_notes: None,
            published_at: None,
        });
    }

    if !status.is_success() {
        return Err(DownloadError::HttpStatus {
            status: status.as_u16(),
            message: format!("GitHub API returned HTTP {}", status.as_u16()),
            retry_after_ms: None,
        });
    }

    let release: GithubReleaseResponse = resp.json().await?;
    let latest_clean = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let update_available = is_newer_version(current_version, &latest_clean);

    Ok(UpdateCheckResultDto {
        update_available,
        current_version: current_version.to_string(),
        latest_version: Some(latest_clean),
        release_url: release.html_url,
        release_notes: release.body,
        published_at: release.published_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_newer_version() {
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("v1.2.3", "v1.2.4"));
        assert!(is_newer_version("1.2.3", "2.0.0"));
        assert!(!is_newer_version("1.2.3", "1.2.3"));
        assert!(!is_newer_version("1.3.0", "1.2.9"));
    }
}
