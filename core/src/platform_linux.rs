// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    components::ComponentService,
    contracts::*,
    domain::*,
    launch::{CommandSpec, DisplayScope, SessionPlan},
    process_linux::LinuxProcesses,
    storage::JsonStorage,
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

/// Keep managed runner helpers ahead of unrelated system Wine binaries.
/// Absolute host PATH entries remain available for ordinary runtime tools.
fn managed_path(wine: &Path, host: Option<&str>) -> Option<String> {
    let bin = wine.parent()?.to_str()?;
    if !bin.starts_with('/') || bin.contains(':') {
        return None;
    }
    let mut paths = vec![bin];
    for entry in host.unwrap_or("/usr/local/bin:/usr/bin:/bin").split(':') {
        if entry.starts_with('/') && !paths.contains(&entry) {
            paths.push(entry);
        }
    }
    Some(paths.join(":"))
}

struct LinuxRuntime {
    root: PathBuf,
}
impl LinuxRuntime {
    fn check_server_stopped(prefix: &Path, server: PathBuf, managed: bool) -> Result<()> {
        let mut environment = BTreeMap::from([(
            "WINEPREFIX".into(),
            prefix
                .to_str()
                .ok_or_else(|| CellarError::new("invalid_prefix", "Prefix path must be UTF-8"))?
                .into(),
        )]);
        if managed && let Some(path) = managed_path(&server, std::env::var("PATH").ok().as_deref())
        {
            environment.insert("PATH".into(), path);
        }
        let spec = CommandSpec {
            program: server,
            args: vec!["-w".into()],
            environment,
            unset_environment: [
                "WINELOADER",
                "WINESERVER",
                "WINEDLLPATH",
                "WINEARCH",
                "WINELOADERNOEXEC",
                "LD_PRELOAD",
                "LD_LIBRARY_PATH",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            working_directory: Some(prefix.to_path_buf()),
        };
        crate::process_linux::preflight(&spec)
    }
    fn resolve_pair(&self, runtime_id: &str) -> Result<(PathBuf, PathBuf)> {
        let pair = self.resolve_pair_unprobed(runtime_id)?;
        if runtime_id.starts_with("managed-") {
            probe_version(&pair.0)?;
            probe_version(&pair.1)?;
        }
        Ok(pair)
    }
    fn resolve_pair_unprobed(&self, runtime_id: &str) -> Result<(PathBuf, PathBuf)> {
        let managed = runtime_id.starts_with("managed-");
        let runtime = if managed {
            crate::component_store::ComponentManager::new(self.root.clone())
                .resolve_runner(runtime_id)?
        } else {
            system_runtimes()
                .into_iter()
                .find(|r| r.id == runtime_id)
                .ok_or_else(|| {
                    CellarError::new("runtime_not_found", "Selected Wine runtime is not on PATH")
                })?
        };
        let wine = PathBuf::from(&runtime.executable);
        // Discovery and launch share the same pair check. A loader on
        // PATH without a sibling server is not a usable runtime.
        let server = matching_server(&wine).ok_or_else(|| {
            CellarError::new(
                "runtime_incomplete",
                "Matching wineserver was not found next to the selected Wine executable",
            )
        })?;
        Ok((wine, server))
    }
}
impl RuntimeService for LinuxRuntime {
    fn configure_prefix(
        &self,
        prefix: &Path,
        runtime: &str,
        operation: &crate::prefix_config::PrefixConfigOperation,
    ) -> Result<crate::prefix_config::PrefixConfiguration> {
        let _lock = crate::prefix_lock::acquire(prefix)?;
        let parent = prefix
            .parent()
            .ok_or_else(|| CellarError::new("invalid_prefix", "Prefix has no parent"))?;
        if fs::symlink_metadata(parent.join(".session-active")).is_ok() {
            return Err(CellarError::new(
                "recovery_required",
                "Resolve the interrupted session in Prefix diagnostics before changing configuration",
            ));
        }
        let binding = crate::runner_binding::read(parent)?;
        if binding.as_ref().is_some_and(|id| id != runtime)
            || binding.is_none() && runtime.starts_with("managed-")
        {
            return Err(CellarError::new(
                "runner_locked",
                "Choose the Wine runner already used to initialize this prefix",
            ));
        }
        crate::prefix_config_linux::initialized(prefix)?;
        self.check_stopped(prefix, Some(runtime))?;
        crate::prefix_config_linux::apply(prefix, operation)
    }
    fn game_tool_capabilities(&self) -> Vec<Capability> {
        crate::game_tools::HostGameTools::discover().capabilities()
    }
    fn configure_game_tools(
        &self,
        defaults: &crate::launch_settings::LaunchSettings,
        overrides: &crate::launch_settings::LaunchSettings,
        plan: &mut SessionPlan,
    ) -> Result<()> {
        crate::game_tools::HostGameTools::discover().configure_advanced(defaults, overrides, plan)
    }
    fn switch_runner(&self, prefix: &Path, target: &str) -> Result<()> {
        let _lock = crate::prefix_lock::acquire(prefix)?;
        let parent = prefix
            .parent()
            .ok_or_else(|| CellarError::new("invalid_prefix", "Prefix has no parent"))?;
        let current = crate::runner_binding::read(parent)?.ok_or_else(|| {
            CellarError::new(
                "runner_mismatch",
                "Select Wine on first launch to bind a fresh environment",
            )
        })?;
        if current == target {
            return Ok(());
        }
        if fs::symlink_metadata(parent.join(".session-active")).is_ok() {
            return Err(CellarError::new(
                "recovery_required",
                "Resolve the interrupted Wine session in Prefix diagnostics before switching runners",
            ));
        }
        self.validate_managed(target)?;
        // A broken/missing current loader must not prevent switching back.
        // Still require no active manager session or external wineserver.
        if let Err(e) = self.check_stopped(prefix, Some(&current)) {
            if e.code == "environment_busy" {
                return Err(e);
            }
            self.check_stopped(prefix, Some(target))?;
        }
        crate::runner_binding::switch_direct(parent, &current, target)
    }

    fn migration_available(&self) -> bool {
        crate::runner_migration_linux::sandbox().is_some()
    }

    fn validate_managed(&self, runtime_id: &str) -> Result<()> {
        if !runtime_id.starts_with("managed-") {
            return Err(CellarError::new(
                "unsupported_runner",
                "Select an installed managed Wine runner",
            ));
        }
        self.resolve_pair(runtime_id)?;
        Ok(())
    }

    fn migrate_copy(
        &self,
        live: &Path,
        staged: &Path,
        source: &str,
        target: &str,
        check: &dyn Fn() -> Result<()>,
    ) -> Result<()> {
        if !source.starts_with("managed-") || !target.starts_with("managed-") || source == target {
            return Err(CellarError::new(
                "unsupported_runner",
                "Migration requires different managed Wine versions",
            ));
        }
        let (old_wine, _) = self.resolve_pair(source)?;
        check()?;
        let (new_wine, new_server) = self.resolve_pair(target)?;
        crate::runner_migration_linux::migrate(
            live,
            staged,
            &old_wine,
            &new_wine,
            &new_server,
            check,
        )
    }

    fn discover(&self) -> Result<Vec<Runtime>> {
        let mut runtimes = system_runtimes();
        runtimes.extend(
            crate::component_store::ComponentManager::new(self.root.clone()).managed_runtimes()?,
        );
        Ok(runtimes)
    }

    fn check_stopped(&self, prefix: &Path, managed_id: Option<&str>) -> Result<()> {
        let chosen = match managed_id {
            Some(id) => id.to_owned(),
            None => system_runtimes()
                .first()
                .map(|r| r.id.clone())
                .ok_or_else(|| {
                    CellarError::new(
                        "runtime_not_found",
                        "System Wine is required to check this prefix",
                    )
                })?,
        };
        let (_, server) = self.resolve_pair_unprobed(&chosen)?;
        Self::check_server_stopped(prefix, server, chosen.starts_with("managed-"))
    }
    fn prefix_diagnostics(&self, prefix: &Path) -> Result<PrefixDiagnostics> {
        crate::prefix_diagnostics::inspect(prefix)
    }
    fn verify_prefix_recovery(&self, prefix: &Path) -> Result<PrefixDiagnostics> {
        crate::prefix_diagnostics::recover(prefix, |runtime, identity| {
            let (_, server) = self.resolve_pair_unprobed(runtime)?;
            if !identity.matches(&server)? {
                return Err(CellarError::new(
                    "recovery_required",
                    "Recorded wineserver identity no longer matches the selected runtime",
                ));
            }
            Self::check_server_stopped(prefix, server, runtime.starts_with("managed-"))
        })
    }

    fn plan(&self, request: &LaunchRequest, prefix: PathBuf) -> Result<SessionPlan> {
        let executable = PathBuf::from(&request.executable);
        if !executable.is_absolute()
            || !executable.is_file()
            || !executable
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            return Err(CellarError::new(
                "invalid_executable",
                "Select an existing absolute .exe path",
            ));
        }
        let executable = executable.canonicalize()?;
        let mut magic = [0u8; 2];
        File::open(&executable)?
            .read_exact(&mut magic)
            .map_err(|_| CellarError::new("invalid_executable", "Executable is too short"))?;
        if &magic != b"MZ" {
            return Err(CellarError::new(
                "invalid_executable",
                "File is not a Windows executable (missing MZ header)",
            ));
        }
        if request.arguments.len() > 128
            || request
                .arguments
                .iter()
                .any(|a| a.len() > 8192 || a.contains('\0'))
        {
            return Err(CellarError::new(
                "invalid_arguments",
                "Argument limit exceeded or NUL encountered",
            ));
        }
        let exe = executable.to_str().ok_or_else(|| {
            CellarError::new("invalid_executable", "Executable path must be UTF-8")
        })?;
        let mut arguments = vec![exe.to_owned()];
        arguments.extend(request.arguments.clone());
        let cwd = executable.parent().map(Path::to_path_buf);
        self.plan_command(request, prefix, arguments, cwd)
    }

    fn plan_tool(
        &self,
        request: &LaunchRequest,
        tool: &crate::native_tools::NativeTool,
        prefix: PathBuf,
    ) -> Result<SessionPlan> {
        let (arguments, cwd) = tool.command(&prefix)?;
        self.plan_command(request, prefix, arguments, Some(cwd))
    }
}

impl LinuxRuntime {
    fn plan_command(
        &self,
        request: &LaunchRequest,
        prefix: PathBuf,
        arguments: Vec<String>,
        cwd: Option<PathBuf>,
    ) -> Result<SessionPlan> {
        let managed = request.runtime_id.starts_with("managed-");
        let (wine, server) = self.resolve_pair(&request.runtime_id)?;
        if request
            .wine_debug
            .as_ref()
            .is_some_and(|d| d.len() > 512 || d.contains('\0') || d.contains('\n'))
        {
            return Err(CellarError::new(
                "invalid_debug",
                "Invalid WINEDEBUG configuration",
            ));
        }
        let prefix_str = prefix
            .to_str()
            .ok_or_else(|| CellarError::new("invalid_prefix", "Prefix path must be UTF-8"))?;
        let server_str = server
            .to_str()
            .ok_or_else(|| CellarError::new("invalid_runtime", "Server path must be UTF-8"))?;
        let mut env = BTreeMap::from([
            ("WINEPREFIX".into(), prefix_str.into()),
            ("WINESERVER".into(), server_str.into()),
            (
                "WINEDEBUG".into(),
                request
                    .wine_debug
                    .clone()
                    .unwrap_or_else(|| "fixme-all".into()),
            ),
            // Prevent Wine from requesting interactive Mono/Gecko installation during bootstrap.
            ("WINEDLLOVERRIDES".into(), "mscoree,mshtml=".into()),
        ]);
        // Apply the bootstrap DLL overrides only while initializing. Programs may
        // legitimately rely on Mono/Gecko installed by the user.
        // Some distributions expose the 64-bit Wine loader directly rather
        // than through a wrapper. Match the real binary as Debian's wrapper does.
        if let Ok(real) = wine.canonicalize()
            && real.file_name().is_some_and(|name| name == "wine64")
            && let Some(loader) = real.to_str()
        {
            env.insert("WINELOADER".into(), loader.into());
        }
        let mut unset_environment = vec![];
        if managed {
            let loader = wine
                .to_str()
                .ok_or_else(|| CellarError::new("invalid_runtime", "Loader path must be UTF-8"))?;
            env.insert("WINELOADER".into(), loader.into());
            if let Some(path) = managed_path(&wine, std::env::var("PATH").ok().as_deref()) {
                env.insert("PATH".into(), path);
            }
            unset_environment.extend(
                [
                    "WINEDLLPATH",
                    "WINEARCH",
                    "WINELOADERNOEXEC",
                    "LD_PRELOAD",
                    "LD_LIBRARY_PATH",
                ]
                .into_iter()
                .map(str::to_owned),
            );
        }
        let init_env = env.clone();
        env.remove("WINEDLLOVERRIDES");
        let build =
            |program: PathBuf, args: Vec<String>, working_directory: Option<PathBuf>| CommandSpec {
                program,
                args,
                environment: env.clone(),
                unset_environment: unset_environment.clone(),
                working_directory,
            };
        let init = CommandSpec {
            program: wine.clone(),
            args: vec!["wineboot.exe".into(), "--init".into()],
            environment: init_env,
            unset_environment: unset_environment.clone(),
            working_directory: Some(prefix.clone()),
        };
        // Initialization is selected again by the supervisor after acquiring
        // the prefix lock, rather than trusting a stale registry check.
        let probe = if std::env::consts::ARCH == "x86_64" {
            std::env::var_os("WINE_CELLAR_WINPROBE")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::current_exe().ok().and_then(|path| {
                        path.parent()
                            .map(|dir| dir.join("wine-cellar-winprobe.exe"))
                    })
                })
                .filter(|path| path.is_absolute() && path.is_file())
                .and_then(|path| {
                    path.to_str()
                        .map(|p| build(wine.clone(), vec![p.to_owned()], Some(prefix.clone())))
                })
        } else {
            None
        };
        let plan = SessionPlan {
            exclusive: false,
            display_scope: DisplayScope::Headless,
            pre_launch: None,
            post_launch: None,
            prefix: prefix.clone(),
            windows_probe: probe,
            dxvk: None,
            vkd3d: None,
            nvapi: None,
            init: Some(init),
            launch: build(wine.clone(), arguments, cwd),
            wait: build(server.clone(), vec!["-w".into()], Some(prefix.clone())),
            graceful_stop: build(
                wine,
                vec!["wineboot.exe".into(), "--end-session".into()],
                Some(prefix.clone()),
            ),
            force_stop: build(server, vec!["-k".into()], Some(prefix)),
        };
        Ok(plan)
    }
}

fn probe_version(program: &Path) -> Result<()> {
    use std::{
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    let mut command = Command::new(program);
    if let Some(path) = managed_path(program, std::env::var("PATH").ok().as_deref()) {
        command.env("PATH", path);
    }
    let mut child = command
        .arg("--version")
        .env_remove("WINEPREFIX")
        .env_remove("WINESERVER")
        .env_remove("WINELOADER")
        .env_remove("WINEDLLPATH")
        .env_remove("WINEARCH")
        .env_remove("WINELOADERNOEXEC")
        .env_remove("LD_PRELOAD")
        .env_remove("LD_LIBRARY_PATH")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            CellarError::new(
                "runner_incompatible",
                format!("Cannot execute {}: {e}", program.display()),
            )
        })?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(CellarError::new(
                    "runner_incompatible",
                    format!(
                        "{} --version returned {status}; check host dependencies",
                        program.display()
                    ),
                ))
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CellarError::new(
                "runner_incompatible",
                "Wine version probe timed out",
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn system_runtimes() -> Vec<Runtime> {
    let mut runtimes = vec![];
    let path = std::env::var_os("PATH").unwrap_or_default();
    for name in ["wine", "wine64"] {
        let executable = std::env::split_paths(&path)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(name))
            .find(|p| is_executable(p) && matching_server(p).is_some());
        if let Some(executable) = executable {
            runtimes.push(Runtime {
                id: format!("system-{name}"),
                name: format!("System {name}"),
                executable: executable.to_string_lossy().into_owned(),
            });
        }
    }
    runtimes
}

fn matching_server(wine: &Path) -> Option<PathBuf> {
    let parent = wine.parent()?;
    ["wineserver", "wineserver64"]
        .into_iter()
        .map(|name| parent.join(name))
        .find(|path| is_executable(path))
}

fn is_executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

struct LinuxDisplay;
impl DisplayService for LinuxDisplay {
    fn configure(&self, preference: DisplayPreference, plan: &mut SessionPlan) -> Result<()> {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let x11 = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
        let resolved = match preference {
            DisplayPreference::Auto if wayland => DisplayPreference::Wayland,
            DisplayPreference::Auto if x11 => DisplayPreference::X11,
            DisplayPreference::Auto => {
                plan.display_scope = DisplayScope::Headless;
                return Ok(());
            } // console/headless programs
            value => value,
        };
        match resolved {
            DisplayPreference::Wayland if !wayland => {
                return Err(CellarError::new(
                    "display_unavailable",
                    "No Wayland session detected",
                ));
            }
            DisplayPreference::X11 if !x11 => {
                return Err(CellarError::new(
                    "display_unavailable",
                    "No X11 session detected",
                ));
            }
            _ => (),
        }
        // Wine 10 native Wayland is selected by removing DISPLAY when both
        // protocols exist. Explicit X11 remains available for older runners.
        let unset = match resolved {
            DisplayPreference::Wayland => {
                plan.display_scope = DisplayScope::Wayland;
                "DISPLAY"
            }
            DisplayPreference::X11 => {
                plan.display_scope = DisplayScope::X11;
                "WAYLAND_DISPLAY"
            }
            DisplayPreference::Auto => unreachable!(),
        };
        for spec in plan.commands_mut() {
            spec.unset_environment.push(unset.into());
        }
        Ok(())
    }

    fn capabilities(&self) -> Vec<Capability> {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let x11 = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
        let mut caps = vec![
            Capability::new(
                Feature::Wayland,
                wayland,
                if wayland {
                    "Host Wayland session detected; native Wine windows use the host compositor (rendering not probed)"
                } else {
                    "No host Wayland session detected"
                },
            ),
            Capability::new(
                Feature::X11,
                x11,
                if x11 {
                    "Host X11 session detected; optional Wine compatibility path (rendering not probed)"
                } else {
                    "No host X11 session detected"
                },
            ),
        ];
        if wayland {
            let registry = crate::wayland_protocols_linux::probe();
            for (feature, supported, protocol) in [
                (
                    Feature::WaylandWindowIcons,
                    registry.as_ref().map(|r| r.icons),
                    "xdg_toplevel_icon_manager_v1",
                ),
                (
                    Feature::WaylandClipboardControl,
                    registry.as_ref().map(|r| r.clipboard),
                    "zwlr_data_control_manager_v1",
                ),
            ] {
                let detail = match supported {
                    Ok(true) => format!("Compositor advertises {protocol}."),
                    Ok(false) => format!(
                        "Optional compositor protocol {protocol} not advertised. Native Wayland remains usable; choose X11 if the related integration is needed."
                    ),
                    Err(_) => format!(
                        "Could not verify optional protocol {protocol}; not assumed missing."
                    ),
                };
                caps.push(Capability::new(
                    feature,
                    matches!(supported, Ok(true)),
                    detail,
                ));
            }
        }
        caps
    }
}
struct DeferredInput;
impl InputService for DeferredInput {
    fn capability(&self) -> Capability {
        Capability::new(
            Feature::Input,
            false,
            "Explicit input adapter pending; Wine uses host input",
        )
    }
}
struct DeferredAudio;
impl AudioService for DeferredAudio {
    fn capability(&self) -> Capability {
        Capability::new(
            Feature::Audio,
            false,
            "Explicit audio adapter pending; Wine uses host audio",
        )
    }
}
struct DeferredLifecycle;
impl PlatformLifecycle for DeferredLifecycle {
    fn capability(&self) -> Capability {
        Capability::new(
            Feature::Lifecycle,
            false,
            "Core supervises sessions independently of the UI widgets; reconnect after manager restart pending",
        )
    }
}
struct LinuxHost;
impl CapabilityService for LinuxHost {
    fn platform(&self) -> (&str, &str) {
        ("linux", std::env::consts::ARCH)
    }
}
pub fn services(root: PathBuf) -> Services {
    Services {
        pocketnt: Some(Box::new(crate::pocketnt_linux::PocketNt::new(root.clone()))),
        wine: WineServices {
            runtime: Box::new(LinuxRuntime { root: root.clone() }),
            components: Box::new(crate::component_store::ComponentManager::new(root.clone())),
            snapshots: Box::new(crate::snapshot_linux::LinuxSnapshots::new(
                root.clone(),
                std::sync::Arc::new(LinuxRuntime { root: root.clone() }),
            )),
            storage: Box::new(JsonStorage::new(root.clone())),
            display: Box::new(LinuxDisplay),
            process: Box::new(LinuxProcesses::new(root)),
        },
        input: Box::new(DeferredInput),
        audio: Box::new(DeferredAudio),
        lifecycle: Box::new(DeferredLifecycle),
        host: Box::new(LinuxHost),
    }
}

#[cfg(test)]
mod launch_compat_tests {
    use super::*;
    #[test]
    fn managed_helper_path_prefers_selected_runner_and_keeps_absolute_host_tools() {
        assert_eq!(
            managed_path(
                Path::new("/opt/Wine 11/bin/wine"),
                Some("/usr/bin:.:/bin:/opt/Wine 11/bin::relative")
            ),
            Some("/opt/Wine 11/bin:/usr/bin:/bin".into())
        );
        assert_eq!(
            managed_path(Path::new("/opt/bad:path/bin/wine"), Some("/bin")),
            None
        );
        assert_eq!(
            managed_path(Path::new("/runner/bin/wine"), None),
            Some("/runner/bin:/usr/local/bin:/usr/bin:/bin".into())
        );
    }
}
