#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::case_sensitive_file_extension_comparisons
)]

use bb_fs::error::PathGuardError;
use bb_fs::path_guards::{
    guard_external_url, guard_shell_open_path, resolve_safe_child_path, sanitize_archive_filename,
};
use std::fs;

#[test]
fn test_path_traversal_attempts_are_blocked() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();

    let malicious_inputs = [
        "../secret.txt",
        r"..\secret.txt",
        "../../../../Windows/System32/cmd.exe",
        r"..\..\..\..\Windows\System32\cmd.exe",
        "sub/../../secret.txt",
        r"sub\..\..\secret.txt",
        "/etc/passwd",
        r"\Windows\win.ini",
        "C:\\Windows\\System32",
        "D:\\sensitive_data",
        "\\\\remote-smb-server\\share\\exploit.exe",
        "//remote-smb-server/share/exploit.exe",
        "subfolder/\0malicious.txt",
        "",
        "   ",
        ".",
    ];

    for input in malicious_inputs {
        let result = resolve_safe_child_path(base, input);
        assert!(
            result.is_err(),
            "Expected input '{input}' to be rejected, but got: {:?}",
            result
        );
    }
}

#[test]
fn test_path_traversal_symlink_or_canonical_escape() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();

    let safe_folder = base.join("safe_folder");
    fs::create_dir_all(&safe_folder).unwrap();

    let target_file = safe_folder.join("beatmap.osu");
    fs::write(&target_file, b"[General]").unwrap();

    let resolved = resolve_safe_child_path(base, "safe_folder/beatmap.osu").unwrap();
    assert_eq!(
        dunce::canonicalize(resolved).unwrap(),
        dunce::canonicalize(target_file).unwrap()
    );
}

#[test]
fn test_windows_reserved_names_sanitization() {
    let reserved_names = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "con",
        "prn", "aux", "nul", "com1", "lpt1",
    ];

    for name in reserved_names {
        let sanitized = sanitize_archive_filename(name);
        assert!(
            sanitized.starts_with('_'),
            "Reserved name '{name}' should be prefixed with '_', got '{sanitized}'"
        );

        let with_ext = format!("{name}.osz");
        let sanitized_ext = sanitize_archive_filename(&with_ext);
        assert!(
            sanitized_ext.starts_with('_'),
            "Reserved name with ext '{with_ext}' should be prefixed with '_', got '{sanitized_ext}'"
        );
    }
}

#[test]
fn test_archive_filename_character_replacement() {
    let inputs = [
        (
            "Artist / Title: Subtitle <Official> [Diff * 123]? | Test.osz",
            "Artist _ Title_ Subtitle _Official_ [Diff _ 123]_ _ Test.osz",
        ),
        (
            "Song with \t\n multiple   spaces   .osz",
            "Song with multiple spaces .osz",
        ),
        (
            "...leading and trailing dots...",
            "leading and trailing dots",
        ),
        ("???***", "unnamed"),
    ];

    for (raw, expected) in inputs {
        let actual = sanitize_archive_filename(raw);
        assert_eq!(actual, expected);
        assert!(!actual.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*']));
    }
}

#[test]
fn test_archive_filename_length_boundary_200_bytes() {
    let long_stem = "A".repeat(250);
    let raw = format!("{long_stem}.osz");
    let sanitized = sanitize_archive_filename(&raw);

    assert!(
        sanitized.len() <= 200,
        "Sanitized filename exceeds 200 bytes: len={}",
        sanitized.len()
    );
    assert!(
        sanitized.ends_with(".osz"),
        "Sanitized filename lost its extension: {}",
        sanitized
    );

    // Multi-byte UTF-8 test (Japanese / Vietnamese characters)
    let unicode_title = "日本語のタイトルとTiếngViệtRấtDài".repeat(15);
    let unicode_raw = format!("{unicode_title}.osz");
    let sanitized_unicode = sanitize_archive_filename(&unicode_raw);

    assert!(
        sanitized_unicode.len() <= 200,
        "Unicode filename exceeds 200 bytes: len={}",
        sanitized_unicode.len()
    );
    assert!(
        sanitized_unicode.ends_with(".osz"),
        "Unicode filename lost extension: {}",
        sanitized_unicode
    );
}

#[test]
fn test_shell_open_guards_blocked_extensions() {
    let temp = tempfile::tempdir().unwrap();
    let blocked = [
        "malicious.exe",
        "script.bat",
        "payload.cmd",
        "runner.ps1",
        "macro.vbs",
        "node_script.js",
        "script.wsf",
        "installer.msi",
        "screensaver.scr",
        "legacy.com",
        "shortcut.pif",
        "app.hta",
        "tweak.reg",
        "panel.cpl",
        "link.lnk",
    ];

    for file_name in blocked {
        let path = temp.path().join(file_name);
        fs::write(&path, b"dummy").unwrap();

        let res = guard_shell_open_path(&path);
        assert!(
            matches!(res, Err(PathGuardError::BlockedExecutableExtension { .. })),
            "Expected '{file_name}' to be blocked, got {:?}",
            res
        );
    }
}

#[test]
fn test_external_url_guard_enforcement() {
    // Valid URLs
    assert!(guard_external_url("https://osu.ppy.sh/b/4602875").is_ok());
    assert!(guard_external_url("https://ppy.sh").is_ok());
    assert!(guard_external_url("https://github.com/ppy/osu").is_ok());
    assert!(guard_external_url("https://beatconnect.io/b/2153425").is_ok());
    assert!(guard_external_url("https://catboy.best/d/2153425").is_ok());
    assert!(guard_external_url("https://api.nerinyan.moe/d/2153425").is_ok());
    assert!(guard_external_url("https://osu.direct/api/d/2153425").is_ok());
    assert!(guard_external_url("https://mirror.nekoha.moe/api/download/2153425").is_ok());
    assert!(guard_external_url("osu://b/4602875").is_ok());
    assert!(guard_external_url("osu://s/2153425").is_ok());

    // Invalid schemes
    assert!(matches!(
        guard_external_url("http://osu.ppy.sh/b/123"),
        Err(PathGuardError::InvalidUrlScheme { .. })
    ));
    assert!(matches!(
        guard_external_url("ftp://osu.ppy.sh"),
        Err(PathGuardError::InvalidUrlScheme { .. })
    ));
    assert!(matches!(
        guard_external_url("file:///C:/Windows/win.ini"),
        Err(PathGuardError::InvalidUrlScheme { .. })
    ));
    assert!(matches!(
        guard_external_url("javascript:alert(1)"),
        Err(PathGuardError::InvalidUrlScheme { .. })
    ));

    // Untrusted domains
    assert!(matches!(
        guard_external_url("https://google.com"),
        Err(PathGuardError::UntrustedUrlHost { .. })
    ));
    assert!(matches!(
        guard_external_url("https://malicious-osu-phishing.com"),
        Err(PathGuardError::UntrustedUrlHost { .. })
    ));
    assert!(matches!(
        guard_external_url("https://not-osu.ppy.sh.attacker.com"),
        Err(PathGuardError::UntrustedUrlHost { .. })
    ));
}
