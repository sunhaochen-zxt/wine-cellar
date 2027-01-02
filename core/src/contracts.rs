// SPDX-License-Identifier: GPL-3.0-only
//! Services are injected individually rather than branching on the host OS in core logic.
//! Operational contracts expand when their first real vertical slice is implemented.
use crate::{components::ComponentService, domain::*, launch::SessionPlan};
use std::path::PathBuf;

pub trait WineRuntimeService: Send + Sync {
    fn configure_prefix(
        &self,
        _prefix: &std::path::Path,
        _runtime: &str,
        _operation: &crate::prefix_config::PrefixConfigOperation,
    ) -> Result<crate::prefix_config::PrefixConfiguration> {
        Err(CellarError::new(
            "unsupported",
            "Direct prefix configuration is unavailable on this platform",
        ))
    }
    fn switch_runner(&self, _prefix: &std::path::Path, _target: &str) -> Result<()> {
        Err(CellarError::new(
            "unsupported",
            "Managed runner switching is unsupported",
        ))
    }
    fn migration_available(&self) -> bool {
        false
    }
    fn validate_managed(&self, _runtime_id: &str) -> Result<()> {
        Err(CellarError::new(
            "unsupported",
            "Managed runtime validation is unsupported",
        ))
    }
    fn migrate_copy(
        &self,
        _live: &std::path::Path,
        _staged: &std::path::Path,
        _source: &str,
        _target: &str,
        _check: &dyn Fn() -> Result<()>,
    ) -> Result<()> {
        Err(CellarError::new(
            "unsupported",
            "Isolated runtime migration is unsupported",
        ))
    }
    fn discover(&self) -> Result<Vec<Runtime>>;
    fn game_tool_capabilities(&self) -> Vec<Capability> {
        vec![
            Capability::new(
                Feature::MangoHud,
                false,
                "Host MangoHud integration unsupported",
            ),
            Capability::new(
                Feature::GameMode,
                false,
                "Host GameMode integration unsupported",
            ),
            Capability::new(
                Feature::Gamescope,
                false,
                "Host Gamescope integration unsupported",
            ),
        ]
    }
    fn configure_game_tools(
        &self,
        defaults: &crate::launch_settings::LaunchSettings,
        overrides: &crate::launch_settings::LaunchSettings,
        _plan: &mut SessionPlan,
    ) -> Result<()> {
        let (hud, mode) = defaults.effective_game_tools(overrides);
        if hud == Some(true)
            || mode == Some(true)
            || overrides.gamescope.or(defaults.gamescope) == Some(true)
            || defaults.host_commands_requested()
            || overrides.host_commands_requested()
        {
            return Err(CellarError::new(
                "game_tool_unavailable",
                "Optional host game tools are not supported",
            ));
        }
        Ok(())
    }
    fn plan_tool(
        &self,
        _request: &LaunchRequest,
        _tool: &crate::native_tools::NativeTool,
        _prefix: PathBuf,
    ) -> Result<SessionPlan> {
        Err(CellarError::new(
            "unsupported",
            "Wine native tools are unsupported",
        ))
    }
    fn prefix_diagnostics(&self, _prefix: &std::path::Path) -> Result<PrefixDiagnostics> {
        Err(CellarError::new(
            "unsupported",
            "Prefix diagnostics are unsupported",
        ))
    }
    fn verify_prefix_recovery(&self, _prefix: &std::path::Path) -> Result<PrefixDiagnostics> {
        Err(CellarError::new(
            "unsupported",
            "Prefix recovery is unsupported",
        ))
    }
    fn check_stopped(&self, _prefix: &std::path::Path, _managed_id: Option<&str>) -> Result<()> {
        Err(CellarError::new(
            "unsupported",
            "Cannot verify that Wine has stopped",
        ))
    }
    fn plan(&self, _request: &LaunchRequest, _prefix: PathBuf) -> Result<SessionPlan> {
        Err(CellarError::new(
            "unsupported",
            "Runtime launch is not supported by this provider",
        ))
    }
}
pub use WineRuntimeService as RuntimeService;

pub trait StorageService: Send + Sync {
    fn program_discovery_available(&self) -> bool {
        false
    }
    fn discover_programs(
        &self,
        _environment_id: &str,
    ) -> Result<crate::programs::ProgramDiscovery> {
        Err(CellarError::new(
            "unsupported",
            "Installed program discovery is unsupported",
        ))
    }
    fn add_discovered_program(
        &self,
        _environment_id: &str,
        _program_id: &str,
        _revision: &str,
        _name: &str,
        _runtime_id: &str,
    ) -> Result<Application> {
        Err(CellarError::new(
            "unsupported",
            "Installed program discovery is unsupported",
        ))
    }
    fn ignore_discovered_program(
        &self,
        _environment_id: &str,
        _program_id: &str,
        _ignored: bool,
    ) -> Result<()> {
        Err(CellarError::new(
            "unsupported",
            "Installed program discovery is unsupported",
        ))
    }
    fn list(&self) -> Result<Vec<Environment>>;
    fn create(&self, name: &str, template: Template) -> Result<Environment>;
    fn rename_environment(&self, _id: &str, _name: &str) -> Result<Environment> {
        Err(CellarError::new(
            "unsupported",
            "Environment renaming is unsupported",
        ))
    }
    fn update_application(&self, _id: &str, _edit: ApplicationEdit) -> Result<Application> {
        Err(CellarError::new(
            "unsupported",
            "Application editing is unsupported",
        ))
    }
    fn set_dxvk(
        &self,
        _environment_id: &str,
        _lock: Option<crate::components::LockedDxvk>,
    ) -> Result<Environment> {
        Err(CellarError::new(
            "unsupported",
            "Environment component selection is not supported",
        ))
    }
    fn set_graphics(
        &self,
        _environment_id: &str,
        _dxvk: Option<crate::components::LockedDxvk>,
        _vkd3d: Option<crate::components::LockedVkd3d>,
    ) -> Result<Environment> {
        Err(CellarError::new(
            "unsupported",
            "Combined graphics selection is not supported",
        ))
    }
    fn set_vkd3d(
        &self,
        _environment_id: &str,
        _lock: Option<crate::components::LockedVkd3d>,
    ) -> Result<Environment> {
        Err(CellarError::new(
            "unsupported",
            "VKD3D-Proton selection is not supported",
        ))
    }
    fn set_graphics_stack(
        &self,
        _environment_id: &str,
        _dxvk: Option<crate::components::LockedDxvk>,
        _vkd3d: Option<crate::components::LockedVkd3d>,
        _nvapi: Option<crate::components::LockedNvapi>,
    ) -> Result<Environment> {
        Err(CellarError::new(
            "unsupported",
            "Combined graphics stack selection is not supported",
        ))
    }
    fn set_nvapi(
        &self,
        _environment_id: &str,
        _lock: Option<crate::components::LockedNvapi>,
    ) -> Result<Environment> {
        Err(CellarError::new(
            "unsupported",
            "DXVK-NVAPI selection is not supported",
        ))
    }
    fn set_launch_settings(
        &self,
        _environment_id: &str,
        _settings: crate::launch_settings::LaunchSettings,
        _sync: crate::launch_settings::SyncPreference,
        _default_runner: Option<DefaultRunnerPreference>,
    ) -> Result<Environment> {
        Err(CellarError::new(
            "unsupported",
            "Environment launch settings are unsupported",
        ))
    }
    fn update_application_settings(
        &self,
        _application_id: &str,
        _settings: crate::launch_settings::LaunchSettings,
    ) -> Result<Application> {
        Err(CellarError::new(
            "unsupported",
            "Application launch settings are unsupported",
        ))
    }
    fn applications(&self) -> Result<Vec<Application>> {
        Ok(vec![])
    }
    fn register_application(&self, _name: &str, _launch: LaunchRequest) -> Result<Application> {
        Err(CellarError::new(
            "unsupported",
            "Application entries are not supported by this provider",
        ))
    }
    fn remove_application(&self, _id: &str) -> Result<()> {
        Err(CellarError::new(
            "unsupported",
            "Application entries are not supported by this provider",
        ))
    }
    fn prefix(&self, _environment_id: &str) -> Result<PathBuf> {
        Err(CellarError::new(
            "unsupported",
            "Prefix storage is not supported by this provider",
        ))
    }
    fn prefix_capability(&self) -> Capability {
        Capability::new(
            Feature::PrefixStorage,
            false,
            "Prefix storage is not supported",
        )
    }
}
pub trait DisplayService: Send + Sync {
    fn capabilities(&self) -> Vec<Capability>;
    fn configure(&self, _preference: DisplayPreference, _plan: &mut SessionPlan) -> Result<()> {
        Ok(())
    }
}
pub trait InputService: Send + Sync {
    fn capability(&self) -> Capability;
}
pub trait AudioService: Send + Sync {
    fn capability(&self) -> Capability;
}
pub trait ProcessService: Send + Sync {
    fn capability(&self) -> Capability;
    fn diagnostics_capability(&self) -> Capability {
        Capability::new(
            Feature::SessionDiagnostics,
            false,
            "Durable diagnostics unavailable",
        )
    }
    fn start(&self, _request: LaunchRequest, _plan: SessionPlan) -> Result<Session> {
        Err(CellarError::new(
            "unsupported",
            "Runtime sessions are not supported by this provider",
        ))
    }
    fn list(&self) -> Result<Vec<Session>> {
        Ok(vec![])
    }
    fn has_active(&self) -> bool {
        self.list()
            .is_ok_and(|sessions| sessions.iter().any(|s| !s.state.terminal()))
    }
    fn logs(&self, _id: &str, _after: u64) -> Result<SessionLogs> {
        Err(CellarError::new(
            "unsupported",
            "Session logs are not supported",
        ))
    }
    fn windows_processes(&self, _id: &str) -> Result<Vec<WindowsProcess>> {
        Err(CellarError::new(
            "unsupported",
            "Windows process enumeration is not supported",
        ))
    }
    fn terminate_windows_process(&self, _id: &str, _pid: u32, _creation: &str) -> Result<()> {
        Err(CellarError::new(
            "unsupported",
            "Windows process termination is not supported",
        ))
    }
    fn stop(&self, _id: &str, _mode: StopMode) -> Result<Session> {
        Err(CellarError::new(
            "unsupported",
            "Session stop is not supported",
        ))
    }
}
pub trait PlatformLifecycle: Send + Sync {
    fn capability(&self) -> Capability;
}
pub trait CapabilityService: Send + Sync {
    fn platform(&self) -> (&str, &str);
}

/// Wine-specific services. A PocketNT rootfs is never handed to these operations.
pub struct WineServices {
    pub runtime: Box<dyn WineRuntimeService>,
    pub components: Box<dyn ComponentService>,
    pub storage: Box<dyn StorageService>,
    pub snapshots: Box<dyn crate::snapshots::SnapshotService>,
    pub display: Box<dyn DisplayService>,
    pub process: Box<dyn ProcessService>,
}

pub struct Services {
    pub wine: WineServices,
    pub pocketnt: Option<Box<dyn crate::engines::pocketnt::PocketNtService>>,
    pub input: Box<dyn InputService>,
    pub audio: Box<dyn AudioService>,
    pub lifecycle: Box<dyn PlatformLifecycle>,
    pub host: Box<dyn CapabilityService>,
}

impl Services {
    pub fn engines(&self) -> Vec<crate::engines::EngineDescriptor> {
        use crate::engines::EngineDescriptor;
        vec![
            EngineDescriptor::wine(),
            EngineDescriptor::pocketnt(self.pocketnt.is_some()),
        ]
    }
}
