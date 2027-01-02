// SPDX-License-Identifier: GPL-3.0-only
use serde::{Deserialize, Serialize};

pub const API_VERSION: u32 = 1;
pub const SCHEMA_VERSION: u32 = 7;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    RuntimeDiscovery,
    DependencyInstall,
    #[serde(rename = "pocketnt_engine")]
    PocketNtEngine,
    PrefixStorage,
    Snapshots,
    ManagedDeletion,
    ProgramDiscovery,
    PortableBackups,
    RunnerMigration,
    Wayland,
    WaylandWindowIcons,
    WaylandClipboardControl,
    X11,
    Input,
    Audio,
    #[serde(rename = "mangohud")]
    MangoHud,
    #[serde(rename = "gamemode")]
    GameMode,
    Gamescope,
    ProcessManagement,
    SessionDiagnostics,
    Lifecycle,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    pub feature: Feature,
    pub available: bool,
    pub detail: String,
}

impl Capability {
    pub fn new(feature: Feature, available: bool, detail: impl Into<String>) -> Self {
        Self {
            feature,
            available,
            detail: detail.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostInfo {
    pub platform: String,
    pub architecture: String,
    pub capabilities: Vec<Capability>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runtime {
    pub id: String,
    pub name: String,
    pub executable: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Template {
    Application,
    Gaming,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    pub id: String,
    pub name: String,
    pub template: Template,
    #[serde(default)]
    pub dxvk: Option<crate::components::LockedDxvk>,
    #[serde(default)]
    pub vkd3d: Option<crate::components::LockedVkd3d>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nvapi: Option<crate::components::LockedNvapi>,
    #[serde(default)]
    pub launch_settings: crate::launch_settings::LaunchSettings,
    #[serde(default)]
    pub sync: crate::launch_settings::SyncPreference,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignored_programs: Vec<String>,
    /// User-selected default for an unbound environment; independent of prefix binding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_runtime_id: Option<String>,
    /// Read-only binding derived from the prefix metadata, never trusted from catalog JSON.
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub managed_runtime_id: Option<String>,
}

/// A present setting with null runtime_id explicitly clears the saved preference.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultRunnerPreference {
    pub runtime_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellarError {
    pub code: String,
    pub message: String,
}

impl CellarError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl From<std::io::Error> for CellarError {
    fn from(error: std::io::Error) -> Self {
        Self::new("io_error", error.to_string())
    }
}

impl From<serde_json::Error> for CellarError {
    fn from(error: serde_json::Error) -> Self {
        Self::new("invalid_json", error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, CellarError>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchRequest {
    pub environment_id: String,
    pub runtime_id: String,
    pub executable: String,
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default)]
    pub wine_debug: Option<String>,
    #[serde(default)]
    pub display: DisplayPreference,
    #[serde(default)]
    pub launch_settings: crate::launch_settings::LaunchSettings,
}

/// Editable shortcut metadata. Environment, runtime and dedicated launch
/// overrides remain owned by their existing operations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationEdit {
    pub name: String,
    pub executable: String,
    pub arguments: Vec<String>,
    pub wine_debug: Option<String>,
    pub display: DisplayPreference,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayPreference {
    #[default]
    Auto,
    Wayland,
    X11,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Preparing,
    Running,
    Stopping,
    Exited,
    Failed,
    Interrupted,
}
impl SessionState {
    pub fn terminal(self) -> bool {
        matches!(self, Self::Exited | Self::Failed | Self::Interrupted)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedProcess {
    pub pid: u32,
    pub role: String,
    pub start_ticks: Option<u64>,
    pub cpu_millis: Option<u64>,
    pub rss_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub environment_id: String,
    pub runtime_id: String,
    pub executable: String,
    pub state: SessionState,
    pub processes: Vec<OwnedProcess>,
    pub exit_code: Option<i32>,
    pub error: Option<CellarError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrefixStatus {
    Untracked,
    Leased,
    RecoveryRequired,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrefixDiagnostics {
    pub status: PrefixStatus,
    pub recorded_runtime_id: Option<String>,
    pub can_verify_recovery: bool,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopMode {
    Graceful,
    Force,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub sequence: u64,
    pub source: String,
    pub stream: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionLogs {
    pub entries: Vec<LogEntry>,
    pub dropped_before: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Application {
    pub id: String,
    pub name: String,
    pub launch: LaunchRequest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_index: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsProcess {
    pub pid: u32,
    pub name: String,
    pub creation_time: Option<String>,
    pub cpu_millis: Option<u64>,
    pub rss_bytes: Option<u64>,
    pub can_terminate: bool,
}
