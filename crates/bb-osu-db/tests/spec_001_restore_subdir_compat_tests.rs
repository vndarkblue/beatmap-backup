//! Spec `001-backup-core-pipeline` — Locked Acceptance Test Suite (Group B: `TC-10`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_osu_db::{build_sidecar_candidate_paths, collect_bundle_beatmap_osz};
use std::fs;
use std::path::Path;

// TC-10 (`FR-03`, `FR-07`, `ENH-01`, `BUG-15`):
// - `collect_bundle_beatmap_osz` discovers `.osz` files inside `beatmaps/stable/` and `beatmaps/lazer/`
//   as well as legacy flat `beatmaps/` bundles.
// - `build_sidecar_candidate_paths` respects platform executable extension (`""` on Linux/macOS vs `"exe"` on Windows)
//   and includes cross-platform `.NET` RID publish directories (`win-x64`, `linux-x64`, `osx-x64`, `osx-arm64`).
#[test]
fn tc10_restore_discovers_source_subdirs_and_sidecar_uses_platform_exe_extension() {
    let temp = tempfile::tempdir().unwrap();

    // 1. Source-subdivided v3 bundle
    let subdir_bundle = temp.path().join("bundle_subdirs");
    fs::create_dir_all(subdir_bundle.join("beatmaps").join("stable")).unwrap();
    fs::create_dir_all(subdir_bundle.join("beatmaps").join("lazer")).unwrap();
    fs::write(
        subdir_bundle.join("manifest.bbak"),
        br#"{"formatVersion":3}"#,
    )
    .unwrap();

    let stable_osz = subdir_bundle
        .join("beatmaps")
        .join("stable")
        .join("101 Artist - StableMap.osz");
    let lazer_osz = subdir_bundle
        .join("beatmaps")
        .join("lazer")
        .join("a1b2c3d4 Artist - LazerMap.osz");
    fs::write(&stable_osz, b"PK_STABLE").unwrap();
    fs::write(&lazer_osz, b"PK_LAZER").unwrap();

    let discovered = collect_bundle_beatmap_osz(&subdir_bundle, &subdir_bundle);
    assert_eq!(discovered.len(), 2);
    assert!(discovered.contains(&stable_osz));
    assert!(discovered.contains(&lazer_osz));

    // 2. Legacy flat v3 bundle
    let flat_bundle = temp.path().join("bundle_flat");
    fs::create_dir_all(flat_bundle.join("beatmaps")).unwrap();
    fs::write(flat_bundle.join("manifest.bbak"), br#"{"formatVersion":3}"#).unwrap();
    let flat_osz = flat_bundle
        .join("beatmaps")
        .join("202 Artist - FlatMap.osz");
    fs::write(&flat_osz, b"PK_FLAT").unwrap();

    let discovered_flat = collect_bundle_beatmap_osz(&flat_bundle, &flat_bundle);
    assert_eq!(discovered_flat, vec![flat_osz]);

    // 3. Cross-platform sidecar binary candidate generation
    let unix_candidates = build_sidecar_candidate_paths(Some(Path::new("/opt/osu-backup")), "");
    assert_ne!(unix_candidates, [] as [std::path::PathBuf; 0]);
    assert!(
        unix_candidates.iter().all(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == "lazer-realm-reader")
        }),
        "Unix sidecar candidates must not append .exe: {unix_candidates:?}"
    );
    assert!(unix_candidates
        .iter()
        .any(|p| p.to_string_lossy().contains("linux-x64")));
    assert!(unix_candidates
        .iter()
        .any(|p| p.to_string_lossy().contains("osx-x64")));
    assert!(unix_candidates
        .iter()
        .any(|p| p.to_string_lossy().contains("osx-arm64")));

    let win_candidates =
        build_sidecar_candidate_paths(Some(Path::new(r"C:\Program Files\osu-backup")), "exe");
    assert_ne!(win_candidates, [] as [std::path::PathBuf; 0]);
    assert!(
        win_candidates.iter().all(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == "lazer-realm-reader.exe")
        }),
        "Windows sidecar candidates must end with lazer-realm-reader.exe: {win_candidates:?}"
    );
    assert!(win_candidates
        .iter()
        .any(|p| p.to_string_lossy().contains("win-x64")));
}
