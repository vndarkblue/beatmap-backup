use bb_core::models::download::{DownloadProgressPayload, QueueCompletedSummaryDto, QueueItem};
use bb_core::models::restore::InspectProgressPayload;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

/// Progress payload emitted during database or local folder synchronization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgressPayload {
    pub stage: String,
    pub current: usize,
    pub total: usize,
    pub message: String,
}

/// Progress payload emitted during .osz or .bbak export operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgressPayload {
    pub current: usize,
    pub total: usize,
    pub current_filename: String,
}

/// Payload emitted when an osu://dl/<id> protocol link or external direct request arrives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OsuDirectDownloadPayload {
    pub beatmapset_id: i64,
    pub no_video: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct DownloadProgressEvent(pub DownloadProgressPayload);

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct DownloadStatusEvent(pub QueueItem);

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct DownloadQueueCompletedEvent(pub QueueCompletedSummaryDto);

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct SyncProgressEvent(pub SyncProgressPayload);

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct ExportProgressEvent(pub ExportProgressPayload);

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct OsuDirectDownloadEvent(pub OsuDirectDownloadPayload);

/// Progress payload emitted during multi-object backup creation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MultiBackupProgressPayload {
    pub stage: String,
    pub current: usize,
    pub total: usize,
    pub item_name: String,
    pub bytes_written: u64,
}

/// Progress payload emitted during restore operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreProgressPayload {
    pub step: u8,
    pub stage: String,
    pub current: usize,
    pub total: usize,
    pub item_name: String,
    pub message: String,
}

/// Payload emitted during replay resolution queries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReplayResolutionPayload {
    pub current: usize,
    pub total: usize,
    pub md5: String,
    pub resolved: bool,
    pub set_id: Option<i64>,
    pub status_message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct MultiBackupProgressEvent(pub MultiBackupProgressPayload);

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct RestoreProgressEvent(pub RestoreProgressPayload);

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct ReplayResolutionProgressEvent(pub ReplayResolutionPayload);

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct InspectProgressEvent(pub InspectProgressPayload);
