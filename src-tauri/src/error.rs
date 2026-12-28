use bb_core::error::{ErrorCode, IpcError};

/// Converts domain errors into strongly typed `IpcError` instances.
pub trait IntoIpcError {
    fn into_ipc_error(self) -> IpcError;
}

impl IntoIpcError for IpcError {
    fn into_ipc_error(self) -> IpcError {
        self
    }
}

impl IntoIpcError for bb_core::CoreError {
    fn into_ipc_error(self) -> IpcError {
        IpcError::new(ErrorCode::InternalError, self.to_string())
    }
}

impl IntoIpcError for bb_fs::error::PathGuardError {
    fn into_ipc_error(self) -> IpcError {
        self.into()
    }
}

impl IntoIpcError for bb_fs::FsError {
    fn into_ipc_error(self) -> IpcError {
        self.into()
    }
}

impl IntoIpcError for bb_osu_db::OsuDbError {
    fn into_ipc_error(self) -> IpcError {
        match self {
            bb_osu_db::OsuDbError::OsuProcessRunning { process_name } => IpcError::with_details(
                ErrorCode::OsuProcessRunning,
                "osu! is currently running",
                format!("Process: {process_name}"),
            ),
            bb_osu_db::OsuDbError::UnexpectedEof => {
                IpcError::new(ErrorCode::UnexpectedEof, "Unexpected end of file")
            }
            bb_osu_db::OsuDbError::MetadataParse(reason) => {
                IpcError::new(ErrorCode::InvalidMetadata, reason)
            }
            bb_osu_db::OsuDbError::Io(e) => IpcError::new(ErrorCode::IoError, e.to_string()),
            bb_osu_db::OsuDbError::DestinationIo { path, source } => {
                IpcError::new(ErrorCode::IoError, format!("{}: {source}", path.display()))
            }
            bb_osu_db::OsuDbError::MissingSourceAsset { context } => {
                IpcError::new(ErrorCode::FileNotFound, context)
            }
            bb_osu_db::OsuDbError::Fs(fs_err) => fs_err.into(),
            other => IpcError::new(ErrorCode::BinaryParseError, other.to_string()),
        }
    }
}

impl IntoIpcError for bb_sqlite::SqliteError {
    fn into_ipc_error(self) -> IpcError {
        match self {
            bb_sqlite::SqliteError::Rusqlite(rusqlite::Error::SqliteFailure(err_code, _))
                if err_code.extended_code == 5 || err_code.extended_code == 261 =>
            {
                IpcError::new(
                    ErrorCode::DatabaseLocked,
                    "Database is locked by another process",
                )
            }
            bb_sqlite::SqliteError::Io(e) => IpcError::new(ErrorCode::IoError, e.to_string()),
            bb_sqlite::SqliteError::Fs(fs_err) => fs_err.into(),
            other => IpcError::new(ErrorCode::DatabaseError, other.to_string()),
        }
    }
}

impl IntoIpcError for bb_downloader::DownloadError {
    fn into_ipc_error(self) -> IpcError {
        match self {
            bb_downloader::DownloadError::RateLimited { retry_after_ms, .. } => IpcError::new(
                ErrorCode::RateLimited,
                format!("Rate limit reached. Cooldown: {retry_after_ms}ms"),
            ),
            bb_downloader::DownloadError::AuthInvalid { .. } => IpcError::new(
                ErrorCode::MirrorAuthFailed,
                "Mirror authentication expired or invalid",
            ),
            bb_downloader::DownloadError::NotFoundOnMirror { beatmapset_id, .. } => IpcError::new(
                ErrorCode::MirrorNotFound,
                format!("Beatmapset {beatmapset_id} not found on mirror"),
            ),
            bb_downloader::DownloadError::AllMirrorsExhausted { beatmapset_id } => IpcError::new(
                ErrorCode::MirrorNotFound,
                format!("Beatmapset {beatmapset_id} not found on any mirror"),
            ),
            bb_downloader::DownloadError::FakeHtmlPage { .. } => IpcError::new(
                ErrorCode::FakeHtmlResponse,
                "Mirror returned maintenance HTML instead of archive",
            ),
            bb_downloader::DownloadError::Cancelled => {
                IpcError::new(ErrorCode::Cancelled, "Download cancelled")
            }
            bb_downloader::DownloadError::Fs(fs_err) => fs_err.into(),
            bb_downloader::DownloadError::Io(io_err) => {
                IpcError::new(ErrorCode::IoError, io_err.to_string())
            }
            other => IpcError::new(ErrorCode::MirrorNetworkError, other.to_string()),
        }
    }
}

impl IntoIpcError for std::io::Error {
    fn into_ipc_error(self) -> IpcError {
        IpcError::new(ErrorCode::IoError, self.to_string())
    }
}

impl IntoIpcError for keyring::Error {
    fn into_ipc_error(self) -> IpcError {
        IpcError::new(ErrorCode::KeyringError, self.to_string())
    }
}

impl IntoIpcError for tokio::task::JoinError {
    fn into_ipc_error(self) -> IpcError {
        IpcError::new(
            ErrorCode::InternalError,
            format!("Task execution failed: {self}"),
        )
    }
}
