use crate::error::PathGuardError;
use std::path::{Component, Path, PathBuf};
use url::Url;

/// Blocked executable and script extensions forbidden from being opened via OS shell.
const BLOCKED_EXTENSIONS: &[&str] = &[
    "exe", "bat", "cmd", "ps1", "vbs", "js", "wsf", "msi", "scr", "com", "pif", "hta", "reg",
    "cpl", "lnk",
];

/// Windows reserved device names that cannot be used as filenames or stem names.
const RESERVED_DEVICE_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Trusted domain suffixes for external HTTPS URLs.
const ALLOWED_URL_DOMAINS: &[&str] = &[
    "osu.ppy.sh",
    "ppy.sh",
    "github.com",
    "beatconnect.io",
    "catboy.best",
    "nerinyan.moe",
    "osu.direct",
    "nekoha.moe",
];

/// Safely joins an untrusted relative path segment onto a trusted base directory.
///
/// Defends against:
/// - Directory traversal (`..`)
/// - Absolute paths / Root components
/// - Windows drive letters (`C:`) and UNC prefixes (`\\`)
/// - Null byte injection (`\0`)
/// - Canonical path breakout
///
/// # Errors
/// Returns `PathGuardError` if untrusted input attempts to escape `base_dir`.
pub fn resolve_safe_child_path(
    base_dir: &Path,
    untrusted_rel: &str,
) -> Result<PathBuf, PathGuardError> {
    if untrusted_rel.trim().is_empty() {
        return Err(PathGuardError::EmptyPath);
    }

    if untrusted_rel.contains('\0') {
        return Err(PathGuardError::NullByte);
    }

    if untrusted_rel.contains(':') {
        return Err(PathGuardError::DriveLetterNotAllowed);
    }

    if untrusted_rel.starts_with(r"\\") || untrusted_rel.starts_with("//") {
        return Err(PathGuardError::UncPathNotAllowed);
    }

    let normalized = untrusted_rel.replace('\\', "/");
    let rel_path = Path::new(&normalized);

    let mut safe_child = PathBuf::new();
    for comp in rel_path.components() {
        match comp {
            Component::Normal(seg) => {
                let seg_str = seg.to_string_lossy();
                let seg_trimmed = seg_str.trim();
                if seg_trimmed == "." || seg_trimmed.is_empty() {
                    continue;
                }
                if seg_trimmed == ".." {
                    return Err(PathGuardError::PathTraversalAttempt);
                }
                safe_child.push(seg);
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PathGuardError::PathTraversalAttempt);
            }
            Component::CurDir => {}
        }
    }

    if safe_child.as_os_str().is_empty() {
        return Err(PathGuardError::EmptyPath);
    }

    let target_path = base_dir.join(&safe_child);

    // If both base_dir and target_path exist on disk, perform canonical verification
    if base_dir.exists() && target_path.exists() {
        let base_canonical = dunce::canonicalize(base_dir).map_err(|source| {
            PathGuardError::CanonicalizationFailed {
                path: base_dir.to_path_buf(),
                source,
            }
        })?;
        let target_canonical = dunce::canonicalize(&target_path).map_err(|source| {
            PathGuardError::CanonicalizationFailed {
                path: target_path.clone(),
                source,
            }
        })?;

        if !target_canonical.starts_with(&base_canonical) {
            return Err(PathGuardError::PathTraversalAttempt);
        }
    }

    Ok(target_path)
}

/// Maximum UTF-8 byte length for sanitized archive filenames.
/// Kept well below Linux `ext4`'s 255-byte component limit to leave headroom for
/// collision suffixes (` (N)`) and atomic temporary suffixes (`.<pid><ts>.tmp`).
const MAX_ARCHIVE_FILENAME_BYTES: usize = 180;

/// Truncates `s` to the largest valid UTF-8 boundary whose byte length is `<= max_bytes`.
fn truncate_utf8_to_max_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = 0;
    for (idx, ch) in s.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    &s[..end]
}

/// Sanitizes a beatmap archive filename (`.osz` or `.bbak`) for safe filesystem storage.
///
/// Ensures compliance with Windows, Linux, and macOS file naming limits:
/// - Strips control characters
/// - Replaces invalid characters `<>:"/\|?*` with `_`
/// - Collapses repeated whitespace
/// - Trims trailing dots and whitespace
/// - Preserves extension when the stem is empty (e.g. `".osz"` → `"unnamed.osz"`)
/// - Guards against Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`)
/// - Restricts length to at most 180 UTF-8 bytes without splitting multi-byte characters
#[must_use]
pub fn sanitize_archive_filename(raw_name: &str) -> String {
    let mut cleaned = String::with_capacity(raw_name.len());
    let mut last_was_space = false;

    for ch in raw_name.chars() {
        if ch.is_control() {
            continue;
        }
        match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => {
                cleaned.push('_');
                last_was_space = false;
            }
            ' ' | '\t' | '\r' | '\n' => {
                if !last_was_space {
                    cleaned.push(' ');
                    last_was_space = true;
                }
            }
            _ => {
                cleaned.push(ch);
                last_was_space = false;
            }
        }
    }

    let right_trimmed = cleaned.trim_end_matches([' ', '.']);
    let pre_trimmed = right_trimmed.trim_start_matches(' ');

    let mut result = if let Some(dot_idx) = pre_trimmed.rfind('.') {
        let raw_stem = &pre_trimmed[..dot_idx];
        let raw_ext = &pre_trimmed[dot_idx + 1..];
        if raw_stem.trim_matches([' ', '.', '_']).is_empty()
            && !raw_ext.is_empty()
            && raw_ext.len() <= 10
            && raw_ext.chars().all(|c| c.is_ascii_alphanumeric())
        {
            format!("unnamed.{raw_ext}")
        } else {
            let trimmed = pre_trimmed.trim_matches([' ', '.']);
            if trimmed.trim_matches('_').is_empty() {
                "unnamed".to_string()
            } else {
                trimmed.to_string()
            }
        }
    } else {
        let trimmed = pre_trimmed.trim_matches([' ', '.']);
        if trimmed.trim_matches('_').is_empty() {
            "unnamed".to_string()
        } else {
            trimmed.to_string()
        }
    };

    // Check Windows reserved device names
    let stem = result.split('.').next().unwrap_or(&result).trim();
    let upper_stem = stem.to_ascii_uppercase();

    for &reserved in RESERVED_DEVICE_NAMES {
        if upper_stem == reserved {
            result = format!("_{result}");
            break;
        }
    }

    // Truncate safely on a UTF-8 char boundary while keeping the file extension
    if result.len() > MAX_ARCHIVE_FILENAME_BYTES {
        if let Some(dot_idx) = result.rfind('.') {
            if dot_idx > 0 && (result.len() - dot_idx) <= 16 {
                let ext = &result[dot_idx..];
                let max_stem_len = MAX_ARCHIVE_FILENAME_BYTES.saturating_sub(ext.len());
                let truncated_stem = truncate_utf8_to_max_bytes(&result[..dot_idx], max_stem_len)
                    .trim_end_matches([' ', '.']);
                let stem_final = if truncated_stem.is_empty() {
                    "unnamed"
                } else {
                    truncated_stem
                };
                result = format!("{stem_final}{ext}");
            } else {
                let truncated = truncate_utf8_to_max_bytes(&result, MAX_ARCHIVE_FILENAME_BYTES)
                    .trim_end_matches([' ', '.']);
                result = if truncated.is_empty() {
                    "unnamed".to_string()
                } else {
                    truncated.to_string()
                };
            }
        } else {
            let truncated = truncate_utf8_to_max_bytes(&result, MAX_ARCHIVE_FILENAME_BYTES)
                .trim_end_matches([' ', '.']);
            result = if truncated.is_empty() {
                "unnamed".to_string()
            } else {
                truncated.to_string()
            };
        }
    }

    result
}

/// Guards against executing or opening hazardous file types via OS shell.
///
/// # Errors
/// Returns `PathGuardError` if target does not exist or has an executable extension.
pub fn guard_shell_open_path(path: &Path) -> Result<(), PathGuardError> {
    if !path.exists() {
        return Err(PathGuardError::TargetNotFound {
            path: path.to_string_lossy().to_string(),
        });
    }

    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let ext_lower = ext.to_ascii_lowercase();
        if BLOCKED_EXTENSIONS.contains(&ext_lower.as_str()) {
            return Err(PathGuardError::BlockedExecutableExtension { ext: ext_lower });
        }
    }

    Ok(())
}

/// Validates that an external URL is HTTPS and belongs to an authorized trusted domain,
/// or is a recognized `osu://` protocol URI.
///
/// # Errors
/// Returns `PathGuardError` if scheme is unsupported or hostname is not in the allowlist.
pub fn guard_external_url(raw_url: &str) -> Result<Url, PathGuardError> {
    let parsed = Url::parse(raw_url)?;

    match parsed.scheme() {
        "osu" => Ok(parsed),
        "https" => {
            let host = parsed
                .host_str()
                .ok_or_else(|| PathGuardError::UntrustedUrlHost {
                    host: "empty".to_string(),
                })?;
            let host_lower = host.to_ascii_lowercase();

            let is_allowed = ALLOWED_URL_DOMAINS
                .iter()
                .any(|&domain| host_lower == domain || host_lower.ends_with(&format!(".{domain}")));

            if is_allowed {
                Ok(parsed)
            } else {
                Err(PathGuardError::UntrustedUrlHost {
                    host: host.to_string(),
                })
            }
        }
        scheme => Err(PathGuardError::InvalidUrlScheme {
            scheme: scheme.to_string(),
        }),
    }
}

fn is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

fn verify_contained_on_disk(
    candidate: &Path,
    base_canonical: Option<&Path>,
) -> Result<(), PathGuardError> {
    let Ok(sym_meta) = std::fs::symlink_metadata(candidate) else {
        return Ok(());
    };
    let is_link = is_symlink_or_reparse(&sym_meta);
    let cand_canonical = match dunce::canonicalize(candidate) {
        Ok(p) => p,
        Err(source) => {
            if is_link {
                return Err(PathGuardError::PathTraversalAttempt);
            }
            return Err(PathGuardError::CanonicalizationFailed {
                path: candidate.to_path_buf(),
                source,
            });
        }
    };
    if let Some(base_can) = base_canonical {
        if !cand_canonical.starts_with(base_can) {
            return Err(PathGuardError::PathTraversalAttempt);
        }
    }
    Ok(())
}

/// Resolves one or more relative path segments case-insensitively inside `base_dir`
/// for Linux `ext4` / Wine compatibility (`FR-06`), while still rejecting path traversal,
/// drive letters, UNC prefixes, null bytes, and canonical escapes (including symlinks/junctions).
///
/// # Errors
/// Returns `PathGuardError` if input violates path safety invariants.
pub fn resolve_case_insensitive_child(
    base_dir: &Path,
    untrusted_child: &str,
) -> Result<PathBuf, PathGuardError> {
    if untrusted_child.trim().is_empty() {
        return Err(PathGuardError::EmptyPath);
    }
    if untrusted_child.contains('\0') {
        return Err(PathGuardError::NullByte);
    }
    if untrusted_child.contains(':') {
        return Err(PathGuardError::DriveLetterNotAllowed);
    }
    if untrusted_child.starts_with(r"\\") || untrusted_child.starts_with("//") {
        return Err(PathGuardError::UncPathNotAllowed);
    }

    let normalized = untrusted_child.replace('\\', "/");
    let rel_path = Path::new(&normalized);
    let mut segments: Vec<std::ffi::OsString> = Vec::new();
    for comp in rel_path.components() {
        match comp {
            Component::Normal(seg) => {
                let seg_str = seg.to_string_lossy();
                let seg_trimmed = seg_str.trim();
                if seg_trimmed == "." || seg_trimmed.is_empty() {
                    continue;
                }
                if seg_trimmed == ".." {
                    return Err(PathGuardError::PathTraversalAttempt);
                }
                segments.push(seg.to_os_string());
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PathGuardError::PathTraversalAttempt);
            }
            Component::CurDir => {}
        }
    }

    if segments.is_empty() {
        return Err(PathGuardError::EmptyPath);
    }

    let base_canonical = if base_dir.exists() {
        Some(dunce::canonicalize(base_dir).map_err(|source| {
            PathGuardError::CanonicalizationFailed {
                path: base_dir.to_path_buf(),
                source,
            }
        })?)
    } else {
        None
    };

    let mut current = base_dir.to_path_buf();
    for seg in segments {
        let exact = current.join(&seg);
        if std::fs::symlink_metadata(&exact).is_ok() {
            verify_contained_on_disk(&exact, base_canonical.as_deref())?;
            current = exact;
            continue;
        }

        let target_lower = seg.to_string_lossy().to_lowercase();
        let mut matched: Option<PathBuf> = None;
        if current.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&current) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    if name.to_string_lossy().to_lowercase() == target_lower {
                        matched = Some(entry.path());
                        break;
                    }
                }
            }
        }

        if let Some(found) = matched {
            verify_contained_on_disk(&found, base_canonical.as_deref())?;
            current = found;
        } else {
            current = exact;
        }
    }

    verify_contained_on_disk(&current, base_canonical.as_deref())?;
    Ok(current)
}

/// Verifies write permission in `dir_path` by creating, writing, and deleting a temporary probe file (`FR-06`).
///
/// # Errors
/// Returns `FsError` if directory does not exist, is not a directory, or cannot be written.
pub fn check_directory_writable(dir_path: &Path) -> Result<(), crate::error::FsError> {
    use std::io::Write;

    let meta = std::fs::metadata(dir_path)?;
    if !meta.is_dir() {
        return Err(crate::error::FsError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Path is not a directory",
        )));
    }

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let probe_path = dir_path.join(format!(
        ".bb_write_probe_{}_{nanos}.tmp",
        std::process::id()
    ));

    let write_res = (|| -> Result<(), crate::error::FsError> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe_path)?;
        file.write_all(b"ok")?;
        file.sync_all()?;
        Ok(())
    })();

    let remove_res = if probe_path.exists() {
        std::fs::remove_file(&probe_path)
    } else {
        Ok(())
    };

    write_res?;
    remove_res?;
    Ok(())
}

/// Sums the byte sizes of all regular files inside `dir_path` recursively, skipping unreadable entries
/// and symlinks/NTFS junctions (`FR-04`).
#[must_use]
pub fn sum_directory_files_bytes(dir_path: &Path) -> u64 {
    let Ok(root_meta) = std::fs::symlink_metadata(dir_path) else {
        return 0;
    };
    if is_symlink_or_reparse(&root_meta) || !root_meta.is_dir() {
        return 0;
    }

    let mut total = 0u64;
    let mut stack = vec![dir_path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if is_symlink_or_reparse(&meta) {
                continue;
            }
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            } else if meta.is_dir() {
                stack.push(path);
            }
        }
    }
    total
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_resolve_safe_child_path_traversal() {
        let base = Path::new(r"C:\test\folder");

        assert!(matches!(
            resolve_safe_child_path(base, "../secret.txt"),
            Err(PathGuardError::PathTraversalAttempt)
        ));
        assert!(matches!(
            resolve_safe_child_path(base, "sub/../../secret.txt"),
            Err(PathGuardError::PathTraversalAttempt)
        ));
        assert!(matches!(
            resolve_safe_child_path(base, r"C:\Windows\System32"),
            Err(PathGuardError::DriveLetterNotAllowed)
        ));
        assert!(matches!(
            resolve_safe_child_path(base, r"\\server\share"),
            Err(PathGuardError::UncPathNotAllowed)
        ));
        assert!(matches!(
            resolve_safe_child_path(base, "folder\0secret"),
            Err(PathGuardError::NullByte)
        ));
        assert!(matches!(
            resolve_safe_child_path(base, ""),
            Err(PathGuardError::EmptyPath)
        ));

        let safe = resolve_safe_child_path(base, "songs/my_song").unwrap();
        assert_eq!(safe, base.join("songs").join("my_song"));
    }

    #[test]
    fn test_resolve_safe_child_canonical_check() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let safe_file = base.join("safe.txt");
        fs::write(&safe_file, b"content").unwrap();

        let resolved = resolve_safe_child_path(base, "safe.txt").unwrap();
        assert_eq!(
            dunce::canonicalize(resolved).unwrap(),
            dunce::canonicalize(safe_file).unwrap()
        );
    }

    #[test]
    fn test_sanitize_archive_filename_windows_reserved() {
        assert_eq!(sanitize_archive_filename("CON"), "_CON");
        assert_eq!(sanitize_archive_filename("con.osz"), "_con.osz");
        assert_eq!(sanitize_archive_filename("nul.bbak"), "_nul.bbak");
        assert_eq!(sanitize_archive_filename("aux"), "_aux");
        assert_eq!(sanitize_archive_filename("COM1.txt"), "_COM1.txt");
    }

    #[test]
    fn test_sanitize_archive_filename_forbidden_chars() {
        let input = "Artist: Title <feat. Singer> [Diff / Test]? *.osz...";
        let sanitized = sanitize_archive_filename(input);
        assert_eq!(
            sanitized,
            "Artist_ Title _feat. Singer_ [Diff _ Test]_ _.osz"
        );
        assert!(!sanitized.contains(':'));
        assert!(!sanitized.contains('<'));
        assert!(!sanitized.contains('>'));
        assert!(!sanitized.contains('/'));
        assert!(!sanitized.contains('?'));
        assert!(!sanitized.contains('*'));
    }

    #[test]
    fn test_guard_shell_open_path() {
        let temp = tempfile::tempdir().unwrap();
        let exe_file = temp.path().join("malicious.exe");
        fs::write(&exe_file, b"").unwrap();

        assert!(matches!(
            guard_shell_open_path(&exe_file),
            Err(PathGuardError::BlockedExecutableExtension { .. })
        ));

        let bat_file = temp.path().join("script.bat");
        fs::write(&bat_file, b"").unwrap();
        assert!(matches!(
            guard_shell_open_path(&bat_file),
            Err(PathGuardError::BlockedExecutableExtension { .. })
        ));

        let text_file = temp.path().join("safe.txt");
        fs::write(&text_file, b"").unwrap();
        assert!(guard_shell_open_path(&text_file).is_ok());

        let non_existent = temp.path().join("missing.txt");
        assert!(matches!(
            guard_shell_open_path(&non_existent),
            Err(PathGuardError::TargetNotFound { .. })
        ));
    }

    #[test]
    fn test_guard_external_url() {
        assert!(guard_external_url("https://osu.ppy.sh/beatmapsets/123").is_ok());
        assert!(guard_external_url("https://api.nerinyan.moe/d/123").is_ok());
        assert!(guard_external_url("https://catboy.best/d/123").is_ok());
        assert!(guard_external_url("osu://s/123").is_ok());

        assert!(matches!(
            guard_external_url("http://osu.ppy.sh"),
            Err(PathGuardError::InvalidUrlScheme { .. })
        ));
        assert!(matches!(
            guard_external_url("https://malicious-site.com"),
            Err(PathGuardError::UntrustedUrlHost { .. })
        ));
        assert!(matches!(
            guard_external_url("javascript:alert(1)"),
            Err(PathGuardError::InvalidUrlScheme { .. })
        ));
    }
}
