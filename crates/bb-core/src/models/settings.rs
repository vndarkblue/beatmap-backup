use crate::models::download::MirrorConfig;
use crate::models::restore::{CollectionMergeMode, SkinConflictPolicy};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Application visual theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

/// Supported application language codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum LocaleCode {
    #[default]
    En,
    Vi,
    Ja,
}

const fn default_true() -> bool {
    true
}

/// Full application settings persisted in settings.json.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub locale: LocaleCode,
    pub osu_stable_dir: Option<String>,
    pub osu_lazer_dir: Option<String>,
    pub download_directory: Option<String>,
    pub mirrors: Vec<MirrorConfig>,
    pub auto_import_to_osu: bool,
    pub no_video_default: bool,
    pub max_parallel_downloads: usize,
    #[serde(default = "default_true")]
    pub wait_for_downloads_on_pause: bool,
    #[serde(default)]
    pub remove_from_stable: bool,
    #[serde(default)]
    pub remove_from_lazer: bool,
    #[serde(default)]
    pub skin_conflict_policy: SkinConflictPolicy,
    #[serde(default = "default_true")]
    pub smart_score_merge: bool,
    #[serde(default)]
    pub collection_merge_mode: CollectionMergeMode,
    pub check_updates: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        use crate::models::download::MirrorId;
        Self {
            theme: ThemeMode::Dark,
            locale: LocaleCode::En,
            osu_stable_dir: None,
            osu_lazer_dir: None,
            download_directory: None,
            mirrors: vec![
                MirrorConfig {
                    id: MirrorId::OsuDirect,
                    enabled: true,
                    priority: 1,
                },
                MirrorConfig {
                    id: MirrorId::Nerinyan,
                    enabled: true,
                    priority: 2,
                },
                MirrorConfig {
                    id: MirrorId::Catboy,
                    enabled: true,
                    priority: 3,
                },
                MirrorConfig {
                    id: MirrorId::Nekoha,
                    enabled: true,
                    priority: 4,
                },
                MirrorConfig {
                    id: MirrorId::Beatconnect,
                    enabled: true,
                    priority: 5,
                },
                MirrorConfig {
                    id: MirrorId::Sayobot,
                    enabled: true,
                    priority: 6,
                },
            ],
            auto_import_to_osu: false,
            no_video_default: true,
            max_parallel_downloads: 3,
            wait_for_downloads_on_pause: true,
            remove_from_stable: false,
            remove_from_lazer: false,
            skin_conflict_policy: SkinConflictPolicy::Skip,
            smart_score_merge: true,
            collection_merge_mode: CollectionMergeMode::Union,
            check_updates: true,
        }
    }
}

/// Settings DTO returned across IPC to the Vue renderer (masks sensitive credentials).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PublicAppSettings {
    pub theme: ThemeMode,
    pub locale: LocaleCode,
    pub osu_stable_dir: Option<String>,
    pub osu_lazer_dir: Option<String>,
    pub download_directory: Option<String>,
    pub mirrors: Vec<MirrorConfig>,
    pub auto_import_to_osu: bool,
    pub no_video_default: bool,
    pub max_parallel_downloads: usize,
    #[serde(default = "default_true")]
    pub wait_for_downloads_on_pause: bool,
    #[serde(default)]
    pub remove_from_stable: bool,
    #[serde(default)]
    pub remove_from_lazer: bool,
    #[serde(default)]
    pub skin_conflict_policy: SkinConflictPolicy,
    #[serde(default = "default_true")]
    pub smart_score_merge: bool,
    #[serde(default)]
    pub collection_merge_mode: CollectionMergeMode,
    pub check_updates: bool,
    pub has_beatconnect_api_key: bool,
}

/// Deserializes a JSON `null` as `Some(None)` and an omitted field as `None`.
#[allow(clippy::option_option)]
fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

/// Patch struct for updating settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub theme: Option<ThemeMode>,
    pub locale: Option<LocaleCode>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    #[specta(type = Option<Option<String>>)]
    pub osu_stable_dir: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    #[specta(type = Option<Option<String>>)]
    pub osu_lazer_dir: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    #[specta(type = Option<Option<String>>)]
    pub download_directory: Option<Option<String>>,
    pub mirrors: Option<Vec<MirrorConfig>>,
    pub auto_import_to_osu: Option<bool>,
    pub no_video_default: Option<bool>,
    pub max_parallel_downloads: Option<usize>,
    pub wait_for_downloads_on_pause: Option<bool>,
    pub remove_from_stable: Option<bool>,
    pub remove_from_lazer: Option<bool>,
    pub skin_conflict_policy: Option<SkinConflictPolicy>,
    pub smart_score_merge: Option<bool>,
    pub collection_merge_mode: Option<CollectionMergeMode>,
    pub check_updates: Option<bool>,
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn settings_patch_distinguishes_omitted_vs_null_vs_value() {
        let omitted: SettingsPatch = serde_json::from_str("{}").expect("valid json");
        assert_eq!(omitted.osu_stable_dir, None);
        assert_eq!(omitted.osu_lazer_dir, None);
        assert_eq!(omitted.download_directory, None);

        let cleared: SettingsPatch = serde_json::from_str(
            r#"{"osuStableDir": null, "osuLazerDir": null, "downloadDirectory": null}"#,
        )
        .expect("valid json");
        assert_eq!(cleared.osu_stable_dir, Some(None));
        assert_eq!(cleared.osu_lazer_dir, Some(None));
        assert_eq!(cleared.download_directory, Some(None));

        let set: SettingsPatch =
            serde_json::from_str(r#"{"osuStableDir": "C:\\osu!"}"#).expect("valid json");
        assert_eq!(set.osu_stable_dir, Some(Some("C:\\osu!".to_string())));
    }
}
