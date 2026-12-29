//! Spec `002-backup-beatmaps-and-estimate` — Locked Test Suite (Group B: `TC-05` → `TC-07`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_core::models::backup::{
    derive_local_beatmapset_db_id, normalize_manifest_set_id, ClientSourceType, LocalSetNamespace,
};
use bb_core::status::BeatmapStatus;
use bb_osu_db::lazer_export::{
    export_lazer_beatmapset_osz_to_path, format_beatmapset_osz_filename,
    sum_lazer_named_files_bytes,
};
use bb_osu_db::lazer_realm::{LazerBeatmapSet, LazerNamedFile};
use bb_osu_db::OsuDbError;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::Path;

const JS_MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991; // 2^53 - 1

fn write_sharded_lazer_file(storage_root: &Path, hash: &str, bytes: &[u8]) {
    let h = hash.to_ascii_lowercase();
    let dir = storage_root.join("files").join(&h[0..1]).join(&h[0..2]);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(&h), bytes).unwrap();
}

fn make_lazer_set(uuid: &str, online_id: i32, files: Vec<LazerNamedFile>) -> LazerBeatmapSet {
    LazerBeatmapSet {
        id: uuid.to_string(),
        online_id,
        date_added: String::new(),
        date_submitted: None,
        date_ranked: None,
        status: 0,
        canonical_status: BeatmapStatus::Unranked,
        status_label: "Pending",
        delete_pending: false,
        hash: String::new(),
        protected: false,
        files,
        beatmaps: Vec::new(),
    }
}

// TC-05 (`FR-01`, `BUG-05`): `derive_local_beatmapset_db_id` generates deterministic, collision-free
// 48-bit negative IDs (`<= -2`, safe in JS `Number.MAX_SAFE_INTEGER`); `normalize_manifest_set_id`
// maps all `<= 0` IDs to `0` while preserving positive online IDs.
#[test]
fn tc05_local_beatmapset_db_id_is_deterministic_unique_js_safe_and_normalizes_to_zero() {
    let stable_a1 = derive_local_beatmapset_db_id(LocalSetNamespace::StableFolder, "local Song A");
    let stable_a2 =
        derive_local_beatmapset_db_id(LocalSetNamespace::StableFolder, "  LOCAL song a  ");
    assert_eq!(
        stable_a1, stable_a2,
        "Must be deterministic and case/trim-insensitive"
    );
    assert_eq!(
        stable_a1, -76_929_662_231_615_i64,
        "FNV-1a 48-bit golden vector mismatch for 'stable:local song a'"
    );

    let stable_b = derive_local_beatmapset_db_id(LocalSetNamespace::StableFolder, "local Song B");
    let lazer_golden = derive_local_beatmapset_db_id(
        LocalSetNamespace::LazerUuid,
        "8896eaf0-245d-46dc-9636-5cbc8124d453",
    );
    assert_eq!(
        lazer_golden, -22_790_159_649_078_i64,
        "FNV-1a 48-bit golden vector mismatch for 'lazer:8896eaf0-245d-46dc-9636-5cbc8124d453'"
    );
    let lazer_a = derive_local_beatmapset_db_id(
        LocalSetNamespace::LazerUuid,
        "11111111-2222-3333-4444-555555555555",
    );
    let lazer_a_upper = derive_local_beatmapset_db_id(
        LocalSetNamespace::LazerUuid,
        "11111111-2222-3333-4444-555555555555"
            .to_ascii_uppercase()
            .as_str(),
    );
    let lazer_same_key_as_stable =
        derive_local_beatmapset_db_id(LocalSetNamespace::LazerUuid, "local Song A");

    assert_eq!(lazer_a, lazer_a_upper);

    let all_ids = [stable_a1, stable_b, lazer_a, lazer_same_key_as_stable];
    let unique: HashSet<i64> = all_ids.into_iter().collect();
    assert_eq!(unique.len(), 4, "Distinct keys/namespaces must not collide");

    for id in all_ids {
        assert!(id <= -2, "Local DB ID {id} must be <= -2");
        assert!(
            id >= -JS_MAX_SAFE_INTEGER,
            "Local DB ID {id} must stay within JS -Number.MAX_SAFE_INTEGER"
        );
        assert_eq!(normalize_manifest_set_id(id), 0);
    }

    assert_eq!(normalize_manifest_set_id(-1), 0);
    assert_eq!(normalize_manifest_set_id(0), 0);
    assert_eq!(normalize_manifest_set_id(123_456), 123_456);
    assert_eq!(normalize_manifest_set_id(2_147_483_647), 2_147_483_647);
}

// TC-06 (`FR-01`, Q3): `format_beatmapset_osz_filename` follows per-client naming rules
// (Lazer local `{uuid_prefix8}`, Stable local `local`, Online `{id}`), UTF-8 safe & <= 180 bytes.
#[test]
fn tc06_format_beatmapset_osz_filename_follows_client_conventions() {
    let lazer_local = format_beatmapset_osz_filename(
        ClientSourceType::Lazer,
        -123_456_789_i64,
        Some("8896eaf0-245d-46dc-9636-5cbc8124d453"),
        "ClariS",
        "Connect",
    );
    assert_eq!(lazer_local, "8896eaf0 ClariS - Connect.osz");

    let stable_local = format_beatmapset_osz_filename(
        ClientSourceType::Stable,
        -999_999_i64,
        None,
        "Camellia",
        "Exit This Earth's Atomosphere",
    );
    assert_eq!(
        stable_local,
        "local Camellia - Exit This Earth's Atomosphere.osz"
    );

    let online_set = format_beatmapset_osz_filename(
        ClientSourceType::Stable,
        1_042_191,
        None,
        "Artists",
        "Title: With/Illegal*Chars?",
    );
    assert_eq!(
        online_set,
        "1042191 Artists - Title_ With_Illegal_Chars_.osz"
    );

    // Multi-byte UTF-8 UUID prefix and very long Unicode title must never panic and stay <= 180 bytes
    let unicode_long = "あ".repeat(120);
    let safe_unicode = format_beatmapset_osz_filename(
        ClientSourceType::Lazer,
        -42,
        Some("日本語テスト識別子UUID"),
        "東方",
        &unicode_long,
    );
    assert!(Path::new(&safe_unicode)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("osz")));
    assert!(
        safe_unicode.len() <= 180,
        "Sanitized filename must be <= 180 UTF-8 bytes, got {}",
        safe_unicode.len()
    );
    assert!(safe_unicode.starts_with("日本語テスト識別 "));
}

// TC-07 (`FR-01`, `FR-04`, `BUG-05`): `sum_lazer_named_files_bytes` and
// `export_lazer_beatmapset_osz_to_path` honor `storage.ini` redirection; when 0 files exist
// on disk, export returns `Err(OsuDbError::EmptyArchive { .. })` and creates NO empty 22-byte `.osz`.
#[allow(clippy::too_many_lines)]
#[test]
fn tc07_lazer_export_resolves_storage_ini_sums_bytes_and_rejects_empty_archive() {
    let temp = tempfile::tempdir().unwrap();
    let lazer_config = temp.path().join("lazer_config");
    let external_storage = temp.path().join("external_lazer_storage");
    let out_dir = temp.path().join("out");
    fs::create_dir_all(&lazer_config).unwrap();
    fs::create_dir_all(&external_storage).unwrap();
    fs::create_dir_all(&out_dir).unwrap();

    fs::write(
        lazer_config.join("storage.ini"),
        format!(
            "\u{feff}[Storage]\nFullPath = \"{}\"\n",
            external_storage.display()
        ),
    )
    .unwrap();

    let hash_osu = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
    let hash_mp3 = "1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef";
    let osu_bytes = b"osu file format v14\n[Metadata]\nTitle:Redirected\n";
    let mp3_bytes = vec![0x55_u8; 2048];
    write_sharded_lazer_file(&external_storage, hash_osu, osu_bytes);
    write_sharded_lazer_file(&external_storage, hash_mp3, &mp3_bytes);

    let files_ok = vec![
        LazerNamedFile {
            filename: "map.osu".to_string(),
            file_hash: hash_osu.to_string(),
        },
        LazerNamedFile {
            filename: "audio.mp3".to_string(),
            file_hash: hash_mp3.to_string(),
        },
    ];

    let expected_bytes = (osu_bytes.len() + mp3_bytes.len()) as u64;
    assert_eq!(
        sum_lazer_named_files_bytes(&lazer_config, &files_ok),
        expected_bytes
    );

    let valid_set = make_lazer_set("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee", -1, files_ok);
    let ok_path = out_dir.join("valid.osz");
    let written = export_lazer_beatmapset_osz_to_path(&lazer_config, &valid_set, &ok_path).unwrap();
    assert_eq!(written, ok_path);
    assert!(ok_path.is_file());
    {
        let reader = fs::File::open(&ok_path).unwrap();
        let mut archive = zip::ZipArchive::new(reader).unwrap();
        assert_eq!(archive.len(), 2);

        let mut got_osu = Vec::new();
        archive
            .by_name("map.osu")
            .unwrap()
            .read_to_end(&mut got_osu)
            .unwrap();
        assert_eq!(got_osu, osu_bytes);

        let mut got_mp3 = Vec::new();
        archive
            .by_name("audio.mp3")
            .unwrap()
            .read_to_end(&mut got_mp3)
            .unwrap();
        assert_eq!(got_mp3, mp3_bytes);
    }

    // Partial missing asset (2 of 3 hashes exist) -> MissingSourceAsset error & no partial `.osz` created
    let partial_set = make_lazer_set(
        "11111111-2222-3333-4444-555555555555",
        -1,
        vec![
            LazerNamedFile {
                filename: "map.osu".to_string(),
                file_hash: hash_osu.to_string(),
            },
            LazerNamedFile {
                filename: "missing_bg.jpg".to_string(),
                file_hash: "0000000000000000000000000000000000000000000000000000000000000000"
                    .to_string(),
            },
            LazerNamedFile {
                filename: "audio.mp3".to_string(),
                file_hash: hash_mp3.to_string(),
            },
        ],
    );
    assert_eq!(
        sum_lazer_named_files_bytes(&lazer_config, &partial_set.files),
        expected_bytes
    );
    let partial_path = out_dir.join("partial_valid.osz");
    let partial_err =
        export_lazer_beatmapset_osz_to_path(&lazer_config, &partial_set, &partial_path)
            .unwrap_err();
    assert!(
        matches!(partial_err, OsuDbError::MissingSourceAsset { .. }),
        "Expected MissingSourceAsset error for missing blob, got: {partial_err:?}"
    );
    assert!(
        !partial_path.exists(),
        "Must NOT create a partial .osz archive when a blob is missing"
    );

    // All blobs missing -> MissingSourceAsset error & zero `.osz` created
    let missing_set = make_lazer_set(
        "99999999-8888-7777-6666-555555555555",
        -1,
        vec![LazerNamedFile {
            filename: "ghost.osu".to_string(),
            file_hash: "deadbeef00000000000000000000000000000000000000000000000000000000"
                .to_string(),
        }],
    );
    assert_eq!(
        sum_lazer_named_files_bytes(&lazer_config, &missing_set.files),
        0
    );

    let missing_target = out_dir.join("missing_should_not_exist.osz");
    let err = export_lazer_beatmapset_osz_to_path(&lazer_config, &missing_set, &missing_target)
        .unwrap_err();
    assert!(
        matches!(err, OsuDbError::MissingSourceAsset { .. }),
        "Expected MissingSourceAsset error, got: {err:?}"
    );
    assert!(
        !missing_target.exists(),
        "Must NOT write an .osz archive when source blobs are missing"
    );

    // Zero exportable entries -> EmptyArchive error & zero `.osz` created
    let empty_set = make_lazer_set("77777777-6666-5555-4444-333333333333", -1, vec![]);
    let empty_target = out_dir.join("should_not_exist.osz");
    let empty_err =
        export_lazer_beatmapset_osz_to_path(&lazer_config, &empty_set, &empty_target).unwrap_err();
    assert!(
        matches!(empty_err, OsuDbError::EmptyArchive { .. }),
        "Expected EmptyArchive error, got: {empty_err:?}"
    );
    assert!(
        !empty_target.exists(),
        "Must NOT write an empty 22-byte .osz archive when zero entries exist"
    );
}
