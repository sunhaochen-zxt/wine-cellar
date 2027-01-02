// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    components::*,
    contracts::Services,
    domain::*,
    native_tools::{NativeTool, NativeToolRequest},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
pub struct Request {
    pub api_version: u32,
    pub id: u64,
    #[serde(flatten)]
    pub action: Action,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Action {
    PocketntOverview,
    PocketntCreate {
        name: String,
    },
    PocketntDelete {
        bottle_id: String,
        confirmed_name: String,
    },
    PocketntInstall {
        #[serde(default)]
        local_archive: Option<String>,
    },
    PocketntLaunch {
        bottle_id: String,
        mode: String,
        #[serde(default)]
        executable: Option<String>,
        #[serde(default)]
        arguments: Vec<String>,
    },
    PocketntLogs {
        bottle_id: String,
    },
    Hello,
    ListEngines,
    ListEnvironments,
    CreateEnvironment {
        name: String,
        template: Template,
    },
    RenameEnvironment {
        environment_id: String,
        name: String,
    },
    DeleteEnvironment {
        environment_id: String,
        confirmed_name: String,
    },
    DeleteSnapshot {
        environment_id: String,
        snapshot_id: String,
    },
    DiscoverPrograms {
        environment_id: String,
    },
    AddDiscoveredProgram {
        environment_id: String,
        program_id: String,
        revision: String,
        name: String,
        runtime_id: String,
    },
    IgnoreDiscoveredProgram {
        environment_id: String,
        program_id: String,
        ignored: bool,
    },
    ListRuntimes,
    InspectDependencyCatalog {
        index_yaml: String,
        catalog_kind: String,
    },
    InspectDependency {
        manifest_yaml: String,
    },
    ApplyDependencyOverride {
        environment_id: String,
        runtime_id: String,
        manifest_yaml: String,
        step_index: usize,
        #[serde(default)]
        display: DisplayPreference,
    },
    LaunchDependencyStep {
        environment_id: String,
        runtime_id: String,
        manifest_yaml: String,
        step_index: usize,
        local_path: String,
        expected_sha256: String,
        #[serde(default)]
        display: DisplayPreference,
    },
    ConfigurePrefix(crate::prefix_config::PrefixConfigRequest),
    SwitchRunner {
        environment_id: String,
        runtime_id: String,
    },
    ListSnapshots {
        environment_id: String,
    },
    CreateSnapshot {
        environment_id: String,
        name: String,
        #[serde(default)]
        require_reflink: bool,
        #[serde(default)]
        incremental_base: Option<String>,
    },
    RestoreSnapshot {
        environment_id: String,
        snapshot_id: String,
    },
    MigrateRunner {
        environment_id: String,
        runtime_id: String,
    },
    ExportBackup {
        environment_id: String,
        path: String,
    },
    ImportBackup {
        path: String,
        name: String,
    },
    DuplicateEnvironment {
        environment_id: String,
        name: String,
    },
    ExportConfig {
        environment_id: String,
        path: String,
    },
    ImportConfig {
        path: String,
        name: String,
    },
    ImportExternalPrefix {
        path: String,
        name: String,
        confirmed_stopped: bool,
    },
    ListBackupTasks,
    CancelBackupTask {
        task_id: String,
    },
    ListSnapshotTasks,
    CancelSnapshot {
        task_id: String,
    },
    ListComponents,
    CheckCatalogUpdates,
    CheckUpstreamRelease(UpstreamReleaseRequest),
    ListDownloadCache,
    DiscardDownload {
        cache_id: String,
    },
    PauseInstall {
        task_id: String,
    },
    ListComponentStorage,
    RemoveComponent {
        key: ComponentKey,
    },
    SelectDxvk {
        environment_id: String,
        key: Option<ComponentKey>,
    },
    SelectGraphics {
        environment_id: String,
        dxvk_key: Option<ComponentKey>,
        vkd3d_key: Option<ComponentKey>,
    },
    SelectVkd3d {
        environment_id: String,
        key: Option<ComponentKey>,
    },
    SelectGraphicsStack {
        environment_id: String,
        dxvk_key: Option<ComponentKey>,
        vkd3d_key: Option<ComponentKey>,
        nvapi_key: Option<ComponentKey>,
    },
    SelectNvapi {
        environment_id: String,
        key: Option<ComponentKey>,
    },
    RegisterComponent(Box<ComponentManifest>),
    ImportComponent {
        manifest_path: String,
    },
    InstallComponent(InstallRequest),
    InstallPinnedComponent {
        key: ComponentKey,
        expected_sha256: String,
        local_archive: Option<String>,
    },
    ImportLocalRunner(ImportLocalRunnerRequest),
    ListInstallTasks,
    CancelInstall {
        task_id: String,
    },
    SetLaunchSettings {
        environment_id: String,
        settings: crate::launch_settings::LaunchSettings,
        sync: crate::launch_settings::SyncPreference,
        #[serde(default)]
        default_runner: Option<DefaultRunnerPreference>,
    },
    UpdateApplicationSettings {
        application_id: String,
        settings: crate::launch_settings::LaunchSettings,
    },
    ListApplications,
    RegisterApplication {
        name: String,
        launch: LaunchRequest,
    },
    UpdateApplication {
        application_id: String,
        edit: ApplicationEdit,
    },
    RemoveApplication {
        application_id: String,
    },
    LaunchApplication {
        application_id: String,
    },
    WindowsProcesses {
        session_id: String,
    },
    TerminateWindowsProcess {
        session_id: String,
        pid: u32,
        creation_time: String,
    },
    StartSession(LaunchRequest),
    LaunchTool(NativeToolRequest),
    ListSessions,
    PrefixDiagnostics {
        environment_id: String,
    },
    VerifyPrefixRecovery {
        environment_id: String,
    },
    SessionLogs {
        session_id: String,
        #[serde(default)]
        after: u64,
    },
    StopSession {
        session_id: String,
        mode: StopMode,
    },
}
#[derive(Debug, Serialize)]
pub struct Response {
    pub api_version: u32,
    pub id: Option<u64>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    Ok { result: Value },
    Error { error: CellarError },
}
pub struct Core {
    services: Services,
    persistent: bool,
}

impl Core {
    pub fn new(services: Services) -> Self {
        Self {
            services,
            persistent: false,
        }
    }

    pub fn persistent(services: Services) -> Self {
        Self {
            services,
            persistent: true,
        }
    }

    pub fn handle(&self, input: &str) -> Response {
        let parsed = match serde_json::from_str::<Value>(input) {
            Ok(value) => value,
            Err(error) => {
                return Response {
                    api_version: API_VERSION,
                    id: None,
                    outcome: Outcome::Error {
                        error: error.into(),
                    },
                };
            }
        };
        let id = parsed.get("id").and_then(Value::as_u64);
        let result = serde_json::from_value::<Request>(parsed)
            .map_err(|e| CellarError::new("invalid_request", e.to_string()))
            .and_then(|request| {
                if request.api_version != API_VERSION {
                    return Err(CellarError::new(
                        "unsupported_api",
                        format!("Core supports API version {API_VERSION}"),
                    ));
                }
                self.dispatch(request.action)
            });
        Response {
            api_version: API_VERSION,
            id,
            outcome: match result {
                Ok(result) => Outcome::Ok { result },
                Err(error) => Outcome::Error { error },
            },
        }
    }

    pub fn active_sessions(&self) -> bool {
        if self.services.pocketnt.as_ref().is_some_and(|p| p.active()) {
            return true;
        }
        self.services.wine.process.has_active()
            || self.services.wine.components.has_active()
            || self.services.wine.snapshots.has_active()
    }
    fn launch(&self, request: LaunchRequest) -> Result<Value> {
        self.launch_internal(request, None, false, false)
    }
    fn launch_tool(&self, request: NativeToolRequest) -> Result<Value> {
        if matches!(
            request.tool,
            NativeTool::WindowsVersion { .. }
                | NativeTool::DependencyDllOverride { .. }
                | NativeTool::DependencyMsiInstall { .. }
        ) && self
            .services
            .wine
            .process
            .list()?
            .iter()
            .any(|s| s.environment_id == request.environment_id && !s.state.terminal())
        {
            return Err(CellarError::new(
                "environment_busy",
                "Stop running programs before this exclusive Bottle operation",
            ));
        }
        self.launch_internal(
            request.session_request(),
            Some(&request.tool),
            true,
            matches!(
                request.tool,
                NativeTool::DependencyDllOverride { .. }
                    | NativeTool::DependencyMsiInstall { .. }
                    | NativeTool::WindowsVersion { .. }
            ),
        )
    }
    fn launch_internal(
        &self,
        request: LaunchRequest,
        tool: Option<&NativeTool>,
        use_tool_defaults: bool,
        exclusive: bool,
    ) -> Result<Value> {
        let prefix = self.services.wine.storage.prefix(&request.environment_id)?;
        let environment = self
            .services
            .wine
            .storage
            .list()?
            .into_iter()
            .find(|e| e.id == request.environment_id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        // Fast rejection before probing a different runner. The supervisor
        // repeats this check while holding the actual exclusive session lock.
        if environment
            .managed_runtime_id
            .as_ref()
            .is_some_and(|id| id != &request.runtime_id)
        {
            return Err(CellarError::new(
                "runner_locked",
                "This prefix is bound to another managed Wine version; explicitly switch its runner first",
            ));
        }
        let mut plan = if let Some(tool) = tool {
            self.services
                .wine
                .runtime
                .plan_tool(&request, tool, prefix)?
        } else {
            self.services.wine.runtime.plan(&request, prefix)?
        };
        plan.exclusive = exclusive;
        self.services
            .wine
            .display
            .configure(request.display, &mut plan)?;
        if environment.vkd3d.is_some()
            && !environment.dxvk.as_ref().is_some_and(dxvk_supports_vkd3d)
        {
            return Err(CellarError::new(
                "graphics_dependency",
                "VKD3D-Proton requires DXVK 2.1 or newer",
            ));
        }
        if let Some(locked) = environment.dxvk {
            let bundle = self.services.wine.components.resolve_dxvk(&locked.key)?;
            if bundle.locked != locked {
                return Err(CellarError::new(
                    "component_lock_mismatch",
                    "Selected DXVK digest differs from the environment lock",
                ));
            }
            // Apply only to the Windows application, never globally or to
            // unrelated prefixes. Activation itself happens under the session lock.
            plan.launch.environment.insert(
                "WINEDLLOVERRIDES".into(),
                "d3d8,d3d9,d3d10core,d3d11,dxgi=n".into(),
            );
            plan.launch
                .environment
                .insert("DXVK_LOG_PATH".into(), "none".into());
            plan.launch
                .environment
                .insert("DXVK_LOG_LEVEL".into(), "info".into());
            plan.dxvk = Some(bundle);
        }
        if let Some(locked) = environment.vkd3d {
            let bundle = self.services.wine.components.resolve_vkd3d(&locked.key)?;
            if bundle.locked != locked {
                return Err(CellarError::new(
                    "component_lock_mismatch",
                    "Selected VKD3D-Proton digest differs from the environment lock",
                ));
            }
            plan.launch
                .environment
                .entry("WINEDLLOVERRIDES".into())
                .and_modify(|v| v.push_str(";d3d12,d3d12core=n"))
                .or_insert_with(|| "d3d12,d3d12core=n".into());
            plan.launch
                .environment
                .insert("VKD3D_DEBUG".into(), "info".into());
            plan.launch.unset_environment.push("VKD3D_LOG_FILE".into());
            plan.vkd3d = Some(bundle);
        }
        if let Some(locked) = environment.nvapi {
            if !plan
                .dxvk
                .as_ref()
                .is_some_and(|bundle| dxvk_supports_nvapi(&bundle.locked))
            {
                return Err(CellarError::new(
                    "graphics_dependency",
                    "DXVK-NVAPI requires DXVK 2.7 or newer",
                ));
            }
            let bundle = self.services.wine.components.resolve_nvapi(&locked.key)?;
            if bundle.locked != locked {
                return Err(CellarError::new(
                    "component_lock_mismatch",
                    "Selected DXVK-NVAPI digest differs from the environment lock",
                ));
            }
            plan.launch
                .environment
                .entry("WINEDLLOVERRIDES".into())
                .and_modify(|v| v.push_str(";nvapi,nvapi64,nvofapi64=n"))
                .or_insert_with(|| "nvapi,nvapi64,nvofapi64=n".into());
            plan.launch
                .environment
                .insert("DXVK_ENABLE_NVAPI".into(), "1".into());
            plan.launch
                .environment
                .insert("DXVK_NVAPI_LOG_LEVEL".into(), "info".into());
            plan.launch
                .unset_environment
                .push("DXVK_NVAPI_LOG_PATH".into());
            // This integration installs only Windows DLLs, never the optional
            // host Reflex Vulkan layer nor vendor driver libraries.
            plan.nvapi = Some(bundle);
        }
        // Configuration/recovery tools must remain usable even if a custom
        // application directory or DLL rule is no longer valid. Keep the
        // prefix-wide synchronization and managed graphics selection.
        let tool_defaults = crate::launch_settings::LaunchSettings::default();
        let defaults = if use_tool_defaults {
            &tool_defaults
        } else {
            &environment.launch_settings
        };
        crate::launch_settings::apply(
            &mut plan,
            defaults,
            &request.launch_settings,
            environment.sync,
        )?;
        self.services.wine.runtime.configure_game_tools(
            defaults,
            &request.launch_settings,
            &mut plan,
        )?;
        Ok(json!(self.services.wine.process.start(request, plan)?))
    }
    fn pocketnt(&self) -> Result<&dyn crate::engines::pocketnt::PocketNtService> {
        self.services
            .pocketnt
            .as_deref()
            .ok_or_else(|| CellarError::new("unsupported", "PocketNT is unavailable"))
    }
    fn dispatch(&self, action: Action) -> Result<Value> {
        // Resolve installed packages and publish all new references under one
        // cross-process shared gate. Worker-level guards extend this through
        // asynchronous install/snapshot/backup publication.
        let _usage_guard = if matches!(
            &action,
            Action::ConfigurePrefix(_)
                | Action::StartSession(_)
                | Action::LaunchTool(_)
                | Action::LaunchDependencyStep { .. }
                | Action::ApplyDependencyOverride { .. }
                | Action::LaunchApplication { .. }
                | Action::SwitchRunner { .. }
                | Action::VerifyPrefixRecovery { .. }
                | Action::PrefixDiagnostics { .. }
                | Action::ListSnapshots { .. }
                | Action::SelectDxvk { .. }
                | Action::SelectGraphics { .. }
                | Action::SelectVkd3d { .. }
                | Action::SelectNvapi { .. }
                | Action::SelectGraphicsStack { .. }
                | Action::CreateEnvironment { .. }
                | Action::RenameEnvironment { .. }
                | Action::SetLaunchSettings { .. }
                | Action::UpdateApplicationSettings { .. }
                | Action::UpdateApplication { .. }
                | Action::RegisterApplication { .. }
                | Action::DiscoverPrograms { .. }
                | Action::AddDiscoveredProgram { .. }
                | Action::IgnoreDiscoveredProgram { .. }
                | Action::RemoveApplication { .. }
                | Action::CreateSnapshot { .. }
                | Action::RestoreSnapshot { .. }
                | Action::MigrateRunner { .. }
        ) {
            Some(self.services.wine.components.usage_guard()?)
        } else {
            None
        };
        Ok(match action {
            Action::ListEngines => json!(self.services.engines()),
            Action::InspectDependencyCatalog {
                index_yaml,
                catalog_kind,
            } => json!(crate::dependency::inspect_catalog(
                &index_yaml,
                &catalog_kind
            )?),
            Action::InspectDependency { manifest_yaml } => {
                json!(crate::dependency::inspect(&manifest_yaml)?)
            }
            Action::ApplyDependencyOverride {
                environment_id,
                runtime_id,
                manifest_yaml,
                step_index,
                display,
            } => {
                if self.services.host.platform().0 != "linux" {
                    return Err(CellarError::new(
                        "unsupported",
                        "Local dependency installation is currently Linux-only",
                    ));
                }
                let manifest = crate::dependency::inspect(&manifest_yaml)?;
                let step = manifest.steps.get(step_index).ok_or_else(|| {
                    CellarError::new("invalid_dependency_step", "Unknown installation step")
                })?;
                if !step.supported || step.kind != "override_dll" {
                    return Err(CellarError::new(
                        "unsupported_dependency_step",
                        "Selected step is not a supported DLL override",
                    ));
                }
                let prefix = self.services.wine.storage.prefix(&environment_id)?;
                crate::dependency::check_architecture(step, &prefix)?;
                self.launch_tool(NativeToolRequest {
                    environment_id,
                    runtime_id,
                    display,
                    wine_debug: None,
                    tool: NativeTool::DependencyDllOverride {
                        dll_name: step.dll_name.clone().ok_or_else(|| {
                            CellarError::new("invalid_dependency_step", "Missing DLL name")
                        })?,
                        dll_mode: step.dll_mode.clone().ok_or_else(|| {
                            CellarError::new("invalid_dependency_step", "Missing DLL mode")
                        })?,
                    },
                })?
            }
            Action::LaunchDependencyStep {
                environment_id,
                runtime_id,
                manifest_yaml,
                step_index,
                local_path,
                expected_sha256,
                display,
            } => {
                if self.services.host.platform().0 != "linux" {
                    return Err(CellarError::new(
                        "unsupported",
                        "Local dependency installation is currently Linux-only",
                    ));
                }
                let manifest = crate::dependency::inspect(&manifest_yaml)?;
                let step = manifest.steps.get(step_index).ok_or_else(|| {
                    CellarError::new("invalid_dependency_step", "Unknown installation step")
                })?;
                if self
                    .services
                    .wine
                    .process
                    .list()?
                    .iter()
                    .any(|s| s.environment_id == environment_id && !s.state.terminal())
                {
                    return Err(CellarError::new(
                        "environment_busy",
                        "Stop running programs before installing dependencies",
                    ));
                }
                let prefix = self.services.wine.storage.prefix(&environment_id)?;
                let path = crate::dependency::stage(step, &prefix, &local_path, &expected_sha256)?;
                let result = if step.kind == "install_msi" {
                    self.launch_tool(NativeToolRequest {
                        environment_id,
                        runtime_id,
                        display,
                        wine_debug: None,
                        tool: NativeTool::DependencyMsiInstall {
                            path: path.to_string_lossy().into_owned(),
                            arguments: step.arguments.clone(),
                        },
                    })
                } else {
                    self.launch_internal(
                        LaunchRequest {
                            environment_id,
                            runtime_id,
                            executable: path.to_string_lossy().into_owned(),
                            arguments: step.arguments.clone(),
                            wine_debug: None,
                            display,
                            launch_settings: Default::default(),
                        },
                        None,
                        true,
                        true,
                    )
                };
                if result.is_err()
                    && let Some(directory) = path.parent()
                {
                    let _ = std::fs::remove_dir_all(directory);
                }
                result?
            }

            Action::PocketntOverview => json!(self.pocketnt()?.overview()?),
            Action::PocketntCreate { name } => json!(self.pocketnt()?.create(&name)?),
            Action::PocketntDelete {
                bottle_id,
                confirmed_name,
            } => {
                self.pocketnt()?.delete(&bottle_id, &confirmed_name)?;
                json!(null)
            }
            Action::PocketntInstall { local_archive } => {
                self.pocketnt()?.install(local_archive.as_deref())?;
                json!(self.pocketnt()?.overview()?)
            }
            Action::PocketntLaunch {
                bottle_id,
                mode,
                executable,
                arguments,
            } => {
                self.pocketnt()?.launch(
                    &bottle_id,
                    crate::engines::pocketnt::LaunchMode::try_from(mode.as_str())?,
                    executable.as_deref(),
                    &arguments,
                )?;
                json!(self.pocketnt()?.overview()?)
            }
            Action::PocketntLogs { bottle_id } => json!(self.pocketnt()?.logs(&bottle_id)?),
            Action::Hello => {
                let (platform, architecture) = self.services.host.platform();
                let mut capabilities = vec![
                    Capability::new(
                        Feature::DependencyInstall,
                        platform == "linux",
                        "Bottles-format catalog inspection and explicitly selected verified local Wine installer steps",
                    ),
                    Capability::new(
                        Feature::PocketNtEngine,
                        self.services.pocketnt.is_some(),
                        "Independent PocketNT runtime provider (Alpha); initialization and availability are separate",
                    ),
                    Capability::new(
                        Feature::RuntimeDiscovery,
                        true,
                        "Discover host Wine and verified installed runner versions (not yet launched)",
                    ),
                    self.services.wine.storage.prefix_capability(),
                    self.services.wine.process.diagnostics_capability(),
                    Capability::new(
                        Feature::RunnerMigration,
                        self.services.wine.snapshots.migration_available(),
                        "Isolated managed Wine version migration (Linux bubblewrap required)",
                    ),
                    Capability::new(
                        Feature::Snapshots,
                        self.services.wine.snapshots.available(),
                        "Stopped-prefix verified snapshots and retained recovery copies",
                    ),
                    Capability::new(
                        Feature::ProgramDiscovery,
                        self.services.wine.storage.program_discovery_available(),
                        "Explicit Start Menu shortcut discovery; no automatic launch",
                    ),
                    Capability::new(
                        Feature::ManagedDeletion,
                        self.services.wine.snapshots.deletion_available(),
                        "Explicit stopped-prefix and internal snapshot deletion",
                    ),
                    Capability::new(
                        Feature::PortableBackups,
                        self.services.wine.snapshots.available(),
                        "Local portable environment archive export and import",
                    ),
                ];
                capabilities.extend(self.services.wine.display.capabilities());
                capabilities.extend(self.services.wine.runtime.game_tool_capabilities());
                capabilities.extend([
                    self.services.input.capability(),
                    self.services.audio.capability(),
                    self.services.wine.process.capability(),
                    if self.persistent {
                        Capability::new(
                            Feature::Lifecycle,
                            true,
                            "Reconnect to the same per-user session manager while it remains alive",
                        )
                    } else {
                        self.services.lifecycle.capability()
                    },
                ]);
                json!(HostInfo {
                    platform: platform.into(),
                    architecture: architecture.into(),
                    capabilities
                })
            }
            Action::DiscoverPrograms { environment_id } => {
                json!(
                    self.services
                        .wine
                        .storage
                        .discover_programs(&environment_id)?
                )
            }
            Action::AddDiscoveredProgram {
                environment_id,
                program_id,
                revision,
                name,
                runtime_id,
            } => {
                if !self
                    .services
                    .wine
                    .runtime
                    .discover()?
                    .iter()
                    .any(|runtime| runtime.id == runtime_id)
                {
                    return Err(CellarError::new(
                        "runtime_not_found",
                        "Choose an available Wine runtime",
                    ));
                }
                json!(self.services.wine.storage.add_discovered_program(
                    &environment_id,
                    &program_id,
                    &revision,
                    &name,
                    &runtime_id
                )?)
            }
            Action::IgnoreDiscoveredProgram {
                environment_id,
                program_id,
                ignored,
            } => {
                self.services.wine.storage.ignore_discovered_program(
                    &environment_id,
                    &program_id,
                    ignored,
                )?;
                json!(true)
            }
            Action::ListRuntimes => json!(self.services.wine.runtime.discover()?),
            Action::ConfigurePrefix(request) => {
                let prefix = self.services.wine.storage.prefix(&request.environment_id)?;
                json!(self.services.wine.runtime.configure_prefix(
                    &prefix,
                    &request.runtime_id,
                    &request.operation
                )?)
            }
            Action::SwitchRunner {
                environment_id,
                runtime_id,
            } => {
                let prefix = self.services.wine.storage.prefix(&environment_id)?;
                self.services
                    .wine
                    .runtime
                    .switch_runner(&prefix, &runtime_id)?;
                json!(
                    self.services
                        .wine
                        .storage
                        .list()?
                        .into_iter()
                        .find(|e| e.id == environment_id)
                        .ok_or_else(|| CellarError::new(
                            "environment_not_found",
                            "Unknown environment"
                        ))?
                )
            }
            Action::DeleteEnvironment {
                environment_id,
                confirmed_name,
            } => {
                self.services
                    .wine
                    .snapshots
                    .delete_environment(&environment_id, &confirmed_name)?;
                json!(true)
            }
            Action::DeleteSnapshot {
                environment_id,
                snapshot_id,
            } => {
                self.services
                    .wine
                    .snapshots
                    .delete_snapshot(&environment_id, &snapshot_id)?;
                json!(true)
            }
            Action::ListSnapshots { environment_id } => {
                json!(self.services.wine.snapshots.list(&environment_id)?)
            }
            Action::CreateSnapshot {
                environment_id,
                name,
                require_reflink,
                incremental_base,
            } => {
                if let Some(base) = incremental_base {
                    if require_reflink {
                        return Err(CellarError::new(
                            "invalid_snapshot",
                            "Choose either strict reflink or an incremental snapshot base",
                        ));
                    }
                    json!(self.services.wine.snapshots.create_incremental(
                        &environment_id,
                        &name,
                        &base
                    )?)
                } else if require_reflink {
                    json!(
                        self.services
                            .wine
                            .snapshots
                            .create_cow(&environment_id, &name)?
                    )
                } else {
                    json!(
                        self.services
                            .wine
                            .snapshots
                            .create(&environment_id, &name)?
                    )
                }
            }
            Action::RestoreSnapshot {
                environment_id,
                snapshot_id,
            } => json!(
                self.services
                    .wine
                    .snapshots
                    .restore(&environment_id, &snapshot_id)?
            ),
            Action::MigrateRunner {
                environment_id,
                runtime_id,
            } => json!(
                self.services
                    .wine
                    .snapshots
                    .migrate(&environment_id, &runtime_id)?
            ),
            Action::ExportBackup {
                environment_id,
                path,
            } => json!(
                self.services
                    .wine
                    .snapshots
                    .export_backup(&environment_id, &path)?
            ),
            Action::ImportBackup { path, name } => {
                json!(self.services.wine.snapshots.import_backup(&path, &name)?)
            }
            Action::DuplicateEnvironment {
                environment_id,
                name,
            } => json!(
                self.services
                    .wine
                    .snapshots
                    .duplicate_environment(&environment_id, &name)?
            ),
            Action::ExportConfig {
                environment_id,
                path,
            } => json!(
                self.services
                    .wine
                    .snapshots
                    .export_config(&environment_id, &path)?
            ),
            Action::ImportConfig { path, name } => {
                json!(self.services.wine.snapshots.import_config(&path, &name)?)
            }
            Action::ImportExternalPrefix {
                path,
                name,
                confirmed_stopped,
            } => json!(self.services.wine.snapshots.import_external_prefix(
                &path,
                &name,
                confirmed_stopped
            )?),
            Action::ListBackupTasks => json!(self.services.wine.snapshots.backup_tasks()?),
            Action::CancelBackupTask { task_id } => {
                json!(self.services.wine.snapshots.cancel_backup(&task_id)?)
            }
            Action::ListSnapshotTasks => json!(self.services.wine.snapshots.tasks()?),
            Action::CancelSnapshot { task_id } => {
                json!(self.services.wine.snapshots.cancel(&task_id)?)
            }
            Action::ListComponents => json!(self.services.wine.components.catalog()?),
            Action::CheckCatalogUpdates => {
                json!(self.services.wine.components.check_catalog_updates()?)
            }
            Action::CheckUpstreamRelease(request) => {
                json!(
                    self.services
                        .wine
                        .components
                        .check_upstream_release(request.provider)?
                )
            }
            Action::ListDownloadCache => json!(self.services.wine.components.download_cache()?),
            Action::DiscardDownload { cache_id } => {
                self.services.wine.components.discard_download(&cache_id)?;
                json!(true)
            }
            Action::PauseInstall { task_id } => {
                json!(self.services.wine.components.pause(&task_id)?)
            }
            Action::ListComponentStorage => json!(self.services.wine.components.storage()?),
            Action::RemoveComponent { key } => {
                if self.services.wine.process.has_active()
                    || self.services.wine.snapshots.has_active()
                    || self.services.wine.components.has_active()
                {
                    return Err(CellarError::new(
                        "component_busy",
                        "End active Wine environments and wait for component/snapshot tasks to finish before removing a component",
                    ));
                }
                json!(self.services.wine.components.remove(&key)?)
            }
            Action::SelectDxvk {
                environment_id,
                key,
            } => {
                let lock = match key {
                    Some(key) => Some(self.services.wine.components.resolve_dxvk(&key)?.locked),
                    None => None,
                };
                json!(self.services.wine.storage.set_dxvk(&environment_id, lock)?)
            }
            Action::SelectGraphics {
                environment_id,
                dxvk_key,
                vkd3d_key,
            } => {
                let dxvk = dxvk_key
                    .map(|k| {
                        self.services
                            .wine
                            .components
                            .resolve_dxvk(&k)
                            .map(|b| b.locked)
                    })
                    .transpose()?;
                let vkd3d = vkd3d_key
                    .map(|k| {
                        self.services
                            .wine
                            .components
                            .resolve_vkd3d(&k)
                            .map(|b| b.locked)
                    })
                    .transpose()?;
                json!(
                    self.services
                        .wine
                        .storage
                        .set_graphics(&environment_id, dxvk, vkd3d)?
                )
            }
            Action::SelectVkd3d {
                environment_id,
                key,
            } => {
                let lock = match key {
                    Some(key) => Some(self.services.wine.components.resolve_vkd3d(&key)?.locked),
                    None => None,
                };
                json!(
                    self.services
                        .wine
                        .storage
                        .set_vkd3d(&environment_id, lock)?
                )
            }
            Action::SelectGraphicsStack {
                environment_id,
                dxvk_key,
                vkd3d_key,
                nvapi_key,
            } => {
                let dxvk = dxvk_key
                    .map(|k| {
                        self.services
                            .wine
                            .components
                            .resolve_dxvk(&k)
                            .map(|b| b.locked)
                    })
                    .transpose()?;
                let vkd3d = vkd3d_key
                    .map(|k| {
                        self.services
                            .wine
                            .components
                            .resolve_vkd3d(&k)
                            .map(|b| b.locked)
                    })
                    .transpose()?;
                let nvapi = nvapi_key
                    .map(|k| {
                        self.services
                            .wine
                            .components
                            .resolve_nvapi(&k)
                            .map(|b| b.locked)
                    })
                    .transpose()?;
                json!(self.services.wine.storage.set_graphics_stack(
                    &environment_id,
                    dxvk,
                    vkd3d,
                    nvapi
                )?)
            }
            Action::SelectNvapi {
                environment_id,
                key,
            } => {
                let lock = match key {
                    Some(key) => Some(self.services.wine.components.resolve_nvapi(&key)?.locked),
                    None => None,
                };
                json!(
                    self.services
                        .wine
                        .storage
                        .set_nvapi(&environment_id, lock)?
                )
            }
            Action::RegisterComponent(manifest) => {
                json!(self.services.wine.components.register(*manifest)?)
            }
            Action::ImportComponent { manifest_path } => {
                json!(self.services.wine.components.import(&manifest_path)?)
            }
            Action::InstallComponent(request) => {
                json!(self.services.wine.components.install(request)?)
            }
            Action::InstallPinnedComponent {
                key,
                expected_sha256,
                local_archive,
            } => json!(
                self.services
                    .wine
                    .components
                    .install_pinned(InstallRequest { key, local_archive }, &expected_sha256)?
            ),
            Action::ImportLocalRunner(request) => {
                json!(self.services.wine.components.import_local_runner(request)?)
            }
            Action::ListInstallTasks => json!(self.services.wine.components.tasks()?),
            Action::CancelInstall { task_id } => {
                json!(self.services.wine.components.cancel(&task_id)?)
            }
            Action::StartSession(request) => self.launch(request)?,
            Action::SetLaunchSettings {
                environment_id,
                settings,
                sync,
                default_runner,
            } => {
                if let Some(id) = default_runner.as_ref().and_then(|p| p.runtime_id.as_ref())
                    && !self
                        .services
                        .wine
                        .runtime
                        .discover()?
                        .iter()
                        .any(|r| &r.id == id)
                {
                    return Err(CellarError::new(
                        "invalid_runtime",
                        "Selected Wine runner is unavailable",
                    ));
                }
                json!(self.services.wine.storage.set_launch_settings(
                    &environment_id,
                    settings,
                    sync,
                    default_runner
                )?)
            }
            Action::UpdateApplicationSettings {
                application_id,
                settings,
            } => json!(
                self.services
                    .wine
                    .storage
                    .update_application_settings(&application_id, settings)?
            ),
            Action::LaunchTool(request) => self.launch_tool(request)?,
            Action::ListApplications => json!(self.services.wine.storage.applications()?),
            Action::RegisterApplication { name, launch } => {
                json!(
                    self.services
                        .wine
                        .storage
                        .register_application(&name, launch)?
                )
            }
            Action::UpdateApplication {
                application_id,
                edit,
            } => {
                json!(
                    self.services
                        .wine
                        .storage
                        .update_application(&application_id, edit)?
                )
            }
            Action::RemoveApplication { application_id } => {
                self.services
                    .wine
                    .storage
                    .remove_application(&application_id)?;
                json!(true)
            }
            Action::LaunchApplication { application_id } => {
                let app = self
                    .services
                    .wine
                    .storage
                    .applications()?
                    .into_iter()
                    .find(|a| a.id == application_id)
                    .ok_or_else(|| {
                        CellarError::new("application_not_found", "Unknown application shortcut")
                    })?;
                let mut request = app.launch;
                // Once a prefix is bound, all its shortcuts follow the current
                // binding, including system-Wine shortcuts created while it was
                // still fresh. Direct StartSession requests remain strict.
                if let Some(bound) = self
                    .services
                    .wine
                    .storage
                    .list()?
                    .into_iter()
                    .find(|e| e.id == request.environment_id)
                    .and_then(|e| e.managed_runtime_id)
                {
                    request.runtime_id = bound;
                }
                self.launch(request)?
            }
            Action::WindowsProcesses { session_id } => {
                json!(self.services.wine.process.windows_processes(&session_id)?)
            }
            Action::TerminateWindowsProcess {
                session_id,
                pid,
                creation_time,
            } => {
                self.services.wine.process.terminate_windows_process(
                    &session_id,
                    pid,
                    &creation_time,
                )?;
                json!(true)
            }
            Action::ListSessions => json!(self.services.wine.process.list()?),
            Action::PrefixDiagnostics { environment_id } => {
                let prefix = self.services.wine.storage.prefix(&environment_id)?;
                json!(self.services.wine.runtime.prefix_diagnostics(&prefix)?)
            }
            Action::VerifyPrefixRecovery { environment_id } => {
                let prefix = self.services.wine.storage.prefix(&environment_id)?;
                json!(self.services.wine.runtime.verify_prefix_recovery(&prefix)?)
            }
            Action::SessionLogs { session_id, after } => {
                json!(self.services.wine.process.logs(&session_id, after)?)
            }
            Action::StopSession { session_id, mode } => {
                json!(self.services.wine.process.stop(&session_id, mode)?)
            }
            Action::RenameEnvironment {
                environment_id,
                name,
            } => {
                json!(
                    self.services
                        .wine
                        .storage
                        .rename_environment(&environment_id, &name)?
                )
            }
            Action::ListEnvironments => json!(self.services.wine.storage.list()?),
            Action::CreateEnvironment { name, template } => {
                json!(self.services.wine.storage.create(&name, template)?)
            }
        })
    }
}
