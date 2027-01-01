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
    Nvapi,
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
/// Missing source in schema-1 manifests means the original HTTPS source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactSource {
    #[default]
    Https,
    Local,
}
impl ArtifactSource {
    fn is_https(&self) -> bool {
        *self == Self::Https
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    #[serde(default, skip_serializing_if = "ArtifactSource::is_https")]
    pub source: ArtifactSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_dependency: Option<String>,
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

/// Comparison against the currently registered pinned catalog only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogUpdate {
    pub installed: ComponentManifest,
    pub available: ComponentManifest,
    pub blocked_reason: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogUpdateReport {
    pub updates: Vec<CatalogUpdate>,
    pub incomparable_versions: usize,
}
/// Closed set of independently checked official release feeds. Latest
/// metadata is informational, never an installable artifact or shared
/// version ordering across Wine editions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpstreamProvider {
    Dxvk,
    Vkd3dProton,
    DxvkNvapi,
    Kron4ekWine,
    BottlesWine,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpstreamReleaseRequest {
    pub provider: UpstreamProvider,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpstreamRelease {
    pub provider: UpstreamProvider,
    pub repository: String,
    pub releases_url: String,
    pub tag: Option<String>,
    pub published_at: Option<String>,
    pub error: Option<CellarError>,
    pub retry_after_seconds: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadCacheEntry {
    pub id: String,
    pub manifest: Option<ComponentManifest>,
    pub committed_bytes: u64,
    pub active: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallRequest {
    pub key: ComponentKey,
    /// Explicit absolute archive file; None downloads the pinned HTTPS URL.
    pub local_archive: Option<String>,
}
/// Explicit import of one trusted local archive under the generic Wine profile.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportLocalRunnerRequest {
    pub path: String,
    pub id: String,
    pub version: String,
    pub name: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    Paused,
}
impl TaskStatus {
    pub fn terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Cancelled | Self::Paused
        )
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
    fn check_catalog_updates(&self) -> Result<CatalogUpdateReport> {
        unsupported()
    }
    fn check_upstream_release(&self, _provider: UpstreamProvider) -> Result<UpstreamRelease> {
        unsupported()
    }
    fn download_cache(&self) -> Result<Vec<DownloadCacheEntry>> {
        unsupported()
    }
    fn discard_download(&self, _id: &str) -> Result<()> {
        unsupported()
    }
    fn pause(&self, _id: &str) -> Result<InstallTask> {
        unsupported()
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
    fn install_pinned(
        &self,
        _request: InstallRequest,
        _expected_sha256: &str,
    ) -> Result<InstallTask> {
        unsupported()
    }
    fn import_local_runner(&self, _request: ImportLocalRunnerRequest) -> Result<InstallTask> {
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
    fn resolve_nvapi(&self, _key: &ComponentKey) -> Result<NvapiBundle> {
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
pub type LockedNvapi = LockedGraphics;
pub type DxvkFile = GraphicsFile;
pub type DxvkBundle = GraphicsBundle;
pub type Vkd3dBundle = GraphicsBundle;
pub type NvapiBundle = GraphicsBundle;
pub const VKD3D_DLLS: [&str; 2] = ["d3d12.dll", "d3d12core.dll"];
pub const NVAPI_64_DLLS: [&str; 2] = ["nvapi64.dll", "nvofapi64.dll"];
pub const NVAPI_32_DLLS: [&str; 1] = ["nvapi.dll"];

/// A layer can have a different number or names of DLLs in each Wine
/// architecture. The ordered layout is shared by the integrity index and
/// activation transaction (first system32, then syswow64).
#[derive(Clone, Copy)]
pub struct GraphicsArchitecture {
    pub archive_dir: &'static str,
    pub target_dir: &'static str,
    pub pe_machine: u16,
    pub dlls: &'static [&'static str],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphicsLayer {
    Dxvk,
    Vkd3d,
    Nvapi,
}
impl GraphicsLayer {
    pub const ALL: [Self; 3] = [Self::Dxvk, Self::Vkd3d, Self::Nvapi];
    pub fn from_kind(kind: ComponentKind) -> Option<Self> {
        match kind {
            ComponentKind::Dxvk => Some(Self::Dxvk),
            ComponentKind::Vkd3d => Some(Self::Vkd3d),
            ComponentKind::Nvapi => Some(Self::Nvapi),
            _ => None,
        }
    }
    pub fn layout(self) -> [GraphicsArchitecture; 2] {
        let (x64, x86, dir32): (&[&str], &[&str], &str) = match self {
            Self::Dxvk => (&DXVK_DLLS, &DXVK_DLLS, "x32"),
            Self::Vkd3d => (&VKD3D_DLLS, &VKD3D_DLLS, "x86"),
            Self::Nvapi => (&NVAPI_64_DLLS, &NVAPI_32_DLLS, "x32"),
        };
        [
            GraphicsArchitecture {
                archive_dir: "x64",
                target_dir: "system32",
                pe_machine: 0x8664,
                dlls: x64,
            },
            GraphicsArchitecture {
                archive_dir: dir32,
                target_dir: "syswow64",
                pe_machine: 0x014c,
                dlls: x86,
            },
        ]
    }
    pub fn file_count(self) -> usize {
        self.layout().iter().map(|arch| arch.dlls.len()).sum()
    }
    pub fn directory(self) -> &'static str {
        match self {
            Self::Dxvk => ".dxvk",
            Self::Vkd3d => ".vkd3d",
            Self::Nvapi => ".nvapi",
        }
    }
    pub fn index_name(self) -> &'static str {
        match self {
            Self::Dxvk => "dxvk-integrity.json",
            Self::Vkd3d => "vkd3d-integrity.json",
            Self::Nvapi => "nvapi-integrity.json",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Dxvk => "DXVK",
            Self::Vkd3d => "VKD3D-Proton",
            Self::Nvapi => "DXVK-NVAPI",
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

/// NVIDIA extension entry points require DXVK D3D11/DXGI. Use a conservative
/// minimum of DXVK 2.7 for the supported pinned 2.7.1 and 3.1 catalog family.
pub fn dxvk_supports_nvapi(lock: &LockedDxvk) -> bool {
    let mut parts = lock.key.version.split('.');
    match (
        parts.next().and_then(|s| s.parse::<u32>().ok()),
        parts.next().and_then(|s| s.parse::<u32>().ok()),
    ) {
        (Some(major), Some(minor)) => major > 2 || (major == 2 && minor >= 7),
        _ => false,
    }
}
