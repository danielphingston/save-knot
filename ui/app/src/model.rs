//! Data from the local SaveKnot API.
//!
//! Every field has a default, so a missing or null value never hides the rest
//! of a response.

use serde::{Deserialize, Deserializer, Serialize};

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Game {
    pub id: String,
    pub catalog_id: String,
    pub catalog_name: String,
    pub display_name: String,
    pub store: String,
    pub store_id: String,
    pub image: String,
    pub notes: String,
    pub enabled: bool,
    pub sync_enabled: bool,
    pub last_change: Option<String>,
    pub last_backup: Option<String>,
    pub last_played: Option<String>,
    pub snapshot_count: u32,
    pub stored_size: u64,
    pub pending_snapshot_count: u32,
    pub source_count: u32,
    pub available_sources: u32,
}

impl Game {
    /// When it was last played, as far as anyone can tell: when Steam last ran
    /// it, or when its saves last changed.
    pub fn active_at(&self) -> Option<i64> {
        self.played_at().max(self.changed_at())
    }

    pub fn played_at(&self) -> Option<i64> {
        crate::format::time_of(self.last_played.as_deref())
    }

    pub fn changed_at(&self) -> Option<i64> {
        crate::format::time_of(self.last_change.as_deref()).or(crate::format::time_of(self.last_backup.as_deref()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveLocation {
    pub id: String,
    pub source: String,
    pub resolved: String,
    pub enabled: bool,
    pub has_files: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RegistryPath {
    pub id: String,
    pub path: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Exclusion {
    pub id: String,
    pub pattern: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Policy {
    pub quiet_seconds: u32,
    pub min_gap_seconds: u32,
    pub max_dirty_seconds: u32,
}

impl Default for Policy {
    fn default() -> Self {
        Self { quiet_seconds: 10, min_gap_seconds: 300, max_dirty_seconds: 900 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameDetail {
    pub game: Game,
    #[serde(deserialize_with = "null_as_default")]
    pub paths: Vec<SaveLocation>,
    #[serde(deserialize_with = "null_as_default")]
    pub registry: Vec<RegistryPath>,
    #[serde(deserialize_with = "null_as_default")]
    pub exclusions: Vec<Exclusion>,
    pub policy: Policy,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupSummary {
    pub id: String,
    pub device_id: String,
    pub created_at: String,
    pub original_size: u64,
    pub stored_size: u64,
    pub remote_state: String,
    pub file_count: u32,
    pub registry: bool,
    pub first: bool,
    pub added: u32,
    pub changed: u32,
    pub removed: u32,
}

impl BackupSummary {
    pub fn synced(&self) -> bool {
        self.remote_state == "synced"
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileState {
    Added,
    Changed,
    #[default]
    Unchanged,
    Removed,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupFile {
    pub path: String,
    pub location: String,
    pub state: FileState,
    pub hash: String,
    pub size: u64,
    pub mode: u32,
    pub modified: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupDetail {
    pub id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub files: Vec<BackupFile>,
    #[serde(deserialize_with = "null_as_default")]
    pub registry_keys: Vec<String>,
    pub restorable: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct R2Settings {
    pub account_id: String,
    pub bucket: String,
    pub prefix: String,
    pub access_key_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Automation {
    pub periodic_sync_enabled: bool,
    pub sync_interval_minutes: u32,
    pub periodic_discovery_enabled: bool,
    pub discovery_interval_minutes: u32,
}

impl Default for Automation {
    fn default() -> Self {
        Self {
            periodic_sync_enabled: false,
            sync_interval_minutes: 5,
            periodic_discovery_enabled: false,
            discovery_interval_minutes: 60,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogDiagnostics {
    pub loaded: bool,
    pub game_count: u32,
    pub last_error: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiscoveryDiagnostics {
    pub last_run: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub steam_roots: Vec<String>,
    pub steam_installed: u32,
    pub epic_installed: u32,
    pub gog_installed: u32,
    pub catalog_matched: u32,
    pub games_registered: u32,
    pub local_save_games: u32,
    #[serde(deserialize_with = "null_as_default")]
    pub unmatched: Vec<String>,
    pub last_error: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Diagnostics {
    pub catalog: CatalogDiagnostics,
    pub discovery: DiscoveryDiagnostics,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Status {
    pub device_id: String,
    pub r2_configured: bool,
    pub r2_state: String,
    pub sync_in_progress: bool,
    pub r2_last_synced: Option<String>,
    pub r2_last_verified: Option<String>,
    pub r2_last_failure: Option<String>,
    pub r2_last_error: String,
    pub r2: R2Settings,
    pub local_backup_dir: String,
    #[serde(deserialize_with = "null_as_default")]
    pub steam_roots: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub epic_manifests: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub gog_roots: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub custom_manifests: Vec<String>,
    pub launch_at_login: bool,
    pub retention_keep: u32,
    pub automation: Automation,
    pub diagnostics: Diagnostics,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Event {
    #[serde(rename = "type")]
    pub kind: String,
    pub game_id: String,
    pub message: String,
    pub timestamp: String,
    #[serde(deserialize_with = "null_as_default")]
    pub data: serde_json::Map<String, serde_json::Value>,
}

impl Event {
    pub fn number(&self, key: &str) -> Option<f64> {
        self.data.get(key).and_then(serde_json::Value::as_f64)
    }

    pub fn result(&self, key: &str) -> u64 {
        self.data
            .get("result")
            .and_then(|result| result.get(key))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityPage {
    #[serde(deserialize_with = "null_as_default")]
    pub events: Vec<Event>,
    pub total: u32,
    pub until: String,
    pub offset: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncResult {
    pub checked_games: u32,
    pub created_snapshots: u32,
    pub backup_failed: u32,
    pub synced: u32,
    pub failed: u32,
    pub error: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReconcileResult {
    pub snapshots: u32,
    pub skipped: u32,
    pub invalid: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CatalogChoice {
    pub id: String,
    pub name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_and_missing_lists_read_as_empty() {
        let page: ActivityPage = serde_json::from_str(r#"{"events":null}"#).unwrap();
        assert!(page.events.is_empty());
        let detail: GameDetail = serde_json::from_str(r#"{"game":{"id":"a"},"paths":null}"#).unwrap();
        assert_eq!(detail.game.id, "a");
        assert!(detail.paths.is_empty() && detail.exclusions.is_empty());
        assert_eq!(detail.policy, Policy::default());
        let event: Event = serde_json::from_str(r#"{"type":"x","data":null}"#).unwrap();
        assert_eq!(event.result("synced"), 0);
    }
}
