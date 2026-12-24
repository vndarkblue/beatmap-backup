use serde::{Deserialize, Serialize};
use specta::Type;

/// Machine-readable error codes mapped across IPC for localization in the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    OsuProcessRunning,
    PathTraversalAttempt,
    InvalidPath,
    InvalidUrl,
    ShellExecutionBlocked,
    FileNotFound,
    FileAlreadyExists,
    IoError,
    ZipInvalidSignature,
    ZipTruncated,
    ZipCorrupted,
    ZipEmpty,
    RateLimited,
    MirrorNotFound,
    MirrorAuthFailed,
    MirrorNetworkError,
    FakeHtmlResponse,
    DatabaseError,
    DatabaseLocked,
    BinaryParseError,
    UnsupportedVersion,
    UnexpectedEof,
    InvalidMetadata,
    KeyringError,
    Cancelled,
    InternalError,
    ScoresDbCorrupted,
    ReplayCorrupted,
    SkinNotFound,
    LazerImportFailed,
}

/// Strongly-typed error payload transmitted over Tauri IPC bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IpcError {
    pub code: ErrorCode,
    pub message: String,
    pub details: Option<String>,
}

impl IpcError {
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }

    #[must_use]
    pub fn with_details(
        code: ErrorCode,
        message: impl Into<String>,
        details: impl Into<String>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            details: Some(details.into()),
        }
    }
}

impl std::fmt::Display for IpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(details) = &self.details {
            write!(f, "[{:?}] {}: {}", self.code, self.message, details)
        } else {
            write!(f, "[{:?}] {}", self.code, self.message)
        }
    }
}

impl std::error::Error for IpcError {}

/// General error enum for bb-core operations.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Invalid data: {0}")]
    InvalidData(String),
}
