// SPDX-License-Identifier: GPL-3.0-only
//! Platform-independent stopped-prefix snapshot contract. Providers own the
//! filesystem transaction; clients never supply an arbitrary restore path.
use crate::{
    components::{LockedDxvk, TaskStatus},
    domain::{CellarError, Result},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefixSnapshot {
    pub schema_version: u32,
    pub id: String,
    pub environment_id: String,
    pub name: String,
    pub created_unix_ms: u64,
    pub managed_runtime_id: Option<String>,
    pub dxvk: Option<LockedDxvk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vkd3d: Option<crate::components::LockedVkd3d>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nvapi: Option<crate::components::LockedNvapi>,
    pub tree_sha256: String,
    pub logical_bytes: u64,
    pub objects: u64,
    /// True when a restore was interrupted during publication. The tree must
    /// still validate before this recovery record can be used.
    #[serde(default)]
    pub pending_recovery: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotOperation {
    Create,
    Restore,
    Migrate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotTask {
    pub id: String,
    pub environment_id: String,
    pub operation: SnapshotOperation,
    pub status: TaskStatus,
    pub phase: String,
    pub bytes_processed: u64,
    #[serde(default)]
    pub deduplicated_bytes: u64,
    pub error: Option<CellarError>,
    /// Created snapshot, or the retained pre-restore recovery snapshot.
    pub snapshot: Option<PrefixSnapshot>,
}

pub trait SnapshotService: Send + Sync {
    fn available(&self) -> bool {
        false
    }
    fn deletion_available(&self) -> bool {
        false
    }
    fn list(&self, _environment_id: &str) -> Result<Vec<PrefixSnapshot>> {
        unsupported()
    }
    fn create(&self, _environment_id: &str, _name: &str) -> Result<SnapshotTask> {
        unsupported()
    }
    fn create_cow(&self, _environment_id: &str, _name: &str) -> Result<SnapshotTask> {
        unsupported()
    }
    fn create_incremental(
        &self,
        _environment_id: &str,
        _name: &str,
        _base: &str,
    ) -> Result<SnapshotTask> {
        unsupported()
    }
    fn restore(&self, _environment_id: &str, _snapshot_id: &str) -> Result<SnapshotTask> {
        unsupported()
    }
    fn delete_snapshot(&self, _environment_id: &str, _snapshot_id: &str) -> Result<()> {
        unsupported()
    }
    fn delete_environment(&self, _environment_id: &str, _confirmed_name: &str) -> Result<()> {
        unsupported()
    }
    fn migrate(&self, _environment_id: &str, _runtime_id: &str) -> Result<SnapshotTask> {
        unsupported()
    }
    fn migration_available(&self) -> bool {
        false
    }
    fn tasks(&self) -> Result<Vec<SnapshotTask>> {
        Ok(vec![])
    }
    fn cancel(&self, _task_id: &str) -> Result<SnapshotTask> {
        unsupported()
    }
    fn export_backup(
        &self,
        _environment_id: &str,
        _path: &str,
    ) -> Result<crate::portable::BackupTask> {
        crate::portable::unsupported()
    }
    fn import_backup(&self, _path: &str, _name: &str) -> Result<crate::portable::BackupTask> {
        crate::portable::unsupported()
    }
    fn duplicate_environment(&self, _id: &str, _name: &str) -> Result<crate::portable::BackupTask> {
        crate::portable::unsupported()
    }
    fn export_config(&self, _id: &str, _path: &str) -> Result<crate::portable::BackupTask> {
        crate::portable::unsupported()
    }
    fn import_config(&self, _path: &str, _name: &str) -> Result<crate::portable::BackupTask> {
        crate::portable::unsupported()
    }
    fn import_external_prefix(
        &self,
        _path: &str,
        _name: &str,
        _confirmed_stopped: bool,
    ) -> Result<crate::portable::BackupTask> {
        crate::portable::unsupported()
    }
    fn backup_tasks(&self) -> Result<Vec<crate::portable::BackupTask>> {
        Ok(vec![])
    }
    fn cancel_backup(&self, _id: &str) -> Result<crate::portable::BackupTask> {
        crate::portable::unsupported()
    }
    fn has_active(&self) -> bool {
        false
    }
}
fn unsupported<T>() -> Result<T> {
    Err(CellarError::new(
        "unsupported",
        "Snapshots are unavailable on this host",
    ))
}
pub struct NoSnapshots;
impl SnapshotService for NoSnapshots {}
