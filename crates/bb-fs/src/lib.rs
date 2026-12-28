//! `bb-fs`: Operating system, filesystem guards, atomic disk writes, process detection, and ZIP integrity checks.

pub mod atomic;
pub mod auto_detect;
pub mod backup_tx;
pub mod error;
pub mod lazer_staging;
pub mod logger;
pub mod packaging;
pub mod path_guards;
pub mod portable;
pub mod process;
pub mod replays;
pub mod skins;
pub mod zip_verify;

pub use atomic::{atomic_rename_file, atomic_write_file};
pub use auto_detect::{
    auto_detect_osu_paths, detect_osu_lazer_dir, detect_osu_stable_dir,
    parse_lazer_storage_ini_content, resolve_lazer_storage_dir, resolve_linux_lazer_data_dir,
};
pub use backup_tx::{BundleAssetCategory, BundlePathAllocator, StagingBundleGuard};
pub use error::{FsError, PathGuardError};
pub use lazer_staging::{dispatch_lazer_cli_import, is_structured_bundle, stage_lazer_restore};
pub use logger::init_file_logger;
pub use packaging::{
    extract_archive_to_folder, extract_osk, extract_osz, package_beatmap_osz,
    package_folder_to_archive, package_skin_osk, PackagedSkinStats,
};
pub use path_guards::{
    check_directory_writable, guard_external_url, guard_shell_open_path,
    resolve_case_insensitive_child, resolve_safe_child_path, sanitize_archive_filename,
    sum_directory_files_bytes,
};
pub use portable::{check_is_portable, resolve_app_data_dir, AppPaths};
pub use process::{
    ensure_osu_client_not_running, ensure_osu_not_running, is_osu_process_running,
    matches_running_osu_client, ObservedProcess, ProcessCheckResult,
};
pub use replays::scan_stable_replays;
pub use skins::{
    build_lazer_skin_id, build_stable_skin_id, canonicalize_skin_ini_semantics,
    classify_skin_entries, classify_skin_files, compute_skin_content_fingerprint,
    decode_skin_ini_bytes, is_os_junk_entry, is_root_lazer_layout_json, is_root_skin_ini,
    is_root_skininfo_json, is_symlink_or_reparse_point, normalize_skin_name,
    parse_osu_cfg_skin_dirs, parse_skin_ini_metadata, parse_skininfo_json_bytes,
    resolve_authorized_stable_skin_roots, scan_stable_skins, validate_authorized_stable_skin_dir,
    SkinInfoParseOutcome,
};
pub use zip_verify::{verify_osz_integrity, verify_osz_with_expected_len, ZipIntegrityResult};
