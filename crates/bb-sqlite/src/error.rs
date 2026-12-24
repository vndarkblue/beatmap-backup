use thiserror::Error;

/// Error type for database initialization, schema migration, and queries in `bb-sqlite`.
#[derive(Debug, Error)]
pub enum SqliteError {
    #[error("SQLite database error: {0}")]
    Rusqlite(#[from] rusqlite::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Database migration error: {0}")]
    Migration(String),

    #[error("Invalid filter query: {0}")]
    InvalidQuery(String),

    #[error("Filesystem guard error: {0}")]
    Fs(#[from] bb_fs::FsError),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}
