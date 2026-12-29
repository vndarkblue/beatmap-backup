//! Spec `001-backup-core-pipeline` — Locked Acceptance & Adversarial Test Suite (Group A: `TC-01` → `TC-09`).
//!
//! Run `[HUMAN]` `StagingBundleGuard` tests (`TC-01` → `TC-04`) exclusively with:
//! `cargo test -p bb-fs --test spec_001_backup_tx_tests staging_guard`

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::case_sensitive_file_extension_comparisons
)]

use bb_core::models::backup::ClientSourceType;
use bb_core::models::restore::RestoreExecutionOptions;
use bb_fs::{
    matches_running_osu_client, resolve_linux_lazer_data_dir, sanitize_archive_filename,
    stage_lazer_restore, BundleAssetCategory, BundlePathAllocator, ObservedProcess,
    StagingBundleGuard,
};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

// TC-01 (`FR-02`): Happy path — StagingBundleGuard creates `.partial` and atomically commits to final bundle dir.
#[test]
fn tc01_staging_guard_commits_partial_to_final_bundle() {
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path();
    let ts = "2026-12-19_15-00-00";

    let guard = StagingBundleGuard::create(parent, ts).unwrap();

    let expected_partial = parent.join(format!("osu!backup_{ts}.partial"));
    let expected_final = parent.join(format!("osu!backup_{ts}"));

    assert_eq!(guard.partial_root(), expected_partial.as_path());
    assert_eq!(guard.expected_final_dir(), expected_final.as_path());
    assert!(guard.partial_root().is_dir());
    assert!(!expected_final.exists());

    let manifest_in_partial = guard.partial_root().join("manifest.bbak");
    fs::write(&manifest_in_partial, br#"{"formatVersion":3}"#).unwrap();

    let committed_dir = guard.commit().unwrap();
    assert_eq!(committed_dir, expected_final);
    assert!(committed_dir.is_dir());
    assert!(committed_dir.join("manifest.bbak").is_file());
    assert!(!expected_partial.exists());
}

// TC-02 (`FR-02`, `BUG-01`): Parent directory named `backup_*` or `osu!backup*` still creates an isolated child `.partial`
// and never pollutes or deletes pre-existing files in the parent folder on rollback/drop.
#[test]
fn tc02_staging_guard_parent_named_backup_prefix_still_creates_isolated_child() {
    let temp = tempfile::tempdir().unwrap();

    for tricky_parent_name in ["backup_my_games", "osu!backup_archive_2025"] {
        let parent = temp.path().join(tricky_parent_name);
        fs::create_dir_all(&parent).unwrap();
        let sentinel = parent.join("existing_precious_backup.bbak");
        fs::write(&sentinel, b"DO_NOT_DELETE").unwrap();

        let partial_snapshot: PathBuf;
        {
            let guard = StagingBundleGuard::create(&parent, "2026-12-19_15-01-00").unwrap();
            partial_snapshot = guard.partial_root().to_path_buf();

            assert_ne!(partial_snapshot, parent);
            assert!(partial_snapshot.starts_with(&parent));
            fs::write(partial_snapshot.join("temp_work.txt"), b"partial").unwrap();
            // Dropped here without `.commit()`!
        }

        assert!(
            parent.is_dir(),
            "Parent folder '{tricky_parent_name}' must never be removed"
        );
        assert_eq!(fs::read(&sentinel).unwrap(), b"DO_NOT_DELETE");
        assert!(
            !partial_snapshot.exists(),
            "Uncommitted .partial directory must be cleaned up on drop"
        );
    }
}

// TC-03 (`FR-02`): RAII Drop automatically deletes the entire `.partial` directory tree when dropped uncommitted.
#[test]
fn tc03_staging_guard_auto_deletes_partial_dir_on_uncommitted_drop() {
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path();
    let ts = "2026-12-19_15-02-00";

    let partial_dir: PathBuf;
    let final_dir: PathBuf;
    {
        let guard = StagingBundleGuard::create(parent, ts).unwrap();
        partial_dir = guard.partial_root().to_path_buf();
        final_dir = guard.expected_final_dir().to_path_buf();

        let nested_bm = partial_dir.join("beatmaps").join("stable");
        let nested_skin = partial_dir.join("skins").join("lazer");
        fs::create_dir_all(&nested_bm).unwrap();
        fs::create_dir_all(&nested_skin).unwrap();
        fs::write(nested_bm.join("123 Artist - Title.osz"), vec![0u8; 2048]).unwrap();
        fs::write(nested_skin.join("Yugen.osk"), vec![1u8; 1024]).unwrap();

        assert!(partial_dir.is_dir());
        // Simulate cancellation / early `?` return by dropping `guard` without `.commit()`
    }

    assert!(!partial_dir.exists());
    assert!(!final_dir.exists());
}

// TC-04 (`FR-02`): Same-second destination collision appends `-2`, `-3` instead of overwriting existing bundle.
#[test]
fn tc04_staging_guard_commit_appends_suffix_when_final_dir_exists() {
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path();
    let ts = "2026-12-19_15-03-00";

    let pre_existing = parent.join(format!("osu!backup_{ts}"));
    fs::create_dir_all(&pre_existing).unwrap();
    fs::write(pre_existing.join("first.txt"), b"FIRST").unwrap();

    let guard = StagingBundleGuard::create(parent, ts).unwrap();
    fs::write(guard.partial_root().join("second.txt"), b"SECOND").unwrap();
    let committed_second = guard.commit().unwrap();

    assert_eq!(committed_second, parent.join(format!("osu!backup_{ts}-2")));
    assert_eq!(
        fs::read(committed_second.join("second.txt")).unwrap(),
        b"SECOND"
    );
    assert_eq!(fs::read(pre_existing.join("first.txt")).unwrap(), b"FIRST");

    let guard_third = StagingBundleGuard::create(parent, ts).unwrap();
    fs::write(guard_third.partial_root().join("third.txt"), b"THIRD").unwrap();
    let committed_third = guard_third.commit().unwrap();
    assert_eq!(committed_third, parent.join(format!("osu!backup_{ts}-3")));
}

// TC-05 (`FR-03`): BundlePathAllocator separates Stable and Lazer assets into lowercase source subdirectories
// without altering original filenames when the same name exists across different sources.
#[test]
fn tc05_allocator_separates_stable_and_lazer_into_source_subdirs() {
    let temp = tempfile::tempdir().unwrap();
    let bundle_root = temp.path();
    let mut allocator = BundlePathAllocator::new();

    let (stable_abs, stable_rel) = allocator
        .allocate(
            bundle_root,
            BundleAssetCategory::Skins,
            ClientSourceType::Stable,
            "Yugen.osk",
        )
        .unwrap();
    let (lazer_abs, lazer_rel) = allocator
        .allocate(
            bundle_root,
            BundleAssetCategory::Skins,
            ClientSourceType::Lazer,
            "Yugen.osk",
        )
        .unwrap();

    assert_eq!(stable_rel, "skins/stable/Yugen.osk");
    assert_eq!(lazer_rel, "skins/lazer/Yugen.osk");
    assert_eq!(
        stable_abs,
        bundle_root.join("skins").join("stable").join("Yugen.osk")
    );
    assert_eq!(
        lazer_abs,
        bundle_root.join("skins").join("lazer").join("Yugen.osk")
    );
}

// TC-06 (`FR-03`): Case-insensitive filename collision within the SAME source appends ` (2)`, ` (3)` before extension.
#[test]
fn tc06_allocator_disambiguates_case_insensitive_collision_within_same_source() {
    let temp = tempfile::tempdir().unwrap();
    let bundle_root = temp.path();
    let mut allocator = BundlePathAllocator::new();

    let (_, rel1) = allocator
        .allocate(
            bundle_root,
            BundleAssetCategory::Beatmaps,
            ClientSourceType::Stable,
            "local Artist - Title.osz",
        )
        .unwrap();
    let (_, rel2) = allocator
        .allocate(
            bundle_root,
            BundleAssetCategory::Beatmaps,
            ClientSourceType::Stable,
            "LOCAL artist - title.osz",
        )
        .unwrap();
    let (_, rel3) = allocator
        .allocate(
            bundle_root,
            BundleAssetCategory::Beatmaps,
            ClientSourceType::Stable,
            "local Artist - Title.osz",
        )
        .unwrap();

    assert_eq!(rel1, "beatmaps/stable/local Artist - Title.osz");
    assert_eq!(rel2, "beatmaps/stable/LOCAL artist - title (2).osz");
    assert_eq!(rel3, "beatmaps/stable/local Artist - Title (3).osz");
}

// TC-07 (`FR-03`, Red Line #3 & Cross-Platform Linux/Windows):
// - No UTF-8 char-boundary panic on long multi-byte Japanese/Vietnamese strings; total filename <= 180 bytes.
// - Empty stems (`".osz"`, `"   .osk"`) preserve extension (`"unnamed.osz"`, `"unnamed.osk"`) without creating Linux dotfiles.
// - Path traversal & Windows reserved names stay strictly inside `<bundle_root>/<category>/<source>/` with POSIX `/` manifest path.
#[test]
fn tc07_allocator_and_sanitizer_handle_traversal_utf8_boundary_and_linux_limits() {
    // 1. Multi-byte UTF-8 boundary truncation across all 3 modulo-3 byte alignments ("", "a", "aa")
    for prefix in ["", "a", "aa"] {
        let heavy_multibyte = format!("{prefix}{}.osz", "初音ミクの激唱".repeat(25));
        let sanitized_unicode = sanitize_archive_filename(&heavy_multibyte);
        assert!(
            sanitized_unicode.len() <= 180,
            "Expected <= 180 UTF-8 bytes for Linux ext4 + .tmp headroom, got {} bytes",
            sanitized_unicode.len()
        );
        assert!(sanitized_unicode.ends_with(".osz"));
    }

    // 2. Empty stem with extension must not lose extension or become a Linux hidden dotfile
    assert_eq!(sanitize_archive_filename(".osz"), "unnamed.osz");
    assert_eq!(sanitize_archive_filename("   .osk"), "unnamed.osk");
    assert!(!sanitize_archive_filename("...osr").starts_with('.'));

    // 3. Adversarial traversal & Windows reserved device stem via BundlePathAllocator
    let temp = tempfile::tempdir().unwrap();
    let bundle_root = temp.path();
    let mut allocator = BundlePathAllocator::new();

    for malicious in ["../../CON.osz", r"..\evil:stream?.osk", "NUL.osr"] {
        let (abs_path, rel_path) = allocator
            .allocate(
                bundle_root,
                BundleAssetCategory::Beatmaps,
                ClientSourceType::Stable,
                malicious,
            )
            .unwrap();

        assert!(
            abs_path.starts_with(bundle_root.join("beatmaps").join("stable")),
            "Allocated path escaped target source subdir: {}",
            abs_path.display()
        );
        assert!(rel_path.starts_with("beatmaps/stable/"));
        assert!(!rel_path.contains('\\'));
        assert!(!rel_path.contains(".."));

        let stem = abs_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_uppercase();
        assert_ne!(stem, "CON");
        assert_ne!(stem, "NUL");
    }
}

// TC-08 (`FR-03`, `ENH-01`): Lazer Staging discovers files from BOTH new `{stable,lazer}/` source subfolders
// (without overwriting same-named skins across sources!) AND legacy flat v3 bundles.
#[test]
fn tc08_lazer_staging_reads_both_source_subdirs_and_legacy_flat_bundles() {
    let temp = tempfile::tempdir().unwrap();

    // 1. New source-subdivided bundle with same-named skin in both `stable/` and `lazer/`
    let new_bundle = temp.path().join("bundle_v3_subdirs");
    fs::create_dir_all(new_bundle.join("beatmaps").join("stable")).unwrap();
    fs::create_dir_all(new_bundle.join("beatmaps").join("lazer")).unwrap();
    fs::create_dir_all(new_bundle.join("skins").join("stable")).unwrap();
    fs::create_dir_all(new_bundle.join("skins").join("lazer")).unwrap();
    fs::create_dir_all(new_bundle.join("replays").join("stable")).unwrap();
    fs::create_dir_all(new_bundle.join("replays").join("lazer")).unwrap();

    fs::write(new_bundle.join("manifest.bbak"), br#"{"formatVersion":3}"#).unwrap();
    fs::write(
        new_bundle
            .join("beatmaps")
            .join("stable")
            .join("100 A - B.osz"),
        b"STABLE_OSZ",
    )
    .unwrap();
    fs::write(
        new_bundle
            .join("beatmaps")
            .join("lazer")
            .join("deadbeef C - D.osz"),
        b"LAZER_OSZ",
    )
    .unwrap();
    fs::write(
        new_bundle.join("skins").join("stable").join("Yugen.osk"),
        b"STABLE_SKIN_BYTES",
    )
    .unwrap();
    fs::write(
        new_bundle.join("skins").join("lazer").join("Yugen.osk"),
        b"LAZER_SKIN_BYTES",
    )
    .unwrap();
    fs::write(
        new_bundle.join("replays").join("stable").join("rep1.osr"),
        b"REP_1",
    )
    .unwrap();
    fs::write(
        new_bundle.join("replays").join("lazer").join("rep2.osr"),
        b"REP_2",
    )
    .unwrap();

    let staging_new = temp.path().join("staging_new");
    let opts = RestoreExecutionOptions {
        restore_beatmaps: true,
        restore_skins: true,
        restore_scores: true,
        ..RestoreExecutionOptions::default()
    };

    let res_new = stage_lazer_restore(&new_bundle, &staging_new, &opts, |_, _, _| {}).unwrap();
    assert_eq!(res_new.staged_beatmaps.len(), 2);
    assert_eq!(res_new.staged_skins.len(), 2);
    assert_eq!(res_new.staged_replays.len(), 2);

    // Ensure both Yugen skins exist as distinct files with intact payloads (neither overwrote the other)
    let staged_skin_payloads: HashSet<Vec<u8>> = res_new
        .staged_skins
        .iter()
        .map(|p| fs::read(p).unwrap())
        .collect();
    assert!(staged_skin_payloads.contains(b"STABLE_SKIN_BYTES".as_slice()));
    assert!(staged_skin_payloads.contains(b"LAZER_SKIN_BYTES".as_slice()));

    // 2. Legacy flat v3 bundle
    let flat_bundle = temp.path().join("bundle_v3_flat");
    fs::create_dir_all(flat_bundle.join("beatmaps")).unwrap();
    fs::create_dir_all(flat_bundle.join("skins")).unwrap();
    fs::create_dir_all(flat_bundle.join("replays")).unwrap();
    fs::write(flat_bundle.join("manifest.bbak"), br#"{"formatVersion":3}"#).unwrap();
    fs::write(
        flat_bundle.join("beatmaps").join("200 Flat - Map.osz"),
        b"FLAT_OSZ",
    )
    .unwrap();
    fs::write(flat_bundle.join("skins").join("Classic.osk"), b"FLAT_SKIN").unwrap();
    fs::write(flat_bundle.join("replays").join("flat.osr"), b"FLAT_REP").unwrap();

    let staging_flat = temp.path().join("staging_flat");
    let res_flat = stage_lazer_restore(&flat_bundle, &staging_flat, &opts, |_, _, _| {}).unwrap();
    assert_eq!(res_flat.staged_beatmaps.len(), 1);
    assert_eq!(res_flat.staged_skins.len(), 1);
    assert_eq!(res_flat.staged_replays.len(), 1);
}

// TC-09 (`FR-04`, `FR-07`, `BUG-13`, `BUG-15`): Cross-platform process classifier (Windows Stable vs Lazer,
// Arch Linux AUR `dotnet osu!.dll` & `/opt/osu-lazer/osu!`, AppImage, Flatpak, Linux Wine `osu!.exe`,
// negative sidecar check) and `$XDG_DATA_HOME/osu` priority on Linux.
#[test]
fn tc09_process_classifier_and_xdg_detect_windows_wine_appimage_flatpak_and_arch_aur() {
    // 1. Windows osu!stable inside target install dir
    let win_stable = ObservedProcess {
        pid: 100,
        name: "osu!.exe".to_string(),
        exe_path: Some(PathBuf::from(r"D:\Games\osu!\osu!.exe")),
        cmdline: vec![r"D:\Games\osu!\osu!.exe".to_string()],
    };
    assert!(matches_running_osu_client(
        &win_stable,
        ClientSourceType::Stable,
        Some(Path::new(r"D:\Games\osu!"))
    ));
    assert!(!matches_running_osu_client(
        &win_stable,
        ClientSourceType::Lazer,
        Some(Path::new(r"C:\Users\Player\AppData\Roaming\osu"))
    ));

    // 2. Windows osu!lazer (exe in Local\osulazer while data dir is Roaming\osu)
    let win_lazer = ObservedProcess {
        pid: 101,
        name: "osu!.exe".to_string(),
        exe_path: Some(PathBuf::from(
            r"C:\Users\Player\AppData\Local\osulazer\current\osu!.exe",
        )),
        cmdline: vec![r"C:\Users\Player\AppData\Local\osulazer\current\osu!.exe".to_string()],
    };
    assert!(matches_running_osu_client(
        &win_lazer,
        ClientSourceType::Lazer,
        Some(Path::new(r"C:\Users\Player\AppData\Roaming\osu"))
    ));
    assert!(!matches_running_osu_client(
        &win_lazer,
        ClientSourceType::Stable,
        Some(Path::new(r"D:\Games\osu!"))
    ));

    // 3. Arch Linux AUR `osu-lazer` source package (`exec dotnet /usr/lib/osu-lazer/osu!.dll`)
    let arch_aur_dotnet = ObservedProcess {
        pid: 201,
        name: "dotnet".to_string(),
        exe_path: Some(PathBuf::from("/usr/share/dotnet/dotnet")),
        cmdline: vec![
            "dotnet".to_string(),
            "/usr/lib/osu-lazer/osu!.dll".to_string(),
        ],
    };
    assert!(matches_running_osu_client(
        &arch_aur_dotnet,
        ClientSourceType::Lazer,
        Some(Path::new("/home/player/.local/share/osu"))
    ));
    assert!(!matches_running_osu_client(
        &arch_aur_dotnet,
        ClientSourceType::Stable,
        None
    ));

    // 4. Arch Linux AUR `osu-lazer-bin` (`/opt/osu-lazer/osu!`)
    let arch_aur_bin = ObservedProcess {
        pid: 202,
        name: "osu!".to_string(),
        exe_path: Some(PathBuf::from("/opt/osu-lazer/osu!")),
        cmdline: vec!["/opt/osu-lazer/osu!".to_string()],
    };
    assert!(matches_running_osu_client(
        &arch_aur_bin,
        ClientSourceType::Lazer,
        Some(Path::new("/home/player/.local/share/osu"))
    ));

    // 5. Linux AppImage & Flatpak
    let linux_appimage = ObservedProcess {
        pid: 203,
        name: "osu!".to_string(),
        exe_path: Some(PathBuf::from("/tmp/.mount_osuXYZ123/usr/bin/osu!")),
        cmdline: vec!["/home/player/Applications/osu.AppImage".to_string()],
    };
    let linux_flatpak = ObservedProcess {
        pid: 204,
        name: "osu!".to_string(),
        exe_path: Some(PathBuf::from("/app/bin/osu!")),
        cmdline: vec!["/app/bin/osu!".to_string()],
    };
    assert!(matches_running_osu_client(
        &linux_appimage,
        ClientSourceType::Lazer,
        None
    ));
    assert!(matches_running_osu_client(
        &linux_flatpak,
        ClientSourceType::Lazer,
        None
    ));

    // 6. Linux Wine / osu-winello running osu!stable (15-char Linux comm truncation `wine64-preloade`)
    let linux_wine_stable = ObservedProcess {
        pid: 205,
        name: "wine64-preloade".to_string(),
        exe_path: Some(PathBuf::from("/usr/bin/wine64-preloader")),
        cmdline: vec![r"C:\osu!\osu!.exe".to_string()],
    };
    assert!(matches_running_osu_client(
        &linux_wine_stable,
        ClientSourceType::Stable,
        None
    ));
    assert!(!matches_running_osu_client(
        &linux_wine_stable,
        ClientSourceType::Lazer,
        None
    ));

    // 7. Negative checks: our own `lazer-realm-reader` sidecar under `dotnet` and `osu-backup` must NEVER match!
    let sidecar_proc = ObservedProcess {
        pid: 301,
        name: "dotnet".to_string(),
        exe_path: Some(PathBuf::from("/usr/share/dotnet/dotnet")),
        cmdline: vec![
            "dotnet".to_string(),
            "/opt/osu-backup/sidecars/lazer-realm-reader.dll".to_string(),
            "/home/player/.local/share/osu/client.realm".to_string(),
        ],
    };
    let self_app = ObservedProcess {
        pid: 302,
        name: "osu-backup".to_string(),
        exe_path: Some(PathBuf::from("/usr/bin/osu-backup")),
        cmdline: vec!["/usr/bin/osu-backup".to_string()],
    };
    for proc_item in [&sidecar_proc, &self_app] {
        assert!(!matches_running_osu_client(
            proc_item,
            ClientSourceType::Stable,
            None
        ));
        assert!(!matches_running_osu_client(
            proc_item,
            ClientSourceType::Lazer,
            None
        ));
        assert!(!matches_running_osu_client(
            proc_item,
            ClientSourceType::Hybrid,
            None
        ));
    }

    // 8. Linux `$XDG_DATA_HOME/osu` priority over Flatpak and `~/.local/share/osu`
    let temp = tempfile::tempdir().unwrap();
    let fake_home = temp.path().join("home_player");
    let custom_xdg = temp.path().join("custom_xdg_data");
    let flatpak_osu = fake_home
        .join(".var")
        .join("app")
        .join("sh.ppy.osu")
        .join("data")
        .join("osu");
    fs::create_dir_all(&flatpak_osu).unwrap();
    fs::create_dir_all(custom_xdg.join("osu")).unwrap();

    assert_eq!(
        resolve_linux_lazer_data_dir(Some(&custom_xdg), Some(&fake_home)),
        Some(custom_xdg.join("osu"))
    );
    assert_eq!(
        resolve_linux_lazer_data_dir(None, Some(&fake_home)),
        Some(flatpak_osu)
    );

    let clean_home = temp.path().join("clean_home");
    fs::create_dir_all(&clean_home).unwrap();
    assert_eq!(
        resolve_linux_lazer_data_dir(None, Some(&clean_home)),
        Some(clean_home.join(".local").join("share").join("osu"))
    );
}

#[test]
fn f02_wine_comm_with_target_dir_and_lazer_marker_dir_process_guard() {
    // 1. Wine comm == "osu!.exe" with exe_path == "/usr/bin/wine64-preloader" and target_dir = Some(...)
    let wine_comm_osu = ObservedProcess {
        pid: 206,
        name: "osu!.exe".to_string(),
        exe_path: Some(PathBuf::from("/usr/bin/wine64-preloader")),
        cmdline: vec![],
    };
    assert!(matches_running_osu_client(
        &wine_comm_osu,
        ClientSourceType::Stable,
        Some(Path::new("/home/player/osu-stable"))
    ));
    assert!(!matches_running_osu_client(
        &wine_comm_osu,
        ClientSourceType::Lazer,
        Some(Path::new("/home/player/osu-lazer"))
    ));

    // 2. Empty target_dir fails safe instead of returning false
    let win_other = ObservedProcess {
        pid: 207,
        name: "osu!.exe".to_string(),
        exe_path: Some(PathBuf::from(r"D:\Games\osu!\osu!.exe")),
        cmdline: vec![r"D:\Games\osu!\osu!.exe".to_string()],
    };
    assert!(matches_running_osu_client(
        &win_other,
        ClientSourceType::Stable,
        Some(Path::new(""))
    ));

    // 3. is_osu_process_running handles mock Lazer client.realm / storage.ini dirs and empty Path::new("")
    let temp = tempfile::tempdir().unwrap();
    let lazer_realm = temp.path().join("lazer_realm");
    fs::create_dir_all(&lazer_realm).unwrap();
    fs::write(lazer_realm.join("client.realm"), b"realm").unwrap();
    assert!(bb_fs::is_osu_process_running(Some(&lazer_realm)).is_ok());

    let lazer_ini = temp.path().join("lazer_ini");
    fs::create_dir_all(&lazer_ini).unwrap();
    fs::write(lazer_ini.join("storage.ini"), b"FullPath = .").unwrap();
    assert!(bb_fs::is_osu_process_running(Some(&lazer_ini)).is_ok());
    assert!(bb_fs::is_osu_process_running(Some(Path::new(""))).is_ok());
}
