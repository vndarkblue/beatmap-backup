#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::similar_names,
    clippy::too_many_lines
)]

use bb_core::models::skin::SkinClassification;
use bb_fs::{
    build_lazer_skin_id, build_stable_skin_id, canonicalize_skin_ini_semantics,
    classify_skin_entries, classify_skin_files, compute_skin_content_fingerprint,
    decode_skin_ini_bytes, is_os_junk_entry, is_root_lazer_layout_json, is_root_skin_ini,
    is_root_skininfo_json, normalize_skin_name, package_skin_osk, parse_skininfo_json_bytes,
    scan_stable_skins, FsError, SkinInfoParseOutcome,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn create_dir_link(link_path: &Path, target_dir: &Path) -> bool {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &link_path.to_string_lossy(),
                &target_dir.to_string_lossy(),
            ])
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target_dir, link_path).is_ok()
    }
}

// TC-05 (`FR-01`, `BUG-10`, `A1`): Complete 7-row classification decision table separating
// `skininfo.json` metadata from the 4 root Layout JSONs and inspecting `InstantiationInfo`.
#[test]
fn tc05_classification_decision_table_separates_skininfo_metadata_root_layouts_and_instantiation() {
    // Whitelist & root-only predicates
    assert!(is_root_skin_ini("skin.ini"));
    assert!(is_root_skin_ini("SKIN.INI"));
    assert!(!is_root_skin_ini("sub/skin.ini"));
    assert!(is_root_skininfo_json("skininfo.json"));
    assert!(!is_root_skininfo_json("sub/skininfo.json"));
    for layout in [
        "MainHUDComponents.json",
        "SongSelect.json",
        "Playfield.json",
        "skin.json",
        "MAINHUDCOMPONENTS.JSON",
    ] {
        assert!(
            is_root_lazer_layout_json(layout),
            "expected layout: {layout}"
        );
    }
    for non_layout in [
        "skininfo.json",
        "metadata.json",
        "notskin.json",
        "config.json",
        "sub/skin.json",
        "layout/MainHUDComponents.json",
    ] {
        assert!(
            !is_root_lazer_layout_json(non_layout),
            "must NOT be layout json: {non_layout}"
        );
    }

    // parse_skininfo_json_bytes
    assert_eq!(
        parse_skininfo_json_bytes(
            br#"{"InstantiationInfo":"osu.Game.Skinning.LegacySkin, osu.Game"}"#
        ),
        SkinInfoParseOutcome::LegacyCompatible
    );
    assert_eq!(
        parse_skininfo_json_bytes(br#"{"InstantiationInfo":""}"#),
        SkinInfoParseOutcome::LegacyCompatible
    );
    assert_eq!(
        parse_skininfo_json_bytes(br#"{"InstantiationInfo":null}"#),
        SkinInfoParseOutcome::LegacyCompatible
    );
    assert_eq!(
        parse_skininfo_json_bytes(br#"{"Name":"JustMetadata"}"#),
        SkinInfoParseOutcome::LegacyCompatible
    );
    for modern in [
        r#"{"InstantiationInfo":"osu.Game.Skinning.ArgonSkin, osu.Game"}"#,
        r#"{"InstantiationInfo":"osu.Game.Skinning.TrianglesSkin, osu.Game"}"#,
        r#"{"InstantiationInfo":"osu.Game.Skinning.RetroSkin, osu.Game"}"#,
        r#"{"InstantiationInfo":"osu.Game.Skinning.FutureCustomSkin, osu.Game"}"#,
    ] {
        assert_eq!(
            parse_skininfo_json_bytes(modern.as_bytes()),
            SkinInfoParseOutcome::ModernLazerOnly
        );
    }
    assert_eq!(
        parse_skininfo_json_bytes(b"{not valid json"),
        SkinInfoParseOutcome::Malformed
    );
    assert_eq!(
        parse_skininfo_json_bytes(br#"{"InstantiationInfo":12345}"#),
        SkinInfoParseOutcome::Malformed
    );

    // Row 1: Modern/unknown InstantiationInfo -> LazerOnly regardless of skin.ini
    assert_eq!(
        classify_skin_entries(
            &["skin.ini", "skininfo.json", "hitcircle.png"],
            SkinInfoParseOutcome::ModernLazerOnly
        ),
        SkinClassification::LazerOnly
    );
    // Row 2 & 3: Malformed skininfo.json -> PartialStable with skin.ini, LazerOnly without
    assert_eq!(
        classify_skin_entries(
            &["skin.ini", "skininfo.json"],
            SkinInfoParseOutcome::Malformed
        ),
        SkinClassification::PartialStable
    );
    assert_eq!(
        classify_skin_entries(
            &["skininfo.json", "cursor.png"],
            SkinInfoParseOutcome::Malformed
        ),
        SkinClassification::LazerOnly
    );
    // Row 4: Legacy/empty + skin.ini + >=1 root Layout JSON -> PartialStable
    assert_eq!(
        classify_skin_entries(
            &["skin.ini", "MainHUDComponents.json"],
            SkinInfoParseOutcome::LegacyCompatible
        ),
        SkinClassification::PartialStable
    );
    // Row 5: Legacy/empty + skin.ini + valid skininfo.json + 0 Layout JSON -> Universal!
    assert_eq!(
        classify_skin_entries(
            &["skin.ini", "skininfo.json", "cursor.png"],
            SkinInfoParseOutcome::LegacyCompatible
        ),
        SkinClassification::Universal
    );
    // Row 6: No skin.ini + Layout JSON or skininfo.json -> LazerOnly
    assert_eq!(
        classify_skin_entries(&["SongSelect.json"], SkinInfoParseOutcome::NotPresent),
        SkinClassification::LazerOnly
    );
    assert_eq!(
        classify_skin_entries(&["skininfo.json"], SkinInfoParseOutcome::LegacyCompatible),
        SkinClassification::LazerOnly
    );
    // Row 7: Pure asset & non-root / non-whitelisted JSON -> Universal (no `notskin.json` cheat)
    assert_eq!(
        classify_skin_files(&[
            "cursor.png",
            "metadata.json",
            "sub/skin.json",
            "notskin.json"
        ]),
        SkinClassification::Universal
    );
    assert_eq!(
        classify_skin_files(&["skin.ini", "gosumemory/config.json", "credits.json"]),
        SkinClassification::Universal
    );
}

// TC-06 (`FR-02`, `A5`): Unicode NFC normalization, shared `skin.ini` decoder & semantics,
// SHA-256 content sensitivity, case-colliding `ext4` paths, config/junk exclusion, 0-asset `None`.
#[test]
fn tc06_normalization_skin_ini_semantics_and_sha256_fingerprint_handle_unicode_and_collisions() {
    // Unicode NFD ("Cafe\u{0301}") vs NFC ("Caf\u{00e9}")
    let nfd = "  Cafe\u{0301} Skin  ";
    let nfc = "caf\u{00e9} skin";
    assert_eq!(normalize_skin_name(nfd), normalize_skin_name(nfc));

    // Shared BOM + lossy UTF-8 decoder
    let mut bom_bytes = vec![0xEF, 0xBB, 0xBF];
    bom_bytes.extend_from_slice(b"[General]\r\nName: Foo\r\n");
    bom_bytes.extend_from_slice(&[0xFF, 0xFE]); // invalid UTF-8 bytes handled lossily without panic
    let decoded = decode_skin_ini_bytes(&bom_bytes);
    assert!(!decoded.starts_with('\u{FEFF}'));
    assert!(decoded.contains("[General]"));

    // skin.ini semantics: comments, whitespace, Name & Author ignored; gameplay keys preserved
    let ini_a = "[General]\n// comment\nName: WhiteCat 1.0\nAuthor: CK\nCursorRotate: 0\n\n[Colours]\nCombo1: 255, 0, 0\n";
    let ini_b = "[General]\r\nName: WhiteCat (Lazer)\r\nAuthor: Unknown\r\nCursorRotate: 0 // inline\r\n[Colours]\r\nCombo1: 255, 0, 0\r\n";
    let ini_c = "[General]\nName: WhiteCat 1.0\nAuthor: CK\nCursorRotate: 1\n[Colours]\nCombo1: 255, 0, 0\n";
    assert_eq!(
        canonicalize_skin_ini_semantics(ini_a),
        canonicalize_skin_ini_semantics(ini_b)
    );
    assert_ne!(
        canonicalize_skin_ini_semantics(ini_a),
        canonicalize_skin_ini_semantics(ini_c)
    );

    // Same-size 4-byte cursor.png with 1-byte content diff -> different SHA-256 fingerprint
    let h1 = sha256_hex(b"AAAA");
    let h2 = sha256_hex(b"AAAB");
    let fp1 = compute_skin_content_fingerprint(
        &[("cursor.png".to_string(), h1.to_uppercase())],
        Some(ini_a),
    );
    let fp1_lower =
        compute_skin_content_fingerprint(&[("cursor.png".to_string(), h1.clone())], Some(ini_b));
    let fp2 = compute_skin_content_fingerprint(&[("cursor.png".to_string(), h2)], Some(ini_a));
    let fp_ini_diff =
        compute_skin_content_fingerprint(&[("cursor.png".to_string(), h1.clone())], Some(ini_c));

    assert!(fp1.is_some());
    assert_eq!(
        fp1, fp1_lower,
        "hex case & Name/Author/comment must not alter fingerprint"
    );
    assert_ne!(
        fp1, fp2,
        "1-byte asset diff at same size must alter fingerprint"
    );
    assert_ne!(
        fp1, fp_ini_diff,
        "gameplay skin.ini diff must alter fingerprint"
    );

    // Config & OS junk entries excluded if passed alongside assets
    assert!(is_os_junk_entry("Thumbs.db"));
    assert!(is_os_junk_entry("sub/.DS_Store"));
    assert!(is_os_junk_entry("__MACOSX/cursor.png"));

    // Case-colliding ext4 paths (Cursor.png + cursor.png) both retained (distinct from 1-file skin)
    let fp_colliding = compute_skin_content_fingerprint(
        &[
            ("Cursor.png".to_string(), h1.clone()),
            ("cursor.png".to_string(), h1.clone()),
        ],
        Some(ini_a),
    );
    assert_ne!(fp1, fp_colliding);

    // 0 non-config assets -> None (never auto-merged)
    assert_eq!(compute_skin_content_fingerprint(&[], Some(ini_a)), None);
}

// TC-07 (`FR-03`, `FR-04`, `A6`, `NOTE-XPLAT`): Case-insensitive `skins/`, external Region-1 `SkinDir`,
// preserving distinct folders with identical `Name:`, uniform IDs, and Err on missing `stable_root`.
#[test]
fn tc07_scan_stable_skins_resolves_case_insensitive_dir_preserves_same_name_folders_and_errors_on_missing_root(
) {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("osu_stable");
    let external_root = temp.path().join("external_skins_dir");

    // Lowercase `skins/` (NOTE-XPLAT) with `Skin.INI` arbitrary casing
    let wc1 = stable_root.join("skins").join("WC_1");
    fs::create_dir_all(&wc1).unwrap();
    fs::write(
        wc1.join("Skin.INI"),
        "[General]\nName: WhiteCat\nAuthor: A\n",
    )
    .unwrap();
    fs::write(wc1.join("cursor.png"), b"img1").unwrap();

    // Custom SkinDir inside stable_root with SAME Name: WhiteCat
    let wc2 = stable_root.join("CustomSkins").join("WC_2");
    fs::create_dir_all(&wc2).unwrap();
    fs::write(
        wc2.join("skin.ini"),
        "[General]\nName: WhiteCat\nAuthor: B\n",
    )
    .unwrap();
    fs::write(wc2.join("cursor.png"), b"img2").unwrap();

    // Region-1 external SkinDir outside stable_root
    let ext_skin = external_root.join("ExtSkin");
    fs::create_dir_all(&ext_skin).unwrap();
    fs::write(ext_skin.join("skin.ini"), "[General]\nName: External\n").unwrap();
    fs::write(ext_skin.join("hitcircle.png"), b"ext").unwrap();

    // cfg references CustomSkins, duplicate canonical reference to `skins`, and external_root
    fs::write(
        stable_root.join("osu!.Player.cfg"),
        format!(
            "SkinDir = CustomSkins\nSkinDirectory = skins\nSkinDir = {}\n",
            external_root.display()
        ),
    )
    .unwrap();

    let records = scan_stable_skins(&stable_root).expect("scan_stable_skins must succeed");
    assert_eq!(
        records.len(),
        3,
        "Must keep WC_1, WC_2 (same Name), and ExtSkin while deduping duplicate canonical skins root"
    );

    let canonical_skins = dunce::canonicalize(stable_root.join("skins")).unwrap();
    let expected_wc1_id = build_stable_skin_id(&canonical_skins, "WC_1");
    assert!(expected_wc1_id.starts_with("stable:"));
    assert!(expected_wc1_id.ends_with(":WC_1"));
    assert!(records.iter().any(|r| r.id == expected_wc1_id));
    assert_eq!(
        build_lazer_skin_id("AABBCCDD-1111-2222-3333-444455556666"),
        "lazer:aabbccdd-1111-2222-3333-444455556666"
    );

    // Missing stable_root returns Tier-1 Err
    let missing = temp.path().join("does_not_exist");
    assert!(scan_stable_skins(&missing).is_err());
}

// TC-08 (`FR-04`, `FR-05`, `A4`, `A7`): 2-Zone symlink/NTFS junction guard, empty/OS-junk filtering,
// and `package_skin_osk` Tier-1 `DestinationIo` vs Tier-2 `EmptyArchive`/`SymlinkRejected` + `PackagedSkinStats`.
#[test]
fn tc08_two_zone_symlink_guard_empty_junk_filter_and_package_skin_osk_error_tiers() {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("stable");
    let skins_dir = stable_root.join("Skins");
    fs::create_dir_all(&skins_dir).unwrap();

    // 1. Empty 0-file folder & OS-junk-only folder -> skipped on scan, EmptyArchive on package
    let empty_skin = skins_dir.join("EmptySkin");
    fs::create_dir_all(empty_skin.join("empty_sub")).unwrap();

    let junk_skin = skins_dir.join("JunkOnlySkin");
    fs::create_dir_all(junk_skin.join("__MACOSX")).unwrap();
    fs::write(junk_skin.join("Thumbs.db"), b"junk").unwrap();
    fs::write(junk_skin.join(".DS_Store"), b"junk").unwrap();
    fs::write(junk_skin.join("Desktop.ini"), b"junk").unwrap();
    fs::write(junk_skin.join("__MACOSX").join("cursor.png"), b"junk").unwrap();

    assert!(matches!(
        package_skin_osk(&empty_skin, &temp.path().join("empty.osk")),
        Err(FsError::EmptyArchive { .. })
    ));
    assert!(matches!(
        package_skin_osk(&junk_skin, &temp.path().join("junk.osk")),
        Err(FsError::EmptyArchive { .. })
    ));

    // 2. Valid skin -> exact PackagedSkinStats (excluding OS junk)
    let valid_skin = skins_dir.join("ValidSkin");
    fs::create_dir_all(&valid_skin).unwrap();
    fs::write(valid_skin.join("skin.ini"), b"[General]\nName: Valid\n").unwrap();
    fs::write(valid_skin.join("cursor.png"), b"1234567890").unwrap();
    fs::write(valid_skin.join("Thumbs.db"), b"ignored_junk").unwrap();

    let valid_osk = temp.path().join("valid.osk");
    let stats = package_skin_osk(&valid_skin, &valid_osk).expect("valid skin must package");
    assert_eq!(stats.packaged_file_count, 2);
    assert_eq!(stats.uncompressed_bytes, 22 + 10);
    assert_eq!(stats.archive_bytes, fs::metadata(&valid_osk).unwrap().len());
    assert!(stats.archive_bytes > 22);

    // 3. Tier-1 DestinationIo when destination parent is an existing regular file
    let blocking_file = temp.path().join("not_a_dir");
    fs::write(&blocking_file, b"blocker").unwrap();
    let bad_dest = blocking_file.join("out.osk");
    assert!(matches!(
        package_skin_osk(&valid_skin, &bad_dest),
        Err(FsError::DestinationIo { .. })
    ));

    // 4. Region-2 Symlink / NTFS Junction defense
    let outside_target = temp.path().join("outside_secret");
    fs::create_dir_all(&outside_target).unwrap();
    fs::write(outside_target.join("secret.png"), b"secret").unwrap();

    let top_level_link = skins_dir.join("LinkedSkinFolder");
    let nested_skin = skins_dir.join("NestedLinkSkin");
    fs::create_dir_all(&nested_skin).unwrap();
    fs::write(nested_skin.join("cursor.png"), b"ok").unwrap();
    let nested_link = nested_skin.join("escape_dir");

    let created_top = create_dir_link(&top_level_link, &outside_target);
    let created_nested = create_dir_link(&nested_link, &outside_target);
    assert!(
        created_top && created_nested,
        "Test environment must support directory junction (Windows) or symlink (Unix)"
    );

    let scanned = scan_stable_skins(&stable_root).unwrap();
    assert!(
        scanned.iter().all(|s| s.name != "EmptySkin"
            && s.name != "JunkOnlySkin"
            && s.name != "LinkedSkinFolder"),
        "Empty, junk-only, and top-level linked folders must be skipped on scan"
    );
    let nested_rec = scanned
        .iter()
        .find(|s| s.folder_or_hash_path.ends_with("NestedLinkSkin"))
        .expect("NestedLinkSkin should be listed with content_fingerprint = None");
    assert_eq!(nested_rec.content_fingerprint, None);

    let nested_osk = temp.path().join("nested.osk");
    assert!(matches!(
        package_skin_osk(&nested_skin, &nested_osk),
        Err(FsError::SymlinkRejected(_))
    ));
    assert!(
        !nested_osk.exists(),
        "Rejected skin must not leave .osk behind"
    );
}

// TC-19 (`FR-02`): Only normalized paths participate in the fingerprint.
// Raw spelling breaks ties while sorting colliding entries, but must not change equality.
#[test]
fn tc19_fingerprint_normalizes_path_case_and_unicode_without_losing_collisions() {
    let hash_a = sha256_hex(b"asset a");
    let hash_b = sha256_hex(b"asset b");
    let ini = Some("[General]\nCursorRotate: 0\n");
    let composed = vec![("Textures/Caf\u{00e9}.png".to_string(), hash_a.clone())];
    let decomposed = vec![("textures/cafe\u{0301}.png".to_string(), hash_a.clone())];
    let first = compute_skin_content_fingerprint(&composed, ini);
    assert!(first.is_some());
    assert_eq!(first, compute_skin_content_fingerprint(&decomposed, ini));

    let colliding = vec![
        ("Cursor.png".to_string(), hash_a.clone()),
        ("cursor.png".to_string(), hash_b),
    ];
    let mut reversed = colliding.clone();
    reversed.reverse();
    let both = compute_skin_content_fingerprint(&colliding, ini);
    assert_eq!(both, compute_skin_content_fingerprint(&reversed, ini));
    assert_ne!(
        both,
        compute_skin_content_fingerprint(&[("cursor.png".to_string(), hash_a)], ini)
    );
}

// TC-20 (`FR-02`): An absent root skin.ini makes a skin ineligible for automatic merging.
#[test]
fn tc20_missing_skin_ini_never_produces_a_merge_fingerprint() {
    let assets = vec![("cursor.png".to_string(), sha256_hex(b"cursor"))];
    assert_eq!(compute_skin_content_fingerprint(&assets, None), None);

    let temp = tempdir().unwrap();
    let skin_dir = temp.path().join("Skins/NoIni");
    fs::create_dir_all(&skin_dir).unwrap();
    fs::write(skin_dir.join("cursor.png"), b"cursor").unwrap();
    let records = scan_stable_skins(temp.path()).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].content_fingerprint, None);
}

// TC-21 (`FR-04`, `FR-05`): A Unix filename containing backslashes must not become
// a traversal entry when the archive path is converted to POSIX separators.
#[cfg(unix)]
#[test]
fn tc21_package_rejects_source_names_that_would_be_zip_traversal() {
    let temp = tempdir().unwrap();
    let skin = temp.path().join("skin");
    let dest = temp.path().join("skin.osk");
    fs::create_dir_all(&skin).unwrap();
    fs::write(skin.join("cursor.png"), b"valid").unwrap();
    let control = temp.path().join("control.osk");
    package_skin_osk(&skin, &control).expect("Valid control skin must package");
    fs::write(skin.join("..\\escape.png"), b"unsafe").unwrap();
    assert!(package_skin_osk(&skin, &dest).is_err());
    assert!(!dest.exists(), "Rejected skin must not leave an archive");
}
