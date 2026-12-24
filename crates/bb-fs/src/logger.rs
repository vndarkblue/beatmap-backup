use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::fmt;
use tracing_subscriber::prelude::*;
use tracing_subscriber::EnvFilter;

/// Maximum byte window read from the end of a log file when extracting diagnostic tails (64 KB).
const MAX_LOG_TAIL_BYTES: u64 = 64 * 1024;

/// Summary of log files and recent entries in the application's `logs/` directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecentLogsSummary {
    pub log_file_count: usize,
    pub total_size_bytes: u64,
    pub latest_log_file: Option<PathBuf>,
    pub recent_errors: Vec<String>,
    pub tail_lines: Vec<String>,
}

/// Initializes application logging directed to both console and a rotating file inside `logs_dir`.
///
/// Rotation: daily or file size limits, retaining up to 3 archives.
///
/// # Errors
/// Returns `std::io::Error` if logger initialization or log directory creation fails.
pub fn init_file_logger(
    logs_dir: &Path,
    app_name: &str,
    is_debug: bool,
) -> Result<tracing_appender::non_blocking::WorkerGuard, std::io::Error> {
    std::fs::create_dir_all(logs_dir)?;

    let file_appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(app_name)
        .filename_suffix("log")
        .max_log_files(3)
        .build(logs_dir)
        .map_err(std::io::Error::other)?;

    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let default_filter = if is_debug {
        "info,bb_core=debug,bb_fs=debug,bb_osu_db=debug,bb_sqlite=debug,bb_downloader=debug"
    } else {
        "info"
    };

    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter));

    let file_layer = fmt::layer()
        .with_writer(non_blocking)
        .with_ansi(false)
        .with_target(true)
        .with_thread_ids(true);

    let stdout_layer = fmt::layer().with_ansi(true).with_target(false);

    let subscriber = tracing_subscriber::registry()
        .with(env_filter)
        .with(stdout_layer)
        .with(file_layer);

    // If a global default subscriber is already set (e.g. in tests), ignore the error
    let _ = tracing::subscriber::set_global_default(subscriber);

    Ok(guard)
}

/// Reads a bounded summary of recent log files, extracting recent `WARN`/`ERROR` entries
/// and the last `max_tail_lines` lines from the most recently modified `.log` file.
#[must_use]
pub fn read_recent_logs(
    logs_dir: &Path,
    max_tail_lines: usize,
    max_error_lines: usize,
) -> RecentLogsSummary {
    let Ok(entries) = fs::read_dir(logs_dir) else {
        return RecentLogsSummary::default();
    };

    let mut log_file_count = 0usize;
    let mut total_size_bytes = 0u64;
    let mut newest_file: Option<(PathBuf, SystemTime)> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_log = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("log"));
        if !is_log {
            continue;
        }

        log_file_count += 1;
        if let Ok(meta) = entry.metadata() {
            total_size_bytes = total_size_bytes.saturating_add(meta.len());
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            match &newest_file {
                Some((_, best_mtime)) if mtime <= *best_mtime => {}
                _ => newest_file = Some((path, mtime)),
            }
        }
    }

    let Some((latest_path, _)) = newest_file else {
        return RecentLogsSummary {
            log_file_count,
            total_size_bytes,
            latest_log_file: None,
            recent_errors: Vec::new(),
            tail_lines: Vec::new(),
        };
    };

    let content = read_file_tail_lossy(&latest_path, MAX_LOG_TAIL_BYTES);
    let all_lines: Vec<&str> = content
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect();

    let recent_errors: Vec<String> = all_lines
        .iter()
        .rev()
        .filter(|line| line.contains(" ERROR ") || line.contains(" WARN "))
        .take(max_error_lines)
        .copied()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(ToOwned::to_owned)
        .collect();

    let tail_start = all_lines.len().saturating_sub(max_tail_lines);
    let tail_lines: Vec<String> = all_lines[tail_start..]
        .iter()
        .copied()
        .map(ToOwned::to_owned)
        .collect();

    RecentLogsSummary {
        log_file_count,
        total_size_bytes,
        latest_log_file: Some(latest_path),
        recent_errors,
        tail_lines,
    }
}

fn read_file_tail_lossy(path: &Path, max_bytes: u64) -> String {
    let Ok(mut file) = fs::File::open(path) else {
        return String::new();
    };
    let file_len = file.metadata().map_or(0, |m| m.len());
    let seek_offset = file_len.saturating_sub(max_bytes);
    if seek_offset > 0 && file.seek(SeekFrom::Start(seek_offset)).is_err() {
        return String::new();
    }

    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return String::new();
    }

    let text = String::from_utf8_lossy(&buf).into_owned();
    if seek_offset > 0 {
        // Skip partial first line if we seeked into the middle of the file
        if let Some(idx) = text.find('\n') {
            return text[idx + 1..].to_string();
        }
    }
    text
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_init_file_logger() {
        let temp = tempfile::tempdir().unwrap();
        let guard = init_file_logger(temp.path(), "test_app", true);
        assert!(guard.is_ok());
    }

    #[test]
    fn test_read_recent_logs_extracts_errors_and_tail() {
        let temp = tempfile::tempdir().unwrap();
        let log_path = temp.path().join("beatmap-backup.2026-11-08.log");
        let sample = "\
2026-11-08T00:00:01Z  INFO ThreadId(01) bb_core: Starting app\n\
2026-11-08T00:00:02Z  WARN ThreadId(01) bb_fs: Mirror slow response\n\
2026-11-08T00:00:03Z  INFO ThreadId(01) bb_sqlite: Database initialized\n\
2026-11-08T00:00:04Z ERROR ThreadId(02) renderer: Uncaught error in component\n\
2026-11-08T00:00:05Z  INFO ThreadId(01) bb_downloader: Queue idle\n";
        fs::write(&log_path, sample).unwrap();

        let summary = read_recent_logs(temp.path(), 3, 5);
        assert_eq!(summary.log_file_count, 1);
        assert!(summary.total_size_bytes > 0);
        assert_eq!(summary.latest_log_file.as_deref(), Some(log_path.as_path()));
        assert_eq!(summary.recent_errors.len(), 2);
        assert!(summary.recent_errors[0].contains("WARN"));
        assert!(summary.recent_errors[1].contains("ERROR"));
        assert_eq!(summary.tail_lines.len(), 3);
        assert!(summary.tail_lines[2].contains("Queue idle"));
    }

    #[test]
    fn test_read_recent_logs_empty_dir() {
        let temp = tempfile::tempdir().unwrap();
        let summary = read_recent_logs(temp.path(), 10, 10);
        assert_eq!(summary.log_file_count, 0);
        assert_eq!(summary.total_size_bytes, 0);
        assert!(summary.latest_log_file.is_none());
        assert_eq!(summary.recent_errors, Vec::<String>::new());
        assert_eq!(summary.tail_lines, Vec::<String>::new());
    }
}
