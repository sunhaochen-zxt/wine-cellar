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
    TarZst,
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
/// On-demand measurement of the installed version directory (payload and
/// metadata). Counts unique filesystem objects and never follows symlinks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentSize {
    pub logical_bytes: u64,
    pub allocated_bytes: u64,
    pub objects: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentStorageEntry {
    pub manifest: ComponentManifest,
    pub size: ComponentSize,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentRemoval {
    pub key: ComponentKey,
    /// Size measured before removal; filesystem free space can differ.
    pub size: ComponentSize,
    /// If physical cleanup failed after the atomic removal from the catalog's
    /// installed store, the version is unavailable but residual files remain.
    pub cleanup_warning: Option<String>,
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
    fn storage(&self) -> Result<Vec<ComponentStorageEntry>> {
        unsupported()
    }
    fn remove(&self, _key: &ComponentKey) -> Result<ComponentRemoval> {
        unsupported()
    }
    /// Hold shared component usage across planning and publishing a reference.
    /// A provider may use a cross-process lock; no-op for non-Linux fixtures.
    fn usage_guard(&self) -> Result<Box<dyn Send>> {
        Ok(Box::new(()))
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
    fn resolve_vkd3d(&self, _key: &ComponentKey) -> Result<Vkd3dBundle> {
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
pub struct LockedGraphics {
    pub key: ComponentKey,
    pub artifact_sha256: String,
}

#[derive(Clone, Debug)]
pub struct GraphicsFile {
    pub relative: String,
    pub sha256: String,
    pub source: std::path::PathBuf,
}

#[derive(Clone, Debug)]
pub struct GraphicsBundle {
    pub locked: LockedGraphics,
    pub files: Vec<GraphicsFile>,
}

pub const DXVK_DLLS: [&str; 5] = [
    "d3d8.dll",
    "d3d9.dll",
    "d3d10core.dll",
    "d3d11.dll",
    "dxgi.dll",
];

pub type LockedDxvk = LockedGraphics;
pub type LockedVkd3d = LockedGraphics;
pub type DxvkFile = GraphicsFile;
pub type DxvkBundle = GraphicsBundle;
pub type Vkd3dBundle = GraphicsBundle;
pub const VKD3D_DLLS: [&str; 2] = ["d3d12.dll", "d3d12core.dll"];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphicsLayer {
    Dxvk,
    Vkd3d,
}
impl GraphicsLayer {
    pub fn from_kind(kind: ComponentKind) -> Option<Self> {
        match kind {
            ComponentKind::Dxvk => Some(Self::Dxvk),
            ComponentKind::Vkd3d => Some(Self::Vkd3d),
            _ => None,
        }
    }
    pub fn dlls(self) -> &'static [&'static str] {
        match self {
            Self::Dxvk => &DXVK_DLLS,
            Self::Vkd3d => &VKD3D_DLLS,
        }
    }
    pub fn directory(self) -> &'static str {
        match self {
            Self::Dxvk => ".dxvk",
            Self::Vkd3d => ".vkd3d",
        }
    }
    pub fn arch32(self) -> &'static str {
        match self {
            Self::Dxvk => "x32",
            Self::Vkd3d => "x86",
        }
    }
    pub fn index_name(self) -> &'static str {
        match self {
            Self::Dxvk => "dxvk-integrity.json",
            Self::Vkd3d => "vkd3d-integrity.json",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Dxvk => "DXVK",
            Self::Vkd3d => "VKD3D-Proton",
        }
    }
}
/// VKD3D-Proton uses DXVK's shared DXGI implementation (DXVK >=2.1).
pub fn dxvk_supports_vkd3d(lock: &LockedDxvk) -> bool {
    let mut parts = lock.key.version.split('.');
    match (
        parts.next().and_then(|s| s.parse::<u32>().ok()),
        parts.next().and_then(|s| s.parse::<u32>().ok()),
    ) {
        (Some(major), Some(minor)) => major > 2 || (major == 2 && minor >= 1),
        _ => false,
    }
}
