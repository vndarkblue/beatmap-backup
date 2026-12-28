//! Adversarial empirical tests for Chốt chặn 1 & 2 logic in `bb-core::dependency`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::unreadable_literal,
    clippy::assert_is_empty,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap
)]

use bb_core::dependency::{
    classify_pin_reason, format_orphaned_replays_report_json, format_osz_archive_name,
    is_trainer_diff_name, plan_chot_chan_1, plan_chot_chan_2, ReplayDependencyCandidate,
};
use bb_core::models::backup::{BbakScoreItem, DependencyPinReason, PinnedDependencyItem};
use std::collections::{HashMap, HashSet};

// ============================================================================
// PART 1: Chốt chặn 1 Adversarial Challenges
// ============================================================================

#[test]
fn challenge_1_trainer_diff_names_empirical() {
    // 1. Standard osu-trainer diff names
    assert!(
        is_trainer_diff_name("[1.33x AR9.5 BPM240]"),
        "Should match exact osu-trainer format '[1.33x AR9.5 BPM240]'"
    );
    assert!(is_trainer_diff_name("Expert [1.4x 210bpm]"));
    assert!(is_trainer_diff_name("Insane [1.05x]"));
    assert!(is_trainer_diff_name("Hard [0.75x]"));
    assert!(is_trainer_diff_name("Extra [2.0x]"));

    // 2. Multiple brackets
    assert!(
        is_trainer_diff_name("[Collab] [1.33x AR9.5 BPM240]"),
        "Should match multiple brackets '[Collab] [1.33x AR9.5 BPM240]'"
    );
    assert!(
        is_trainer_diff_name("[Extra] [CS5] [1.25x BPM200] [osu-trainer]"),
        "Should match multi-bracket osu-trainer diff name"
    );

    // 3. Rate tags with various keywords
    assert!(is_trainer_diff_name("Insane (Speed Edit)"));
    assert!(is_trainer_diff_name("Expert [Pitch +3]"));
    assert!(is_trainer_diff_name("Diff [240bpm]"));
    assert!(is_trainer_diff_name("osu-trainer 1.1x"));

    // 4. Case-insensitivity tests
    assert!(is_trainer_diff_name("[1.33X AR9.5 BPM240]"));
    assert!(is_trainer_diff_name("SPEED EDIT"));
    assert!(is_trainer_diff_name("PITCH SHIFT"));
    assert!(is_trainer_diff_name("TRAINER"));

    // 5. Normal difficulty names without brackets
    assert!(!is_trainer_diff_name("Normal"));
    assert!(!is_trainer_diff_name("Hard"));
    assert!(!is_trainer_diff_name("Insane"));
    assert!(!is_trainer_diff_name("Easy"));
}

#[test]
fn challenge_1_trainer_diff_edge_cases_and_flaws() {
    // Edge case: empty string and whitespace
    assert!(!is_trainer_diff_name(""));
    assert!(!is_trainer_diff_name("   "));

    // 1. Parenthesized rate tags (common in user diffs) are detected
    assert!(
        is_trainer_diff_name("Insane (1.33x)"),
        "Parenthesized rate tags like '(1.33x)' are recognized as trainer diffs"
    );
    assert!(
        is_trainer_diff_name("Expert (1.4x)"),
        "Parenthesized rate tags like '(1.4x)' are recognized as trainer diffs"
    );

    // 2. Unicode brackets are detected
    assert!(
        is_trainer_diff_name("【1.33x AR9.5】"),
        "Lenticular brackets '【1.33x】' are recognized as trainer diffs"
    );
    assert!(
        is_trainer_diff_name("「1.5x」"),
        "Japanese corner brackets '「1.5x」' are recognized as trainer diffs"
    );

    // 3. Standard ranked difficulty names must NOT match
    assert!(
        !is_trainer_diff_name("[Extra]"),
        "Standard ranked diff '[Extra]' must not be flagged as TrainerDiff"
    );
    assert!(
        !is_trainer_diff_name("[Expert]"),
        "Standard ranked diff '[Expert]' must not be flagged as TrainerDiff"
    );
    assert!(
        !is_trainer_diff_name("Collab [Extra]"),
        "'Collab [Extra]' must not be flagged as TrainerDiff"
    );
    assert!(
        !is_trainer_diff_name("[Relax]"),
        "'[Relax]' must not be flagged as TrainerDiff"
    );
    assert!(
        !is_trainer_diff_name("[Extreme]"),
        "'[Extreme]' must not be flagged as TrainerDiff"
    );
}

#[test]
fn challenge_1_local_modifications_with_online_set_id() {
    // A locally modified beatmap that has a valid upstream online set ID
    let candidate = ReplayDependencyCandidate {
        score_id: "score-local-mod".to_string(),
        beatmap_md5: "mod_md5_123".to_string(),
        beatmap_online_id: 111213,
        beatmap_set_id: 78910, // positive online set ID
        player_name: "Tester".to_string(),
        replay_file_path: Some("Data/r/score-local-mod.osr".to_string()),
        local_beatmap_id: Some(111213),
        local_set_id: Some(78910),
        diff_name: Some("AR10 Edit".to_string()),
        local_status: Some("locallymodified".to_string()), // modified
        beatmap_title: Some("Modified Song".to_string()),
        beatmap_artist: Some("Modified Artist".to_string()),
        beatmap_creator: Some("Original Mapper".to_string()),
        set_folder_name: Some("78910 Modified Song".to_string()),
        pin_reason: DependencyPinReason::LocallyEdited,
        source_client: bb_core::models::backup::ClientSourceType::Stable,
        lazer_uuid: None,
        is_locally_modified: false,
    };

    // 1. Classification
    let classified_reason = classify_pin_reason(
        candidate.diff_name.as_deref(),
        candidate.local_status.as_deref(),
        candidate.beatmap_set_id,
        candidate.local_beatmap_id,
        true,
    );
    assert_eq!(
        classified_reason,
        DependencyPinReason::LocallyEdited,
        "Locally modified map must be classified as LocallyEdited even if set_id > 0"
    );

    // 2. Planning with Chốt chặn 1
    let plan = plan_chot_chan_1(&[candidate]);

    // MUST package local .osz archive to protect the user's local edits from being overwritten by online redownload
    assert_eq!(plan.sets_to_package_locally.len(), 1);
    assert_eq!(plan.sets_to_package_locally[0].set_id, 78910);
    assert_eq!(
        plan.sets_to_package_locally[0].suggested_archive_name,
        "78910 Modified Artist - Modified Song.osz"
    );

    // MUST NOT be in online_set_ids
    assert!(
        !plan.online_set_ids.contains(&78910),
        "Locally edited map set ID must NOT be in online_set_ids"
    );

    // Pinned dependencies manifest verification
    assert_eq!(plan.pinned_dependencies.len(), 1);
    let pinned = &plan.pinned_dependencies[0];
    assert_eq!(pinned.beatmap_md5, "mod_md5_123");
    assert_eq!(pinned.reason, DependencyPinReason::LocallyEdited);
    assert!(!pinned.online_resolved);
    assert!(pinned.bundled_osz_file.is_some());
    assert_eq!(
        pinned.bundled_osz_file.as_deref(),
        Some("beatmaps/78910 Modified Artist - Modified Song.osz")
    );
}

#[test]
fn challenge_1_maps_without_online_ids() {
    // Completely unsubmitted custom map (set_id = -1, online_id = 0, status = "0")
    let candidate = ReplayDependencyCandidate {
        score_id: "score-custom-map".to_string(),
        beatmap_md5: "custom_unsubmitted_md5".to_string(),
        beatmap_online_id: 0,
        beatmap_set_id: -1,
        player_name: "Tester".to_string(),
        replay_file_path: Some("Data/r/custom.osr".to_string()),
        local_beatmap_id: Some(0),
        local_set_id: Some(-1),
        diff_name: Some("My Special Diff".to_string()),
        local_status: Some("0".to_string()),
        beatmap_title: Some("My Original Song".to_string()),
        beatmap_artist: Some("My Friend".to_string()),
        beatmap_creator: Some("Me".to_string()),
        set_folder_name: Some("My Original Song".to_string()),
        pin_reason: DependencyPinReason::LocallyEdited,
        source_client: bb_core::models::backup::ClientSourceType::Stable,
        lazer_uuid: None,
        is_locally_modified: false,
    };

    let classified_reason = classify_pin_reason(
        candidate.diff_name.as_deref(),
        candidate.local_status.as_deref(),
        candidate.beatmap_set_id,
        candidate.local_beatmap_id,
        true,
    );
    assert_eq!(classified_reason, DependencyPinReason::LocallyEdited);

    let plan = plan_chot_chan_1(&[candidate]);
    assert_eq!(plan.sets_to_package_locally.len(), 1);
    assert_eq!(plan.sets_to_package_locally[0].set_id, -1);
    assert!(plan.online_set_ids.is_empty());
    assert_eq!(plan.pinned_dependencies.len(), 1);
    assert_eq!(
        plan.pinned_dependencies[0].bundled_osz_file,
        Some("beatmaps/-1 My Friend - My Original Song.osz".to_string())
    );

    // format_osz_archive_name behavior:
    // When passed None, None -> defaults to "Unknown Artist - Unknown Title"
    assert_eq!(
        format_osz_archive_name(-1, None, None),
        "-1 Unknown Artist - Unknown Title.osz"
    );
    // When explicitly empty strings -> returns "-1.osz"
    assert_eq!(format_osz_archive_name(-1, Some(""), Some("")), "-1.osz");
}

// ============================================================================
// PART 2: Chốt chặn 2 Adversarial Challenges
// ============================================================================

#[test]
fn challenge_2_partially_matching_installed_md5_sets() {
    let scores = vec![
        // Score 1: Matches installed MD5 exactly
        BbakScoreItem {
            id: "s1-installed".to_string(),
            beatmap_md5: "md5_alpha".to_string(),
            beatmap_online_id: 1,
            beatmap_set_id: 1,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "PlayerA".to_string(),
            total_score: 1_000_000,
            max_combo: 500,
            accuracy: 0.99,
            rank: "S".to_string(),
            date: "2026-01-01T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash1".to_string(),
            bundled_osr_file: Some("replays/s1.osr".to_string()),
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
        // Score 2: Has uppercase MD5 in score, target client has lowercase
        BbakScoreItem {
            id: "s2-case-diff".to_string(),
            beatmap_md5: "MD5_BETA".to_string(),
            beatmap_online_id: 2,
            beatmap_set_id: 2,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "PlayerB".to_string(),
            total_score: 2_000_000,
            max_combo: 600,
            accuracy: 0.98,
            rank: "S".to_string(),
            date: "2026-01-02T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash2".to_string(),
            bundled_osr_file: Some("replays/s2.osr".to_string()),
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
        // Score 3: Missing on target, but bundled in backup as local .osz
        BbakScoreItem {
            id: "s3-bundled".to_string(),
            beatmap_md5: "md5_gamma".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: -1,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "PlayerC".to_string(),
            total_score: 3_000_000,
            max_combo: 700,
            accuracy: 0.97,
            rank: "A".to_string(),
            date: "2026-01-03T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash3".to_string(),
            bundled_osr_file: Some("replays/s3.osr".to_string()),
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
        // Score 4: Missing on target, NOT bundled, and osu.direct 404
        BbakScoreItem {
            id: "s4-missing-unresolvable".to_string(),
            beatmap_md5: "md5_delta".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "PlayerD".to_string(),
            total_score: 4_000_000,
            max_combo: 800,
            accuracy: 0.96,
            rank: "B".to_string(),
            date: "2026-01-04T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash4".to_string(),
            bundled_osr_file: Some("replays/s4.osr".to_string()),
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
    ];

    let mut target_installed_md5s = HashSet::new();
    target_installed_md5s.insert("md5_alpha".to_string());
    target_installed_md5s.insert("md5_beta".to_string()); // note: lowercase in installed set

    let online_resolutions = HashMap::new(); // empty -> md5_delta is unresolvable

    let pinned_dependencies = vec![PinnedDependencyItem {
        beatmap_md5: "md5_gamma".to_string(),
        beatmap_set_id: -1,
        beatmap_title: Some("Gamma Song".to_string()),
        diff_name: Some("Trainer 1.2x".to_string()),
        reason: DependencyPinReason::TrainerDiff,
        bundled_osz_file: Some("beatmaps/-1 Gamma.osz".to_string()),
        online_resolved: false,
    }];

    let plan = plan_chot_chan_2(
        &scores,
        &target_installed_md5s,
        &online_resolutions,
        Some(&pinned_dependencies),
        "2026-10-28T12:00:00Z",
    );

    // 1. Safe scores: exactly score 1 and score 2 (case-insensitive MD5 match)
    assert_eq!(plan.safe_scores.len(), 2);
    let safe_ids: Vec<&str> = plan.safe_scores.iter().map(|s| s.id.as_str()).collect();
    assert!(safe_ids.contains(&"s1-installed"));
    assert!(safe_ids.contains(&"s2-case-diff"));

    // 2. Pending downloads: score 3 (waiting for bundled .osz extraction)
    assert_eq!(plan.pending_download_scores.len(), 1);
    assert_eq!(plan.pending_download_scores[0].id, "s3-bundled");

    // 3. Quarantined replays: score 4 (never marked safe!)
    assert_eq!(plan.quarantined_replays.len(), 1);
    assert_eq!(plan.quarantined_replays[0].missing_beatmap_md5, "md5_delta");

    // Invariant: Quarantined score is NOT in safe_scores
    assert!(
        !plan
            .safe_scores
            .iter()
            .any(|s| s.beatmap_md5.eq_ignore_ascii_case("md5_delta")),
        "Quarantined score must NEVER be in safe_scores"
    );
    // Invariant: Quarantined score is NOT in pending_download_scores
    assert!(
        !plan
            .pending_download_scores
            .iter()
            .any(|s| s.beatmap_md5.eq_ignore_ascii_case("md5_delta")),
        "Quarantined score must NEVER be in pending_download_scores"
    );
}

#[test]
fn challenge_2_unresolvable_404_maps_and_invalid_set_ids() {
    let scores = vec![
        // 404 Not Found (online_resolutions gives None)
        BbakScoreItem {
            id: "s-404".to_string(),
            beatmap_md5: "md5_404".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Player1".to_string(),
            total_score: 100,
            max_combo: 10,
            accuracy: 0.9,
            rank: "D".to_string(),
            date: "2026-01-01T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash_404".to_string(),
            bundled_osr_file: Some("replays/404.osr".to_string()),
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
        // Omitted from online_resolutions map entirely
        BbakScoreItem {
            id: "s-omitted".to_string(),
            beatmap_md5: "md5_omitted".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Player2".to_string(),
            total_score: 200,
            max_combo: 20,
            accuracy: 0.9,
            rank: "D".to_string(),
            date: "2026-01-02T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash_omitted".to_string(),
            bundled_osr_file: Some("replays/omitted.osr".to_string()),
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
        // Non-positive set ID returned (e.g. Some(0) or Some(-1))
        BbakScoreItem {
            id: "s-zero-set".to_string(),
            beatmap_md5: "md5_zero_set".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Player3".to_string(),
            total_score: 300,
            max_combo: 30,
            accuracy: 0.9,
            rank: "D".to_string(),
            date: "2026-01-03T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash_zero".to_string(),
            bundled_osr_file: Some("replays/zero.osr".to_string()),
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
    ];

    let target_installed_md5s = HashSet::new(); // nothing installed

    let mut online_resolutions = HashMap::new();
    online_resolutions.insert("md5_404".to_string(), None); // explicit 404
    online_resolutions.insert("md5_zero_set".to_string(), Some(0)); // invalid set ID <= 0

    let plan = plan_chot_chan_2(
        &scores,
        &target_installed_md5s,
        &online_resolutions,
        None,
        "2026-10-28T12:00:00Z",
    );

    // All 3 scores must be quarantined!
    assert!(plan.safe_scores.is_empty());
    assert!(plan.pending_download_scores.is_empty());
    assert!(plan.resolved_online_downloads.is_empty());
    assert_eq!(plan.quarantined_replays.len(), 3);
    assert_eq!(plan.report.total_orphans, 3);
}

#[test]
fn challenge_2_duplicate_missing_md5s_and_quarantine_integrity() {
    // 5 scores by different players / mods all pointing to the SAME missing unresolvable beatmap
    let missing_md5 = "common_missing_md5";
    let scores: Vec<BbakScoreItem> = (1..=5)
        .map(|i| BbakScoreItem {
            id: format!("score-{i}"),
            beatmap_md5: missing_md5.to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: format!("Player_{i}"),
            total_score: i * 100_000,
            max_combo: (i * 100) as i32,
            accuracy: 0.95,
            rank: "A".to_string(),
            date: format!("2026-01-0{i}T00:00:00Z"),
            date_ticks: 0,
            mods: (i * 8) as i32,
            mods_json: None,
            replay_hash: format!("replay_hash_{i}"),
            bundled_osr_file: Some(format!("replays/replay_{i}.osr")),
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
        })
        .collect();

    let target_installed_md5s = HashSet::new();
    let mut online_resolutions = HashMap::new();
    online_resolutions.insert(missing_md5.to_string(), None); // 404

    let plan = plan_chot_chan_2(
        &scores,
        &target_installed_md5s,
        &online_resolutions,
        None,
        "2026-10-28T12:00:00Z",
    );

    // 1. Quarantined replays must record ALL 5 scores so no user replays are silently omitted
    assert_eq!(plan.quarantined_replays.len(), 5);
    assert_eq!(plan.report.total_orphans, 5);

    // 2. Safe scores must be strictly empty
    assert!(
        plan.safe_scores.is_empty(),
        "Safe scores must be strictly empty"
    );

    // 3. Serialize report to JSON and verify it is valid JSON and well-structured
    let json_str = format_orphaned_replays_report_json(&plan.report)
        .expect("format_orphaned_replays_report_json should succeed");

    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("Serialized report must be strictly valid JSON");

    assert_eq!(parsed["totalOrphans"], 5);
    assert_eq!(parsed["generatedAt"], "2026-10-28T12:00:00Z");
    let arr = parsed["orphanedReplays"]
        .as_array()
        .expect("orphanedReplays must be a JSON array");
    assert_eq!(arr.len(), 5);

    // Check camelCase fields in serialized entries
    for (idx, entry) in arr.iter().enumerate() {
        let i = idx + 1;
        assert_eq!(entry["missingBeatmapMd5"], missing_md5);
        assert_eq!(entry["playerName"], format!("Player_{i}"));
        assert_eq!(entry["replayFile"], format!("replays/replay_{i}.osr"));
        assert_eq!(entry["mods"], (i * 8) as i64);
        assert!(entry["reason"].as_str().unwrap().contains("404 Not Found"));
    }

    // 4. Invariant: none of the quarantined items are marked safe
    for score in &scores {
        assert!(
            !plan.safe_scores.iter().any(|s| s.id == score.id),
            "Score {} must never be in safe_scores",
            score.id
        );
    }
}

#[test]
fn challenge_2_duplicate_resolved_online_md5s() {
    // 5 scores on the SAME missing beatmap, but successfully resolved online to set 12345
    let missing_md5 = "online_resolvable_md5";
    let scores: Vec<BbakScoreItem> = (1..=5)
        .map(|i| BbakScoreItem {
            id: format!("score-{i}"),
            beatmap_md5: missing_md5.to_string(),
            beatmap_online_id: 50001,
            beatmap_set_id: 12345,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: format!("Player_{i}"),
            total_score: i * 100_000,
            max_combo: (i * 100) as i32,
            accuracy: 0.95,
            rank: "A".to_string(),
            date: format!("2026-01-0{i}T00:00:00Z"),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: format!("replay_hash_{i}"),
            bundled_osr_file: Some(format!("replays/replay_{i}.osr")),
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
        })
        .collect();

    let target_installed_md5s = HashSet::new();
    let mut online_resolutions = HashMap::new();
    online_resolutions.insert(missing_md5.to_string(), Some(12345)); // resolved to set 12345

    let plan = plan_chot_chan_2(
        &scores,
        &target_installed_md5s,
        &online_resolutions,
        None,
        "2026-10-28T12:00:00Z",
    );

    // 1. resolved_online_downloads must DEDUPLICATE into exactly 1 download for set 12345
    assert_eq!(
        plan.resolved_online_downloads.len(),
        1,
        "Should deduplicate missing map downloads into 1 entry"
    );
    assert_eq!(plan.resolved_online_downloads[0].resolved_set_id, 12345);
    assert_eq!(plan.resolved_online_downloads[0].beatmap_md5, missing_md5);

    // 2. pending_download_scores must contain all 5 scores waiting for download
    assert_eq!(plan.pending_download_scores.len(), 5);

    // 3. safe_scores and quarantined_replays must be empty
    assert!(plan.safe_scores.is_empty());
    assert!(plan.quarantined_replays.is_empty());
    assert_eq!(plan.report.total_orphans, 0);
}
