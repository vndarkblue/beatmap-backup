use crate::models::backup::ClientSourceType;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Classification of skin compatibility between osu! clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SkinClassification {
    /// Contains skin.ini, no skin.json (Fully compatible with Stable and Lazer).
    Universal,
    /// Contains skin.ini AND skin.json (Stable legacy fallback + Lazer custom layout).
    PartialStable,
    /// Contains skin.json only (Lazer exclusive, incompatible with Stable).
    LazerOnly,
}

/// Discovered user skin metadata across Stable and Lazer clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SkinRecord {
    pub id: String,               // Folder name (Stable) or UUID string (Lazer)
    pub name: String,             // Display name from skin.ini or Realm
    pub creator: String,          // Author from skin.ini or Realm
    pub source: ClientSourceType, // Stable or Lazer
    pub classification: SkinClassification,
    pub file_count: usize,
    pub total_bytes: u64,
    pub folder_or_hash_path: String, // Absolute directory or Lazer storage reference
    pub is_protected: bool,          // Lazer default skin flag (built-in)
    pub delete_pending: bool,
    #[serde(default)]
    pub normalized_name: String,
    #[serde(default)]
    pub content_fingerprint: Option<String>,
}
