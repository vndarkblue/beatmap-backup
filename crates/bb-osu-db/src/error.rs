use thiserror::Error;

/// Domain error type for all binary parsing, osu! database operations, and sidecar communication.
#[derive(Debug, Error)]
pub enum OsuDbError {
    #[error("osu! process is currently active: {process_name}")]
    OsuProcessRunning { process_name: String },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Unexpected end of file while reading binary database")]
    UnexpectedEof,

    #[error("Malformed ULEB128 integer")]
    MalformedUleb128,

    #[error("Invalid string indicator byte: 0x{0:02X} (expected 0x00 or 0x0B)")]
    InvalidStringPrefix(u8),

    #[error("Invalid conditional object type tag: {0}")]
    InvalidConditionalTag(u8),

    #[error("Unsupported osu!.db version: {0} (minimum supported version is 20191105)")]
    UnsupportedVersion(i32),

    #[error("Malformed binary payload: {0}")]
    MalformedBinary(String),

    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("Filesystem error: {0}")]
    Fs(#[from] bb_fs::FsError),

    #[error("Sidecar realm reader error: {0}")]
    Sidecar(String),

    #[error("JSON serialization/deserialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Metadata parsing error: {0}")]
    MetadataParse(String),

    #[error("Zip-Slip security attempt detected for path: {0}")]
    ZipSlipAttempt(String),

    #[error("Archive has no exportable files: {context}")]
    EmptyArchive { context: String },

    #[error("Missing source asset: {context}")]
    MissingSourceAsset { context: String },

    #[error("Destination I/O error at {path}: {source}")]
    DestinationIo {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
}
