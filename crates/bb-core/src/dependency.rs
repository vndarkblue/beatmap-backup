//! Replay-driven dependency pinning (Chốt chặn 1) and missing map resolution/quarantine (Chốt chặn 2).

use crate::models::backup::{
    normalize_manifest_set_id, BbakScoreItem, ClientSourceType, DependencyPinReason,
    PinnedDependencyItem,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{HashMap, HashSet};

/// Candidate dependency record associated with a score or replay at backup time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReplayDependencyCandidate {
    pub score_id: String,
    pub beatmap_md5: String,
    pub beatmap_online_id: i32,
    pub beatmap_set_id: i32,
    pub player_name: String,
    #[serde(default)]
    pub replay_file_path: Option<String>,
    #[serde(default)]
    pub local_beatmap_id: Option<i32>,
    #[serde(default)]
    pub local_set_id: Option<i64>,
    #[serde(default)]
    pub diff_name: Option<String>,
    #[serde(default)]
    pub local_status: Option<String>,
    #[serde(default)]
    pub beatmap_title: Option<String>,
    #[serde(default)]
    pub beatmap_artist: Option<String>,
    #[serde(default)]
    pub beatmap_creator: Option<String>,
    #[serde(default)]
    pub set_folder_name: Option<String>,
    pub pin_reason: DependencyPinReason,
    #[serde(default)]
    pub source_client: ClientSourceType,
    #[serde(default)]
    pub lazer_uuid: Option<String>,
    #[serde(default)]
    pub is_locally_modified: bool,
}

/// Information on a local beatmapset that must be packaged into `.osz` at backup time.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalSetToPackage {
    pub set_id: i64,
    pub folder_name: Option<String>,
    pub artist: Option<String>,
    pub title: Option<String>,
    pub suggested_archive_name: String,
    #[serde(default)]
    pub source_client: ClientSourceType,
    #[serde(default)]
    pub lazer_uuid: Option<String>,
}

/// Backup-time dependency pinning plan produced by Chốt chặn 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChotChan1Plan {
    /// Local beatmapsets that must be packaged into .osz archives.
    pub sets_to_package_locally: Vec<LocalSetToPackage>,
    /// Unique online set IDs that can be re-downloaded from mirrors.
    pub online_set_ids: Vec<i32>,
    /// Pinned dependency manifest items to record in `BbakManifestV3`.
    pub pinned_dependencies: Vec<PinnedDependencyItem>,
    /// Candidates whose beatmap file was missing locally at backup time.
    pub orphaned_candidates: Vec<ReplayDependencyCandidate>,
}

fn extract_tags(s: &str) -> Vec<&str> {
    let mut tags = Vec::new();
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (start_idx, c) = chars[i];
        let closing = match c {
            '[' => Some(']'),
            '(' => Some(')'),
            '【' => Some('】'),
            '「' => Some('」'),
            _ => None,
        };
        if let Some(close_char) = closing {
            let inner_start = start_idx + c.len_utf8();
            let mut j = i + 1;
            while j < chars.len() {
                let (end_idx, end_c) = chars[j];
                if end_c == close_char {
                    tags.push(&s[inner_start..end_idx]);
                    i = j;
                    break;
                }
                j += 1;
            }
        }
        i += 1;
    }
    tags
}

fn has_rate_pattern(s: &str) -> bool {
    let bytes = s.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'x' || b == b'X' {
            if i == 0 {
                continue;
            }
            if !bytes[i - 1].is_ascii_digit() {
                continue;
            }
            if i + 1 < bytes.len() && bytes[i + 1].is_ascii_alphanumeric() {
                continue;
            }
            let mut j = i - 1;
            let mut has_dot = false;
            while j > 0 {
                let prev = bytes[j - 1];
                if prev.is_ascii_digit() {
                    j -= 1;
                } else if prev == b'.' && !has_dot {
                    has_dot = true;
                    j -= 1;
                } else {
                    break;
                }
            }
            if j > 0 && (bytes[j - 1].is_ascii_alphanumeric() || bytes[j - 1] == b'.') {
                continue;
            }
            return true;
        }
    }
    false
}

fn has_bpm_pattern(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut pos = 0;
    while let Some(idx) = lower[pos..].find("bpm") {
        let abs_idx = pos + idx;
        pos = abs_idx + 3;

        // Check if preceded by number (e.g. 200bpm, 240 bpm)
        let mut k = abs_idx;
        while k > 0 && bytes[k - 1] == b' ' {
            k -= 1;
        }
        let mut digits_before = 0;
        let mut num_start = k;
        while num_start > 0 && bytes[num_start - 1].is_ascii_digit() {
            num_start -= 1;
            digits_before += 1;
        }
        if digits_before > 0 {
            let valid_before = num_start == 0
                || (!bytes[num_start - 1].is_ascii_alphanumeric() && bytes[num_start - 1] != b'.');
            let valid_after =
                abs_idx + 3 == bytes.len() || !bytes[abs_idx + 3].is_ascii_alphanumeric();
            if valid_before && valid_after {
                return true;
            }
        }

        // Check if followed by number (e.g. bpm200, bpm 240, bpm: 200, bpm=200)
        let mut m = abs_idx + 3;
        while m < bytes.len() && (bytes[m] == b' ' || bytes[m] == b':' || bytes[m] == b'=') {
            m += 1;
        }
        let mut digits_after = 0;
        let mut num_end = m;
        while num_end < bytes.len() && bytes[num_end].is_ascii_digit() {
            num_end += 1;
            digits_after += 1;
        }
        if digits_after > 0 {
            let valid_before = abs_idx == 0
                || (!bytes[abs_idx - 1].is_ascii_alphanumeric() && bytes[abs_idx - 1] != b'.');
            let valid_after = num_end == bytes.len() || !bytes[num_end].is_ascii_alphanumeric();
            if valid_before && valid_after {
                return true;
            }
        }
    }
    false
}

/// Checks whether a difficulty name contains tags typical of trainer/speed modifications.
#[must_use]
pub fn is_trainer_diff_name(diff_name: &str) -> bool {
    let trimmed = diff_name.trim();
    if trimmed.is_empty() {
        return false;
    }

    let lower = trimmed.to_ascii_lowercase();

    // Direct trainer / pitch keywords
    if lower.contains("trainer")
        || lower.contains("speed edit")
        || lower.contains("pitch shift")
        || lower.contains("pitch +")
        || lower.contains("pitch -")
    {
        return true;
    }

    // Inspect tags enclosed in [...], (...), 【...】, 「...」
    let tags = extract_tags(trimmed);
    for tag in tags {
        let tag_trimmed = tag.trim();
        if tag_trimmed.is_empty() {
            continue;
        }
        let tag_lower = tag_trimmed.to_ascii_lowercase();
        if tag_lower.contains("trainer")
            || tag_lower.contains("speed")
            || tag_lower.contains("pitch")
            || has_rate_pattern(tag_trimmed)
            || has_bpm_pattern(tag_trimmed)
        {
            return true;
        }
    }

    false
}

/// Classifies a replay dependency pin reason based on local map properties.
#[must_use]
pub fn classify_pin_reason(
    diff_name: Option<&str>,
    status: Option<&str>,
    beatmap_set_id: i32,
    local_beatmap_id: Option<i32>,
    is_local_map_present: bool,
) -> DependencyPinReason {
    if !is_local_map_present {
        return DependencyPinReason::OrphanedLocal;
    }

    if let Some(diff) = diff_name {
        if is_trainer_diff_name(diff) {
            return DependencyPinReason::TrainerDiff;
        }
    }

    let is_modified = status.is_some_and(|s| {
        let lower = s.to_ascii_lowercase();
        lower == "locallymodified" || lower == "0"
    });

    if is_modified || beatmap_set_id <= 0 {
        return DependencyPinReason::LocallyEdited;
    }

    let is_clean_status = status.is_some_and(|s| {
        let lower = s.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "ranked" | "approved" | "qualified" | "loved" | "pending" | "graveyard"
        )
    });

    if beatmap_set_id > 0 && local_beatmap_id.unwrap_or(0) > 0 && is_clean_status {
        DependencyPinReason::CleanOnline
    } else {
        DependencyPinReason::OutdatedOnline
    }
}

/// Constructs a standardized `.osz` filename for a beatmapset.
#[must_use]
pub fn format_osz_archive_name(set_id: i64, artist: Option<&str>, title: Option<&str>) -> String {
    let artist_str = artist.unwrap_or("Unknown Artist").trim();
    let title_str = title.unwrap_or("Unknown Title").trim();
    if artist_str.is_empty() && title_str.is_empty() {
        format!("{set_id}.osz")
    } else {
        format!("{set_id} {artist_str} - {title_str}.osz")
    }
}

const fn source_client_sort_rank(source: ClientSourceType) -> u8 {
    match source {
        ClientSourceType::Stable => 0,
        ClientSourceType::Lazer => 1,
        ClientSourceType::Hybrid => 2,
    }
}

/// Executes Chốt chặn 1 planning logic:
/// Evaluates replay candidates and partitions them into local sets to package,
/// online set IDs to include in .bbak, and orphaned candidates.
#[must_use]
pub fn plan_chot_chan_1(candidates: &[ReplayDependencyCandidate]) -> ChotChan1Plan {
    let mut sets_to_package_map: HashMap<(ClientSourceType, i64), LocalSetToPackage> =
        HashMap::new();
    let mut online_set_ids_set: HashSet<i32> = HashSet::new();
    let mut pinned_dependencies: Vec<PinnedDependencyItem> = Vec::new();
    let mut orphaned_candidates: Vec<ReplayDependencyCandidate> = Vec::new();
    let mut seen_md5s: HashSet<String> = HashSet::new();

    for candidate in candidates {
        let md5_lower = candidate.beatmap_md5.to_ascii_lowercase();
        let is_first_for_md5 = seen_md5s.insert(md5_lower);

        let effective_set_id = candidate
            .local_set_id
            .unwrap_or_else(|| i64::from(candidate.beatmap_set_id));
        let manifest_set_id = normalize_manifest_set_id(effective_set_id);

        match candidate.pin_reason {
            DependencyPinReason::CleanOnline => {
                if manifest_set_id > 0 {
                    online_set_ids_set.insert(manifest_set_id);
                }
                if is_first_for_md5 {
                    pinned_dependencies.push(PinnedDependencyItem {
                        beatmap_md5: candidate.beatmap_md5.clone(),
                        beatmap_set_id: manifest_set_id,
                        beatmap_title: candidate.beatmap_title.clone(),
                        diff_name: candidate.diff_name.clone(),
                        reason: DependencyPinReason::CleanOnline,
                        bundled_osz_file: None,
                        online_resolved: true,
                    });
                }
            }
            DependencyPinReason::TrainerDiff
            | DependencyPinReason::LocallyEdited
            | DependencyPinReason::OutdatedOnline => {
                let archive_name = format_osz_archive_name(
                    effective_set_id,
                    candidate.beatmap_artist.as_deref(),
                    candidate.beatmap_title.as_deref(),
                );
                let bundled_path = format!("beatmaps/{archive_name}");

                sets_to_package_map
                    .entry((candidate.source_client, effective_set_id))
                    .or_insert_with(|| LocalSetToPackage {
                        set_id: effective_set_id,
                        folder_name: candidate.set_folder_name.clone(),
                        artist: candidate.beatmap_artist.clone(),
                        title: candidate.beatmap_title.clone(),
                        suggested_archive_name: archive_name,
                        source_client: candidate.source_client,
                        lazer_uuid: candidate.lazer_uuid.clone(),
                    });

                if is_first_for_md5 {
                    pinned_dependencies.push(PinnedDependencyItem {
                        beatmap_md5: candidate.beatmap_md5.clone(),
                        beatmap_set_id: manifest_set_id,
                        beatmap_title: candidate.beatmap_title.clone(),
                        diff_name: candidate.diff_name.clone(),
                        reason: candidate.pin_reason,
                        bundled_osz_file: Some(bundled_path),
                        online_resolved: false,
                    });
                }
            }
            DependencyPinReason::OrphanedLocal => {
                orphaned_candidates.push(candidate.clone());
                if is_first_for_md5 {
                    pinned_dependencies.push(PinnedDependencyItem {
                        beatmap_md5: candidate.beatmap_md5.clone(),
                        beatmap_set_id: manifest_set_id,
                        beatmap_title: candidate.beatmap_title.clone(),
                        diff_name: candidate.diff_name.clone(),
                        reason: DependencyPinReason::OrphanedLocal,
                        bundled_osz_file: None,
                        online_resolved: false,
                    });
                }
            }
        }
    }

    let mut online_set_ids: Vec<i32> = online_set_ids_set.into_iter().collect();
    online_set_ids.sort_unstable();

    let mut sets_to_package_locally: Vec<LocalSetToPackage> =
        sets_to_package_map.into_values().collect();
    sets_to_package_locally.sort_by_key(|s| (source_client_sort_rank(s.source_client), s.set_id));

    ChotChan1Plan {
        sets_to_package_locally,
        online_set_ids,
        pinned_dependencies,
        orphaned_candidates,
    }
}

// ============================================================================
// Chốt chặn 2: Restore-Time Verification & Missing Map Resolution / Quarantine
// ============================================================================

/// Diagnostic information on a quarantined orphaned replay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OrphanedReplayEntry {
    pub replay_file: Option<String>,
    pub player_name: String,
    pub date: String,
    pub mods: i32,
    pub missing_beatmap_md5: String,
    pub beatmap_title: Option<String>,
    pub beatmap_artist: Option<String>,
    pub diff_name: Option<String>,
    pub reason: String,
}

/// JSON diagnostic report summarizing quarantined replays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OrphanedReplaysReport {
    pub generated_at: String,
    pub total_orphans: usize,
    pub orphaned_replays: Vec<OrphanedReplayEntry>,
}

/// Beatmapset download requirement resolved online for a missing replay map.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MissingMapResolution {
    pub beatmap_md5: String,
    pub resolved_set_id: i64,
    pub resolved_beatmap_id: Option<i64>,
}

/// Restore-time verification and quarantine plan produced by Chốt chặn 2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChotChan2Plan {
    /// Scores verified safe to restore directly (matching MD5 found in target client).
    pub safe_scores: Vec<BbakScoreItem>,
    /// Unique missing map sets successfully resolved online via osu.direct to download.
    pub resolved_online_downloads: Vec<MissingMapResolution>,
    /// Scores waiting for download/installation of their resolved beatmapsets.
    pub pending_download_scores: Vec<BbakScoreItem>,
    /// Unresolvable replay entries quarantined to `Orphaned_Replays/`.
    pub quarantined_replays: Vec<OrphanedReplayEntry>,
    /// Diagnostic report ready to serialize to `orphaned_replays_report.json`.
    pub report: OrphanedReplaysReport,
}

/// Plans Chốt chặn 2 restore verification:
/// 1. Verifies target client MD5 coverage.
/// 2. Resolves missing online maps via provided resolutions map (`online_resolutions`).
/// 3. Isolates unresolvable replays into quarantine with a diagnostic report.
#[must_use]
#[allow(clippy::implicit_hasher)]
pub fn plan_chot_chan_2(
    scores: &[BbakScoreItem],
    target_installed_md5s: &HashSet<String>,
    online_resolutions: &HashMap<String, Option<i64>>,
    pinned_dependencies: Option<&[PinnedDependencyItem]>,
    current_time_iso: &str,
) -> ChotChan2Plan {
    let mut safe_scores = Vec::new();
    let mut resolved_online_downloads_map: HashMap<String, MissingMapResolution> = HashMap::new();
    let mut pending_download_scores = Vec::new();
    let mut quarantined_replays = Vec::new();

    // Map pinned dependencies for metadata lookup (title, diff_name, bundled_osz)
    let pinned_map: HashMap<String, &PinnedDependencyItem> = pinned_dependencies
        .unwrap_or(&[])
        .iter()
        .map(|p| (p.beatmap_md5.to_ascii_lowercase(), p))
        .collect();

    for score in scores {
        let md5_lower = score.beatmap_md5.to_ascii_lowercase();

        // 1. Target client has the exact beatmap MD5 installed
        if target_installed_md5s.contains(&md5_lower) {
            safe_scores.push(score.clone());
            continue;
        }

        // 2. Check if beatmap is bundled in local .osz archives in the backup
        let is_bundled = pinned_map
            .get(&md5_lower)
            .and_then(|p| p.bundled_osz_file.as_ref())
            .is_some();

        if is_bundled {
            // Bundled in backup, waiting for Step 1 extraction into Songs/
            pending_download_scores.push(score.clone());
            continue;
        }

        // 3. Check online resolution from osu.direct
        let online_res = online_resolutions.get(&md5_lower).copied().flatten();
        if let Some(set_id) = online_res {
            if set_id > 0 {
                resolved_online_downloads_map
                    .entry(md5_lower.clone())
                    .or_insert_with(|| MissingMapResolution {
                        beatmap_md5: score.beatmap_md5.clone(),
                        resolved_set_id: set_id,
                        resolved_beatmap_id: if score.beatmap_online_id > 0 {
                            Some(i64::from(score.beatmap_online_id))
                        } else {
                            None
                        },
                    });

                pending_download_scores.push(score.clone());
                continue;
            }
        }

        // 4. Missing locally, not bundled, not resolvable online -> QUARANTINE
        let pinned_info = pinned_map.get(&md5_lower);
        let beatmap_title = pinned_info.and_then(|p| p.beatmap_title.clone());
        let diff_name = pinned_info.and_then(|p| p.diff_name.clone());

        quarantined_replays.push(OrphanedReplayEntry {
            replay_file: score.bundled_osr_file.clone(),
            player_name: score.player_name.clone(),
            date: score.date.clone(),
            mods: score.mods,
            missing_beatmap_md5: score.beatmap_md5.clone(),
            beatmap_title,
            beatmap_artist: None,
            diff_name,
            reason: "Beatmap not found in target client and could not be resolved via osu.direct (404 Not Found)".to_string(),
        });
    }

    let mut resolved_online_downloads: Vec<MissingMapResolution> =
        resolved_online_downloads_map.into_values().collect();
    resolved_online_downloads.sort_by_key(|r| r.resolved_set_id);

    let report = OrphanedReplaysReport {
        generated_at: current_time_iso.to_string(),
        total_orphans: quarantined_replays.len(),
        orphaned_replays: quarantined_replays.clone(),
    };

    ChotChan2Plan {
        safe_scores,
        resolved_online_downloads,
        pending_download_scores,
        quarantined_replays,
        report,
    }
}

/// Serializes an `OrphanedReplaysReport` to pretty-printed JSON.
///
/// # Errors
/// Returns `serde_json::Error` on serialization failure.
pub fn format_orphaned_replays_report_json(
    report: &OrphanedReplaysReport,
) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(report)
}
