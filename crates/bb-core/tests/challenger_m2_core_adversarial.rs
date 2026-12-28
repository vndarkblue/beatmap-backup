//! Challenger 1 empirical adversarial tests for Phase 8 in `bb-core`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::assert_is_empty
)]

use bb_core::dependency::{
    classify_pin_reason, format_orphaned_replays_report_json, is_trainer_diff_name,
    plan_chot_chan_1, plan_chot_chan_2, ReplayDependencyCandidate,
};
use bb_core::models::backup::{BbakScoreItem, DependencyPinReason, PinnedDependencyItem};
use std::collections::{HashMap, HashSet};

// ============================================================================
// 1. is_trainer_diff_name Adversarial Verification
// ============================================================================

#[test]
fn test_is_trainer_diff_name_standard_diffs_not_flagged() {
    // Specific test cases requested in dispatch:
    // Ensure standard names are NOT falsely classified as trainer diffs
    assert!(!is_trainer_diff_name("[Extra]"));
    assert!(!is_trainer_diff_name("[Expert]"));
    assert!(!is_trainer_diff_name("[Extreme]"));
    assert!(!is_trainer_diff_name("[Insane]"));
    assert!(!is_trainer_diff_name("[Extra - 2021]"));
    assert!(!is_trainer_diff_name("[Extra x3]"));
    assert!(!is_trainer_diff_name("[Test diff]"));

    // Additional boundary edge cases
    assert!(!is_trainer_diff_name(""));
    assert!(!is_trainer_diff_name("   "));
    assert!(!is_trainer_diff_name("Normal"));
    assert!(!is_trainer_diff_name("Hard"));
    assert!(!is_trainer_diff_name("Easy"));
    assert!(!is_trainer_diff_name("Collab [Extra]"));
    assert!(!is_trainer_diff_name("[Relax]"));
    assert!(!is_trainer_diff_name("[Normal x2]"));
    assert!(!is_trainer_diff_name("[Special diff]"));
    assert!(!is_trainer_diff_name("[Normal - 60fps]"));
    assert!(!is_trainer_diff_name("Expert [Original Version]"));
}

#[test]
fn test_is_trainer_diff_name_speed_rate_bpm_edits_correctly_classified() {
    // Specific test cases requested in dispatch:
    // Ensure actual speed/rate/BPM edits ARE correctly classified
    assert!(is_trainer_diff_name("[1.2x]"));
    assert!(is_trainer_diff_name("[1.4x (210bpm)]"));
    assert!(is_trainer_diff_name("(1.5x)"));
    assert!(is_trainer_diff_name("[160bpm]"));

    // Additional rate, BPM, and trainer variations
    assert!(is_trainer_diff_name("[240bpm]"));
    assert!(is_trainer_diff_name("[1.05x]"));
    assert!(is_trainer_diff_name("[0.75x]"));
    assert!(is_trainer_diff_name("[2.0x]"));
    assert!(is_trainer_diff_name("Insane (Speed Edit)"));
    assert!(is_trainer_diff_name("Expert [Pitch +3]"));
    assert!(is_trainer_diff_name("Hard [Pitch -2]"));
    assert!(is_trainer_diff_name("【1.33x AR9.5】"));
    assert!(is_trainer_diff_name("「1.5x」"));
    assert!(is_trainer_diff_name("osu-trainer 1.1x"));
    assert!(is_trainer_diff_name("[1.33x AR9.5 BPM240]"));
    assert!(is_trainer_diff_name("Diff [bpm: 180]"));
    assert!(is_trainer_diff_name("Diff [bpm=200]"));
    assert!(is_trainer_diff_name("SPEED EDIT"));
    assert!(is_trainer_diff_name("TRAINER"));
}

// ============================================================================
// 2. Chốt chặn 1: Empty Candidates & Pinning Edge Cases
// ============================================================================

#[test]
fn test_chot_chan_1_empty_candidates() {
    let plan = plan_chot_chan_1(&[]);
    assert!(plan.sets_to_package_locally.is_empty());
    assert!(plan.online_set_ids.is_empty());
    assert!(plan.pinned_dependencies.is_empty());
    assert!(plan.orphaned_candidates.is_empty());
}

#[test]
fn test_chot_chan_1_custom_diff_pinning_and_partitioning() {
    // 1. Trainer diff candidate
    let trainer_cand = ReplayDependencyCandidate {
        score_id: "s1".to_string(),
        beatmap_md5: "md5_trainer_1".to_string(),
        beatmap_online_id: 1001,
        beatmap_set_id: 2001,
        player_name: "Tester".to_string(),
        replay_file_path: Some("Data/r/s1.osr".to_string()),
        local_beatmap_id: Some(1001),
        local_set_id: Some(2001),
        diff_name: Some("Expert [1.4x (210bpm)]".to_string()),
        local_status: Some("Ranked".to_string()),
        beatmap_title: Some("Song One".to_string()),
        beatmap_artist: Some("Artist One".to_string()),
        beatmap_creator: Some("Mapper".to_string()),
        set_folder_name: Some("2001 Song One".to_string()),
        pin_reason: DependencyPinReason::TrainerDiff,
        source_client: bb_core::models::backup::ClientSourceType::Stable,
        lazer_uuid: None,
        is_locally_modified: false,
    };

    // 2. Clean online candidate
    let clean_cand = ReplayDependencyCandidate {
        score_id: "s2".to_string(),
        beatmap_md5: "md5_clean_1".to_string(),
        beatmap_online_id: 1002,
        beatmap_set_id: 2002,
        player_name: "Tester".to_string(),
        replay_file_path: Some("Data/r/s2.osr".to_string()),
        local_beatmap_id: Some(1002),
        local_set_id: Some(2002),
        diff_name: Some("[Extra]".to_string()), // standard name
        local_status: Some("Ranked".to_string()),
        beatmap_title: Some("Song Two".to_string()),
        beatmap_artist: Some("Artist Two".to_string()),
        beatmap_creator: Some("Mapper".to_string()),
        set_folder_name: Some("2002 Song Two".to_string()),
        pin_reason: DependencyPinReason::CleanOnline,
        source_client: bb_core::models::backup::ClientSourceType::Stable,
        lazer_uuid: None,
        is_locally_modified: false,
    };

    // 3. Orphaned local candidate (missing map file)
    let orphan_cand = ReplayDependencyCandidate {
        score_id: "s3".to_string(),
        beatmap_md5: "md5_orphan_1".to_string(),
        beatmap_online_id: 0,
        beatmap_set_id: 0,
        player_name: "Tester".to_string(),
        replay_file_path: Some("Data/r/s3.osr".to_string()),
        local_beatmap_id: None,
        local_set_id: None,
        diff_name: None,
        local_status: None,
        beatmap_title: None,
        beatmap_artist: None,
        beatmap_creator: None,
        set_folder_name: None,
        pin_reason: DependencyPinReason::OrphanedLocal,
        source_client: bb_core::models::backup::ClientSourceType::Stable,
        lazer_uuid: None,
        is_locally_modified: false,
    };

    // Verify classification logic
    assert_eq!(
        classify_pin_reason(
            trainer_cand.diff_name.as_deref(),
            trainer_cand.local_status.as_deref(),
            trainer_cand.beatmap_set_id,
            trainer_cand.local_beatmap_id,
            true,
        ),
        DependencyPinReason::TrainerDiff
    );

    assert_eq!(
        classify_pin_reason(
            clean_cand.diff_name.as_deref(),
            clean_cand.local_status.as_deref(),
            clean_cand.beatmap_set_id,
            clean_cand.local_beatmap_id,
            true,
        ),
        DependencyPinReason::CleanOnline
    );

    assert_eq!(
        classify_pin_reason(
            orphan_cand.diff_name.as_deref(),
            orphan_cand.local_status.as_deref(),
            orphan_cand.beatmap_set_id,
            orphan_cand.local_beatmap_id,
            false,
        ),
        DependencyPinReason::OrphanedLocal
    );

    // Plan Chốt chặn 1
    let plan = plan_chot_chan_1(&[
        trainer_cand.clone(),
        clean_cand.clone(),
        orphan_cand.clone(),
    ]);

    // Sets to package must contain ONLY the trainer diff set
    assert_eq!(plan.sets_to_package_locally.len(), 1);
    assert_eq!(plan.sets_to_package_locally[0].set_id, 2001);

    // Online set IDs must contain ONLY the clean candidate set ID
    assert_eq!(plan.online_set_ids, vec![2002]);

    // Orphaned candidates must contain ONLY the missing local candidate
    assert_eq!(plan.orphaned_candidates.len(), 1);
    assert_eq!(plan.orphaned_candidates[0].score_id, "s3");

    // Pinned dependencies manifest must list all 3
    assert_eq!(plan.pinned_dependencies.len(), 3);
    assert!(plan.pinned_dependencies[0].bundled_osz_file.is_some());
    assert!(plan.pinned_dependencies[1].online_resolved);
    assert!(!plan.pinned_dependencies[2].online_resolved);
}

// ============================================================================
// 3. Chốt chặn 2: Restore Verification, Quarantine & Edge Cases
// ============================================================================

#[test]
fn test_chot_chan_2_empty_scores() {
    let installed_md5s = HashSet::new();
    let online_resolutions = HashMap::new();
    let plan = plan_chot_chan_2(
        &[],
        &installed_md5s,
        &online_resolutions,
        None,
        "2026-10-28T14:00:00Z",
    );

    assert!(plan.safe_scores.is_empty());
    assert!(plan.resolved_online_downloads.is_empty());
    assert!(plan.pending_download_scores.is_empty());
    assert!(plan.quarantined_replays.is_empty());
    assert_eq!(plan.report.total_orphans, 0);
}

#[test]
fn test_chot_chan_2_case_insensitive_md5_matching() {
    let uppercase_md5 = "A1B2C3D4E5F678901234567890ABCDEF";
    let lowercase_md5 = "a1b2c3d4e5f678901234567890abcdef";

    let score = BbakScoreItem {
        id: "score-upper".to_string(),
        beatmap_md5: uppercase_md5.to_string(),
        beatmap_online_id: 100,
        beatmap_set_id: 200,
        beatmap_set_uuid: None,
        ruleset_id: 0,
        player_name: "Tester".to_string(),
        total_score: 500_000,
        max_combo: 300,
        accuracy: 0.98,
        rank: "S".to_string(),
        date: "2026-01-01T00:00:00Z".to_string(),
        date_ticks: 0,
        mods: 0,
        mods_json: None,
        replay_hash: "hash".to_string(),
        bundled_osr_file: Some("replays/s.osr".to_string()),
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
    };

    let mut installed_md5s = HashSet::new();
    installed_md5s.insert(lowercase_md5.to_string());

    let online_resolutions = HashMap::new();
    let plan = plan_chot_chan_2(
        &[score],
        &installed_md5s,
        &online_resolutions,
        None,
        "2026-10-28T14:00:00Z",
    );

    assert_eq!(
        plan.safe_scores.len(),
        1,
        "Target client installed MD5 check must be case-insensitive"
    );
    assert!(plan.quarantined_replays.is_empty());
}

#[test]
fn test_chot_chan_2_unresolvable_missing_maps_quarantine() {
    let missing_md5 = "deadbeefdeadbeefdeadbeefdeadbeef";

    let score = BbakScoreItem {
        id: "score-missing".to_string(),
        beatmap_md5: missing_md5.to_string(),
        beatmap_online_id: 0,
        beatmap_set_id: 0,
        beatmap_set_uuid: None,
        ruleset_id: 0,
        player_name: "OrphanPlayer".to_string(),
        total_score: 300_000,
        max_combo: 150,
        accuracy: 0.92,
        rank: "B".to_string(),
        date: "2026-01-01T00:00:00Z".to_string(),
        date_ticks: 0,
        mods: 8, // Hidden
        mods_json: None,
        replay_hash: "missing_hash".to_string(),
        bundled_osr_file: Some("replays/orphan.osr".to_string()),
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
    };

    let installed_md5s = HashSet::new();
    let mut online_resolutions = HashMap::new();
    online_resolutions.insert(missing_md5.to_string(), None); // 404 from osu.direct

    let pinned = vec![PinnedDependencyItem {
        beatmap_md5: missing_md5.to_string(),
        beatmap_set_id: 0,
        beatmap_title: Some("Deleted Beatmap".to_string()),
        diff_name: Some("Ghost Diff".to_string()),
        reason: DependencyPinReason::OrphanedLocal,
        bundled_osz_file: None,
        online_resolved: false,
    }];

    let plan = plan_chot_chan_2(
        &[score],
        &installed_md5s,
        &online_resolutions,
        Some(&pinned),
        "2026-10-28T14:00:00Z",
    );

    assert!(plan.safe_scores.is_empty());
    assert!(plan.pending_download_scores.is_empty());
    assert_eq!(plan.quarantined_replays.len(), 1);

    let orphan = &plan.quarantined_replays[0];
    assert_eq!(orphan.missing_beatmap_md5, missing_md5);
    assert_eq!(orphan.player_name, "OrphanPlayer");
    assert_eq!(orphan.replay_file.as_deref(), Some("replays/orphan.osr"));
    assert_eq!(orphan.beatmap_title.as_deref(), Some("Deleted Beatmap"));
    assert_eq!(orphan.diff_name.as_deref(), Some("Ghost Diff"));

    // Verify diagnostic JSON report
    assert_eq!(plan.report.total_orphans, 1);
    let json_report = format_orphaned_replays_report_json(&plan.report).unwrap();
    assert!(json_report.contains("\"totalOrphans\": 1"));
    assert!(json_report.contains("\"missingBeatmapMd5\": \"deadbeefdeadbeefdeadbeefdeadbeef\""));
    assert!(json_report.contains("\"playerName\": \"OrphanPlayer\""));
}
