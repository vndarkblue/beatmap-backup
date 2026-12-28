use bb_core::error::{ErrorCode, IpcError};
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum PathGuardError {
    #[error("Path cannot be empty")]
    EmptyPath,

    #[error("Path contains forbidden null byte")]
    NullByte,

    #[error("Absolute drive letters are not allowed in relative child paths")]
    DriveLetterNotAllowed,

    #[error("UNC network paths are not allowed in relative child paths")]
    UncPathNotAllowed,

    #[error("Path traversal attempt detected: resolved path escapes base directory")]
    PathTraversalAttempt,

    #[error("Opening files with executable extension '{ext}' is forbidden for security")]
    BlockedExecutableExtension { ext: String },

    #[error("Target path does not exist: {path}")]
    TargetNotFound { path: String },

    #[error("Path target is not an allowed file or directory")]
    DisallowedFileType,

    #[error("Invalid external URL scheme '{scheme}', only 'https' or 'osu' allowed")]
    InvalidUrlScheme { scheme: String },

    #[error("Untrusted external URL host: {host}")]
    UntrustedUrlHost { host: String },

    #[error("Malformed external URL: {0}")]
    UrlParseError(#[from] url::ParseError),

    #[error("Failed to canonicalize path {path}: {source}")]
    CanonicalizationFailed {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl From<PathGuardError> for IpcError {
    fn from(err: PathGuardError) -> Self {
        match err {
            PathGuardError::PathTraversalAttempt => {
                Self::new(ErrorCode::PathTraversalAttempt, err.to_string())
            }
            PathGuardError::BlockedExecutableExtension { .. } => {
                Self::new(ErrorCode::ShellExecutionBlocked, err.to_string())
            }
            PathGuardError::TargetNotFound { .. } => {
                Self::new(ErrorCode::FileNotFound, err.to_string())
            }
            PathGuardError::InvalidUrlScheme { .. }
            | PathGuardError::UntrustedUrlHost { .. }
            | PathGuardError::UrlParseError(_) => Self::new(ErrorCode::InvalidUrl, err.to_string()),
            _ => Self::new(ErrorCode::InvalidPath, err.to_string()),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Path security error: {0}")]
    PathGuard(#[from] PathGuardError),

    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("ZIP archive is 0 bytes (empty)")]
    ZipEmpty,

    #[error("Invalid ZIP signature: missing PK header")]
    ZipInvalidSignature,

    #[error("Truncated ZIP archive: missing End of Central Directory (EOCD) signature")]
    ZipTruncated,

    #[error("Corrupt ZIP archive: {reason}")]
    ZipCorrupted { reason: String },

    #[error("Failed to check running processes: {0}")]
    ProcessCheckFailed(String),

    #[error(
        "osu! is currently running ({process_name}); close osu! before performing this operation"
    )]
    OsuProcessRunning { process_name: String },

    #[error("Invalid osu! executable: {0}")]
    InvalidExecutable(String),

    #[error("Lazer import failed: {0}")]
    LazerImportFailed(String),

    #[error("Archive has no exportable files: {context}")]
    EmptyArchive { context: String },

    #[error("Symlink or reparse point rejected: {0}")]
    SymlinkRejected(std::path::PathBuf),

    #[error("Unreadable source asset at {path}: {reason}")]
    UnreadableSourceAsset {
        path: std::path::PathBuf,
        reason: String,
    },

    #[error("Destination I/O error at {path}: {source}")]
    DestinationIo {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl From<FsError> for IpcError {
    fn from(err: FsError) -> Self {
        match err {
            FsError::PathGuard(pg) => pg.into(),
            FsError::OsuProcessRunning { process_name } => Self::with_details(
                ErrorCode::OsuProcessRunning,
                "osu! is currently running",
                format!("Process: {process_name}"),
            ),
            FsError::InvalidExecutable(msg) => Self::new(ErrorCode::ShellExecutionBlocked, msg),
            FsError::LazerImportFailed(msg) => Self::new(ErrorCode::LazerImportFailed, msg),
            FsError::ZipEmpty | FsError::EmptyArchive { .. } => {
                Self::new(ErrorCode::ZipEmpty, err.to_string())
            }
            FsError::ZipInvalidSignature => {
                Self::new(ErrorCode::ZipInvalidSignature, err.to_string())
            }
            FsError::ZipTruncated => Self::new(ErrorCode::ZipTruncated, err.to_string()),
            FsError::ZipCorrupted { .. } | FsError::Zip(_) => {
                Self::new(ErrorCode::ZipCorrupted, err.to_string())
            }
            FsError::Io(ref io_err) if io_err.kind() == std::io::ErrorKind::NotFound => {
                Self::new(ErrorCode::FileNotFound, err.to_string())
            }
            FsError::Io(_)
            | FsError::UnreadableSourceAsset { .. }
            | FsError::DestinationIo { .. } => Self::new(ErrorCode::IoError, err.to_string()),
            FsError::ProcessCheckFailed(msg) => Self::new(ErrorCode::InternalError, msg),
            FsError::SymlinkRejected(_) => {
                Self::new(ErrorCode::PathTraversalAttempt, err.to_string())
            }
        }
    }
}
