use serde::{Deserialize, Serialize};
use specta::Type;

/// Distribution format of the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum AppDistributionType {
    WinInstaller,
    WinPortable,
    LinuxAppimage,
    LinuxOther,
}

/// Basic runtime application information and directory paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppInfoDto {
    pub version: String,
    pub is_portable: bool,
    pub distribution_type: AppDistributionType,
    pub data_dir: String,
    pub logs_dir: String,
    pub temp_dir: String,
}

/// Diagnostic result of searching for osu!stable and osu!lazer installations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DetectedOsuPathsDto {
    pub stable_dir: Option<String>,
    pub lazer_dir: Option<String>,
}

/// Diagnostic result of an osu! process check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProcessCheckResultDto {
    pub running: bool,
    pub process_name: Option<String>,
    pub process_id: Option<u32>,
    pub executable_path: Option<String>,
}

/// Target to reveal, explore, or open in OS shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ShellOpenTarget {
    Folder(String),
    Item(String),
    Url(String),
}

/// Request payload to safely open a folder, file, or URL in the default OS shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShellOpenRequest {
    pub target: ShellOpenTarget,
}

/// Error report forwarded from the Vue renderer process to the Rust file logger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RendererErrorPayload {
    pub message: String,
    pub stack: Option<String>,
    pub component: Option<String>,
}

/// Target installation or folder type for path validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum PathValidationTarget {
    Stable,
    Lazer,
    Download,
}

/// Result of validating an osu! installation or download path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PathValidationResultDto {
    pub valid: bool,
    pub error: Option<String>,
}

/// Result of checking GitHub Releases for application updates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResultDto {
    pub update_available: bool,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_url: Option<String>,
    pub release_notes: Option<String>,
    pub published_at: Option<String>,
}
