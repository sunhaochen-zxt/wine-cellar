// SPDX-License-Identifier: GPL-3.0-only
//! Platform-neutral component catalog and task contract. Installation is
//! intentionally separate from selecting/activating components in a prefix.
use crate::domain::{CellarError, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentKey {
    pub id: String,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub abi: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    Runner,
    Dxvk,
    Vkd3d,
    Translator,
    Driver,
    Dependency,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveFormat {
    Tar,
    TarGz,
    TarXz,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub url: String,
    pub sha256: String,
    pub size_bytes: Option<u64>,
    pub format: ArchiveFormat,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentManifest {
    pub schema_version: u32,
    pub key: ComponentKey,
    pub name: String,
    pub kind: ComponentKind,
    pub provider: String,
    pub license: String,
    pub source_url: String,
    #[serde(default)]
    pub dependencies: Vec<ComponentKey>,
    #[serde(default)]
    pub conflicts: Vec<ComponentKey>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub artifact: Artifact,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledComponent {
    pub manifest: ComponentManifest,
    pub payload_path: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentEntry {
    pub manifest: ComponentManifest,
    pub host_compatible: bool,
    pub installed: bool,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallRequest {
    pub key: ComponentKey,
    /// Explicit absolute archive file; None downloads the pinned HTTPS URL.
    pub local_archive: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}
impl TaskStatus {
    pub fn terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallTask {
    pub id: String,
    pub key: ComponentKey,
    pub status: TaskStatus,
    pub phase: String,
    pub bytes_processed: u64,
    pub total_bytes: Option<u64>,
    pub error: Option<CellarError>,
    pub installed: Option<InstalledComponent>,
}

pub trait ComponentService: Send + Sync {
    fn catalog(&self) -> Result<Vec<ComponentEntry>> {
        Ok(vec![])
    }
    fn import(&self, _manifest_path: &str) -> Result<ComponentManifest> {
        unsupported()
    }
    fn register(&self, _manifest: ComponentManifest) -> Result<ComponentManifest> {
        unsupported()
    }
    fn install(&self, _request: InstallRequest) -> Result<InstallTask> {
        unsupported()
    }
    fn tasks(&self) -> Result<Vec<InstallTask>> {
        Ok(vec![])
    }
    fn cancel(&self, _id: &str) -> Result<InstallTask> {
        unsupported()
    }
    fn resolve_dxvk(&self, _key: &ComponentKey) -> Result<DxvkBundle> {
        unsupported()
    }
    fn managed_runtimes(&self) -> Result<Vec<crate::domain::Runtime>> {
        Ok(vec![])
    }
    fn resolve_runner(&self, _id: &str) -> Result<crate::domain::Runtime> {
        unsupported()
    }
    fn has_active(&self) -> bool {
        false
    }
}
fn unsupported<T>() -> Result<T> {
    Err(CellarError::new(
        "unsupported",
        "Component installation is unavailable on this host",
    ))
}
pub struct NoComponents;
impl ComponentService for NoComponents {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedDxvk {
    pub key: ComponentKey,
    pub artifact_sha256: String,
}

#[derive(Clone, Debug)]
pub struct DxvkFile {
    pub relative: String,
    pub sha256: String,
    pub source: std::path::PathBuf,
}

#[derive(Clone, Debug)]
pub struct DxvkBundle {
    pub locked: LockedDxvk,
    pub files: Vec<DxvkFile>,
}

pub const DXVK_DLLS: [&str; 5] = [
    "d3d8.dll",
    "d3d9.dll",
    "d3d10core.dll",
    "d3d11.dll",
    "dxgi.dll",
];
