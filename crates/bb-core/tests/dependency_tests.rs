#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use bb_core::dependency::{
    classify_pin_reason, format_orphaned_replays_report_json, is_trainer_diff_name,
    plan_chot_chan_1, plan_chot_chan_2, ReplayDependencyCandidate,
};
use bb_core::models::backup::{BbakScoreItem, DependencyPinReason, PinnedDependencyItem};
use std::collections::{HashMap, HashSet};

#[test]
fn test_trainer_diff_name_detection() {
    assert!(is_trainer_diff_name("Expert [1.2x 200bpm]"));
    assert!(is_trainer_diff_name("Insane (Speed Edit)"));
    assert!(is_trainer_diff_name("Hard [Pitch +3]"));
    assert!(is_trainer_diff_name("Collab [240BPM]"));
    assert!(is_trainer_diff_name("osu-trainer 1.1x"));
    assert!(is_trainer_diff_name("[1.2x 200bpm]"));
    assert!(is_trainer_diff_name("(1.33x)"));
    assert!(is_trainer_diff_name("[1.1x]"));
    assert!(is_trainer_diff_name("[240bpm]"));

    // Standard ranked difficulty names must NOT match
    assert!(!is_trainer_diff_name("Normal"));
    assert!(!is_trainer_diff_name("Hard"));
    assert!(!is_trainer_diff_name("Extra"));
    assert!(!is_trainer_diff_name("[Extra]"));
    assert!(!is_trainer_diff_name("[Expert]"));
    assert!(!is_trainer_diff_name("[Extreme]"));
    assert!(!is_trainer_diff_name("Collab [Extra]"));
}

#[test]
fn test_classify_pin_reason_matrix() {
    // 1. Not present locally -> OrphanedLocal
    assert_eq!(
        classify_pin_reason(Some("Insane"), Some("ranked"), 100, Some(1001), false),
        DependencyPinReason::OrphanedLocal
    );

    // 2. Trainer diff
    assert_eq!(
        classify_pin_reason(
            Some("Insane [1.2x 200bpm]"),
            Some("ranked"),
            100,
            Some(1001),
            true
        ),
        DependencyPinReason::TrainerDiff
    );

    // 3. Locally edited (beatmapset_id <= 0 or status LocallyModified)
    assert_eq!(
        classify_pin_reason(
            Some("Normal"),
            Some("locallymodified"),
            100,
            Some(1001),
            true
        ),
        DependencyPinReason::LocallyEdited
    );
    assert_eq!(
        classify_pin_reason(Some("Normal"), Some("0"), 100, Some(1001), true),
        DependencyPinReason::LocallyEdited
    );
    assert_eq!(
        classify_pin_reason(Some("Normal"), Some("ranked"), -1, Some(1001), true),
        DependencyPinReason::LocallyEdited
    );

    // 4. Clean online (positive set ID, positive online ID, clean status)
    for clean_status in [
        "ranked",
        "approved",
        "qualified",
        "loved",
        "pending",
        "graveyard",
    ] {
        assert_eq!(
            classify_pin_reason(Some("Hard"), Some(clean_status), 500, Some(5001), true),
            DependencyPinReason::CleanOnline
        );
    }

    // 5. Outdated online (positive set ID, but unranked/unknown status)
    assert_eq!(
        classify_pin_reason(Some("Hard"), Some("unranked"), 500, Some(0), true),
        DependencyPinReason::OutdatedOnline
    );
}

#[test]
fn test_chot_chan_1_backup_pinning_workflow() {
    let candidates = vec![
        // Clean online map
        ReplayDependencyCandidate {
            score_id: "s1".to_string(),
            beatmap_md5: "md5_clean".to_string(),
            beatmap_online_id: 1001,
            beatmap_set_id: 100,
            player_name: "Player1".to_string(),
            replay_file_path: Some("Data/r/s1.osr".to_string()),
            local_beatmap_id: Some(1001),
            local_set_id: Some(100),
            diff_name: Some("Insane".to_string()),
            local_status: Some("ranked".to_string()),
            beatmap_title: Some("Clean Song".to_string()),
            beatmap_artist: Some("Clean Artist".to_string()),
            beatmap_creator: Some("Clean Mapper".to_string()),
            set_folder_name: Some("100 Clean Song".to_string()),
            pin_reason: DependencyPinReason::CleanOnline,
            source_client: bb_core::models::backup::ClientSourceType::Stable,
            lazer_uuid: None,
            is_locally_modified: false,
        },
        // Another score on the SAME clean online map (testing deduplication)
        ReplayDependencyCandidate {
            score_id: "s1_dup".to_string(),
            beatmap_md5: "md5_clean".to_string(),
            beatmap_online_id: 1001,
            beatmap_set_id: 100,
            player_name: "Player2".to_string(),
            replay_file_path: Some("Data/r/s1_dup.osr".to_string()),
            local_beatmap_id: Some(1001),
            local_set_id: Some(100),
            diff_name: Some("Insane".to_string()),
            local_status: Some("ranked".to_string()),
            beatmap_title: Some("Clean Song".to_string()),
            beatmap_artist: Some("Clean Artist".to_string()),
            beatmap_creator: Some("Clean Mapper".to_string()),
            set_folder_name: Some("100 Clean Song".to_string()),
            pin_reason: DependencyPinReason::CleanOnline,
            source_client: bb_core::models::backup::ClientSourceType::Stable,
            lazer_uuid: None,
            is_locally_modified: false,
        },
        // Trainer diff -> MUST package into .osz
        ReplayDependencyCandidate {
            score_id: "s2".to_string(),
            beatmap_md5: "md5_trainer".to_string(),
            beatmap_online_id: 2001,
            beatmap_set_id: 200,
            player_name: "Player1".to_string(),
            replay_file_path: Some("Data/r/s2.osr".to_string()),
            local_beatmap_id: Some(2001),
            local_set_id: Some(200),
            diff_name: Some("Extra [1.2x 200bpm]".to_string()),
            local_status: Some("ranked".to_string()),
            beatmap_title: Some("Fast Song".to_string()),
            beatmap_artist: Some("Fast Artist".to_string()),
            beatmap_creator: Some("Mapper2".to_string()),
            set_folder_name: Some("200 Fast Song".to_string()),
            pin_reason: DependencyPinReason::TrainerDiff,
            source_client: bb_core::models::backup::ClientSourceType::Stable,
            lazer_uuid: None,
            is_locally_modified: false,
        },
        // Locally edited diff -> MUST package into .osz
        ReplayDependencyCandidate {
            score_id: "s3".to_string(),
            beatmap_md5: "md5_local".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: -1,
            player_name: "Player1".to_string(),
            replay_file_path: Some("Data/r/s3.osr".to_string()),
            local_beatmap_id: Some(0),
            local_set_id: Some(-1),
            diff_name: Some("Custom Edit".to_string()),
            local_status: Some("locallymodified".to_string()),
            beatmap_title: Some("Custom Song".to_string()),
            beatmap_artist: Some("Custom Artist".to_string()),
            beatmap_creator: Some("Me".to_string()),
            set_folder_name: Some("Custom Song".to_string()),
            pin_reason: DependencyPinReason::LocallyEdited,
            source_client: bb_core::models::backup::ClientSourceType::Stable,
            lazer_uuid: None,
            is_locally_modified: false,
        },
        // Outdated online map -> MUST package into .osz
        ReplayDependencyCandidate {
            score_id: "s4".to_string(),
            beatmap_md5: "md5_outdated".to_string(),
            beatmap_online_id: 4001,
            beatmap_set_id: 400,
            player_name: "Player1".to_string(),
            replay_file_path: Some("Data/r/s4.osr".to_string()),
            local_beatmap_id: Some(4001),
            local_set_id: Some(400),
            diff_name: Some("Old Version".to_string()),
            local_status: Some("unranked".to_string()),
            beatmap_title: Some("Outdated Song".to_string()),
            beatmap_artist: Some("Outdated Artist".to_string()),
            beatmap_creator: Some("Mapper4".to_string()),
            set_folder_name: Some("400 Outdated Song".to_string()),
            pin_reason: DependencyPinReason::OutdatedOnline,
            source_client: bb_core::models::backup::ClientSourceType::Stable,
            lazer_uuid: None,
            is_locally_modified: false,
        },
        // Orphaned at backup time
        ReplayDependencyCandidate {
            score_id: "s5".to_string(),
            beatmap_md5: "md5_orphan".to_string(),
            beatmap_online_id: 9999,
            beatmap_set_id: 999,
            player_name: "Player1".to_string(),
            replay_file_path: Some("Data/r/s5.osr".to_string()),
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
        },
    ];

    let plan = plan_chot_chan_1(&candidates);

    // 1. Verify local sets to package (.osz auto-export): 3 sets (-1, 200, 400)
    assert_eq!(plan.sets_to_package_locally.len(), 3);
    let packaged_set_ids: Vec<i64> = plan
        .sets_to_package_locally
        .iter()
        .map(|s| s.set_id)
        .collect();
    assert!(packaged_set_ids.contains(&-1));
    assert!(packaged_set_ids.contains(&200));
    assert!(packaged_set_ids.contains(&400));

    // 2. Verify online set IDs to download: set 100
    assert_eq!(plan.online_set_ids, vec![100]);

    // 3. Verify pinned dependencies count: 5 unique MD5s
    assert_eq!(plan.pinned_dependencies.len(), 5);

    // Verify bundled_osz_file paths
    let trainer_pinned = plan
        .pinned_dependencies
        .iter()
        .find(|p| p.beatmap_md5 == "md5_trainer")
        .unwrap();
    assert_eq!(trainer_pinned.reason, DependencyPinReason::TrainerDiff);
    assert!(trainer_pinned
        .bundled_osz_file
        .as_ref()
        .unwrap()
        .starts_with("beatmaps/"));

    let clean_pinned = plan
        .pinned_dependencies
        .iter()
        .find(|p| p.beatmap_md5 == "md5_clean")
        .unwrap();
    assert_eq!(clean_pinned.reason, DependencyPinReason::CleanOnline);
    assert_eq!(clean_pinned.bundled_osz_file, None);
    assert!(clean_pinned.online_resolved);

    // 4. Verify orphaned candidates: 1 candidate
    assert_eq!(plan.orphaned_candidates.len(), 1);
    assert_eq!(plan.orphaned_candidates[0].beatmap_md5, "md5_orphan");
}

#[test]
fn test_chot_chan_2_restore_verification_and_quarantine() {
    let scores = vec![
        // Score 1: Beatmap already installed on target client
        BbakScoreItem {
            id: "score-already-installed".to_string(),
            beatmap_md5: "installed_md5".to_string(),
            beatmap_online_id: 101,
            beatmap_set_id: 10,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Hero".to_string(),
            total_score: 10_000_000,
            max_combo: 1500,
            accuracy: 0.995,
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
        // Score 2: Beatmap missing on target, but bundled in backup as local .osz
        BbakScoreItem {
            id: "score-bundled-osz".to_string(),
            beatmap_md5: "bundled_trainer_md5".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: -1,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Hero".to_string(),
            total_score: 5_000_000,
            max_combo: 700,
            accuracy: 0.95,
            rank: "A".to_string(),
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
        // Score 3: Beatmap missing on target, not bundled, but resolved online via osu.direct
        BbakScoreItem {
            id: "score-resolved-online".to_string(),
            beatmap_md5: "resolved_online_md5".to_string(),
            beatmap_online_id: 301,
            beatmap_set_id: 30,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Hero".to_string(),
            total_score: 8_000_000,
            max_combo: 1100,
            accuracy: 0.98,
            rank: "S".to_string(),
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
        // Score 4: Beatmap missing on target, not bundled, and osu.direct 404 (UNRESOLVABLE)
        BbakScoreItem {
            id: "score-quarantined".to_string(),
            beatmap_md5: "unresolvable_deleted_md5".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Hero".to_string(),
            total_score: 1_234_567,
            max_combo: 300,
            accuracy: 0.91,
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
    target_installed_md5s.insert("installed_md5".to_string());

    let mut online_resolutions = HashMap::new();
    online_resolutions.insert("resolved_online_md5".to_string(), Some(30));
    online_resolutions.insert("unresolvable_deleted_md5".to_string(), None); // 404 Not Found

    let pinned_dependencies = vec![
        PinnedDependencyItem {
            beatmap_md5: "bundled_trainer_md5".to_string(),
            beatmap_set_id: -1,
            beatmap_title: Some("Bundled Song".to_string()),
            diff_name: Some("Trainer 1.2x".to_string()),
            reason: DependencyPinReason::TrainerDiff,
            bundled_osz_file: Some("beatmaps/bundled.osz".to_string()),
            online_resolved: false,
        },
        PinnedDependencyItem {
            beatmap_md5: "unresolvable_deleted_md5".to_string(),
            beatmap_set_id: 0,
            beatmap_title: Some("Lost Map".to_string()),
            diff_name: Some("Deleted Diff".to_string()),
            reason: DependencyPinReason::OrphanedLocal,
            bundled_osz_file: None,
            online_resolved: false,
        },
    ];

    let plan = plan_chot_chan_2(
        &scores,
        &target_installed_md5s,
        &online_resolutions,
        Some(&pinned_dependencies),
        "2026-10-28T04:00:00Z",
    );

    // 1. Safe score
    assert_eq!(plan.safe_scores.len(), 1);
    assert_eq!(plan.safe_scores[0].id, "score-already-installed");

    // 2. Pending downloads (bundled .osz map + resolved online map)
    assert_eq!(plan.pending_download_scores.len(), 2);
    let pending_ids: Vec<&str> = plan
        .pending_download_scores
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    assert!(pending_ids.contains(&"score-bundled-osz"));
    assert!(pending_ids.contains(&"score-resolved-online"));

    // 3. Resolved online downloads: set 30
    assert_eq!(plan.resolved_online_downloads.len(), 1);
    assert_eq!(plan.resolved_online_downloads[0].resolved_set_id, 30);
    assert_eq!(
        plan.resolved_online_downloads[0].beatmap_md5,
        "resolved_online_md5"
    );

    // 4. Quarantined replays: score 4
    assert_eq!(plan.quarantined_replays.len(), 1);
    let quarantined = &plan.quarantined_replays[0];
    assert_eq!(quarantined.missing_beatmap_md5, "unresolvable_deleted_md5");
    assert_eq!(quarantined.player_name, "Hero");
    assert_eq!(quarantined.replay_file, Some("replays/s4.osr".to_string()));
    assert_eq!(quarantined.beatmap_title, Some("Lost Map".to_string()));
    assert_eq!(quarantined.diff_name, Some("Deleted Diff".to_string()));
    assert!(quarantined.reason.contains("404 Not Found"));

    // 5. Diagnostic report JSON serialization
    assert_eq!(plan.report.total_orphans, 1);
    let report_json = format_orphaned_replays_report_json(&plan.report).unwrap();
    assert!(report_json.contains("unresolvable_deleted_md5"));
    assert!(report_json.contains("Lost Map"));
    assert!(report_json.contains("Hero"));
    assert!(report_json.contains("2026-10-28T04:00:00Z"));
}
