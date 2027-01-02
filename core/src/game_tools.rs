// SPDX-License-Identifier: GPL-3.0-only
//! Optional host integrations, not runtime packages. Discovery never executes
//! anything and wrapping preserves literal argument boundaries.
use crate::{
    domain::{Capability, CellarError, Feature, Result},
    launch::{CommandSpec, SessionPlan},
    launch_settings::{HostCommandSetting, LaunchSettings},
};
use std::{
    ffi::OsStr,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

struct Tool {
    feature: Feature,
    name: &'static str,
    executable: Option<PathBuf>,
}
impl Tool {
    fn find(path: &OsStr, feature: Feature, name: &'static str) -> Self {
        // Do not resolve relative PATH entries against a caller's working dir.
        // The installed executable and its symlinks are trusted local software.
        let executable = std::env::split_paths(path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(name))
            .find(|p| {
                p.metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            });
        Self {
            feature,
            name,
            executable,
        }
    }
    fn capability(&self) -> Capability {
        Capability::new(
            self.feature.clone(),
            self.executable.is_some(),
            match &self.executable {
                Some(path) => format!(
                    "{} found at {}; actual driver, library and daemon support depends on the host",
                    self.name,
                    path.display()
                ),
                None => format!(
                    "{} not found on the host PATH; install it separately to use this option",
                    self.name
                ),
            },
        )
    }
    fn path(&self) -> Result<&Path> {
        self.executable.as_deref().ok_or_else(|| CellarError::new(
            "game_tool_unavailable",
            format!("{} requested but not installed on the host PATH; install it or disable the launch option", self.name),
        ))
    }
}
pub struct HostGameTools {
    mangohud: Tool,
    gamemode: Tool,
    gamescope: Tool,
}
impl HostGameTools {
    pub fn discover() -> Self {
        Self::from_path(&std::env::var_os("PATH").unwrap_or_default())
    }
    fn from_path(path: &OsStr) -> Self {
        Self {
            mangohud: Tool::find(path, Feature::MangoHud, "mangohud"),
            gamemode: Tool::find(path, Feature::GameMode, "gamemoderun"),
            gamescope: Tool::find(path, Feature::Gamescope, "gamescope"),
        }
    }
    pub fn capabilities(&self) -> Vec<Capability> {
        vec![
            self.mangohud.capability(),
            self.gamemode.capability(),
            self.gamescope.capability(),
        ]
    }
    pub fn configure(
        &self,
        defaults: &LaunchSettings,
        overrides: &LaunchSettings,
        launch: &mut CommandSpec,
    ) -> Result<()> {
        let (hud, mode) = defaults.effective_game_tools(overrides);
        // Verify all requested wrappers before modifying the plan.
        let hud_wrapper = (hud == Some(true))
            .then(|| self.mangohud.path())
            .transpose()?;
        let mode_wrapper = (mode == Some(true))
            .then(|| self.gamemode.path())
            .transpose()?;
        if hud == Some(false) {
            // Explicitly override a Vulkan layer enabled in the inherited
            // host environment. This doesn't remove manually preloaded libs.
            launch.unset_environment.retain(|key| key != "MANGOHUD");
            launch.environment.insert("MANGOHUD".into(), "0".into());
        } else if let Some(wrapper) = hud_wrapper {
            launch.unset_environment.retain(|key| key != "MANGOHUD");
            launch.environment.insert("MANGOHUD".into(), "1".into());
            wrap(launch, wrapper)?;
        }
        if let Some(wrapper) = mode_wrapper {
            // The upstream script expands GAMEMODERUNEXEC as a command
            // prefix. Don't let the caller's generic env or host value inject
            // a second arbitrary wrapper into Cellar's typed launch chain.
            launch.environment.remove("GAMEMODERUNEXEC");
            launch
                .unset_environment
                .retain(|key| key != "GAMEMODERUNEXEC");
            launch.unset_environment.push("GAMEMODERUNEXEC".into());
            wrap(launch, wrapper)?;
        }
        Ok(())
    }
    pub fn configure_advanced(
        &self,
        defaults: &LaunchSettings,
        overrides: &LaunchSettings,
        plan: &mut SessionPlan,
    ) -> Result<()> {
        self.configure(defaults, overrides, &mut plan.launch)?;
        if overrides.gamescope.or(defaults.gamescope) == Some(true) {
            let gamescope = self.gamescope.path()?;
            plan.display_scope = crate::launch::DisplayScope::NestedX11;
            let env = Path::new("/usr/bin/env");
            if !env
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            {
                return Err(CellarError::new(
                    "game_tool_unavailable",
                    "Gamescope requires /usr/bin/env to select its nested X11 display",
                ));
            }
            // Gamescope needs the real host display; the child must use its
            // nested Xwayland DISPLAY, not the inherited host Wayland socket.
            plan.launch
                .unset_environment
                .retain(|k| k != "DISPLAY" && k != "WAYLAND_DISPLAY");
            wrap_args(
                &mut plan.launch,
                env,
                vec!["-u".into(), "WAYLAND_DISPLAY".into(), "--".into()],
            )?;
            let mut args = vec![];
            if let Some(fps) = overrides
                .gamescope_fps
                .or(defaults.gamescope_fps)
                .filter(|fps| *fps > 0)
            {
                args.extend(["-r".into(), fps.to_string()]);
            }
            args.push("--".into());
            wrap_args(&mut plan.launch, gamescope, args)?;
        }
        let selected = |a: &Option<Box<HostCommandSetting>>,
                        b: &Option<Box<HostCommandSetting>>| {
            b.clone().or(a.clone()).map(|v| *v)
        };
        let make_hook = |a: &Option<Box<HostCommandSetting>>,
                         b: &Option<Box<HostCommandSetting>>|
         -> Result<Option<CommandSpec>> {
            let Some(HostCommandSetting::Command {
                executable,
                arguments,
            }) = selected(a, b)
            else {
                return Ok(None);
            };
            let program = checked_command(&executable)?;
            // Local trusted hooks are not Wine commands and do not inherit
            // loader overrides. They get only an explicit prefix identifier.
            Ok(Some(CommandSpec {
                program,
                args: arguments,
                environment: std::collections::BTreeMap::from([(
                    "CELLAR_PREFIX".into(),
                    plan.prefix
                        .to_str()
                        .ok_or_else(|| CellarError::new("invalid_prefix", "Prefix must be UTF-8"))?
                        .into(),
                )]),
                unset_environment: [
                    "WINEPREFIX",
                    "WINELOADER",
                    "WINESERVER",
                    "WINEDLLOVERRIDES",
                    "WINEARCH",
                    "WINEDLLPATH",
                    "LD_PRELOAD",
                    "LD_LIBRARY_PATH",
                ]
                .into_iter()
                .map(str::to_owned)
                .collect(),
                working_directory: plan.launch.working_directory.clone(),
            }))
        };
        plan.pre_launch = make_hook(&defaults.pre_launch, &overrides.pre_launch)?;
        plan.post_launch = make_hook(&defaults.post_launch, &overrides.post_launch)?;
        if let Some(HostCommandSetting::Command {
            executable,
            arguments,
        }) = selected(&defaults.wrapper, &overrides.wrapper)
        {
            wrap_args(&mut plan.launch, &checked_command(&executable)?, arguments)?;
        }
        Ok(())
    }
}

fn checked_command(path: &str) -> Result<PathBuf> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err(CellarError::new(
            "invalid_host_command",
            "Select an absolute trusted host executable",
        ));
    }
    let p = p.canonicalize().map_err(|e| {
        CellarError::new(
            "invalid_host_command",
            format!("Cannot open selected host executable: {e}"),
        )
    })?;
    if !p
        .metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    {
        return Err(CellarError::new(
            "invalid_host_command",
            "Selected host command must be an executable regular file",
        ));
    }
    Ok(p)
}
fn wrap(launch: &mut CommandSpec, wrapper: &Path) -> Result<()> {
    wrap_args(launch, wrapper, vec![])
}
fn wrap_args(launch: &mut CommandSpec, wrapper: &Path, mut argv: Vec<String>) -> Result<()> {
    // CommandSpec stores string arguments. Reject a non-UTF8 or NUL path
    // rather than substituting bytes or changing an executable's identity.
    let program = launch
        .program
        .to_str()
        .filter(|p| !p.as_bytes().contains(&0))
        .ok_or_else(|| CellarError::new("invalid_runtime", "Wrapper command path must be UTF-8"))?;
    argv.reserve(1 + launch.args.len());
    argv.push(program.to_owned());
    argv.append(&mut launch.args);
    launch.args = argv;
    launch.program = wrapper.to_path_buf();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, fs};

    fn command() -> CommandSpec {
        CommandSpec {
            program: "/opt/Wine Runner/bin/wine".into(),
            args: vec!["/tmp/with spaces.exe".into(), "; touch not-executed".into()],
            environment: BTreeMap::new(),
            unset_environment: vec!["LD_PRELOAD".into()],
            working_directory: Some("/tmp".into()),
        }
    }
    #[test]
    fn discovers_without_running_and_resolves_explicit_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let hud = dir.path().join("mangohud");
        let mode = dir.path().join("gamemoderun");
        let sentinel = dir.path().join("executed-during-discovery");
        let scope = dir.path().join("gamescope");
        for path in [&hud, &mode, &scope] {
            fs::write(path, format!("#!/bin/sh\ntouch '{}'\n", sentinel.display())).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let tools = HostGameTools::from_path(dir.path().as_os_str());
        assert!(tools.capabilities().iter().all(|cap| cap.available));
        assert!(!sentinel.exists());

        let defaults = LaunchSettings {
            mangohud: Some(true),
            gamemode: Some(true),
            ..Default::default()
        };
        let mut plan = command();
        plan.environment
            .insert("GAMEMODERUNEXEC".into(), "arbitrary prefix".into());
        tools
            .configure(&defaults, &LaunchSettings::default(), &mut plan)
            .unwrap();
        assert_eq!(plan.program, mode);
        assert_eq!(
            plan.args,
            [
                hud.to_str().unwrap(),
                "/opt/Wine Runner/bin/wine",
                "/tmp/with spaces.exe",
                "; touch not-executed"
            ]
        );
        assert_eq!(plan.environment["MANGOHUD"], "1");
        assert!(!plan.environment.contains_key("GAMEMODERUNEXEC"));
        assert!(plan.unset_environment.contains(&"GAMEMODERUNEXEC".into()));
        assert!(plan.unset_environment.contains(&"LD_PRELOAD".into()));
        assert_eq!(plan.working_directory, Some("/tmp".into()));

        let mut disabled = command();
        let overrides = LaunchSettings {
            mangohud: Some(false),
            gamemode: Some(false),
            ..Default::default()
        };
        tools
            .configure(&defaults, &overrides, &mut disabled)
            .unwrap();
        assert_eq!(disabled.program, command().program);
        assert_eq!(disabled.args, command().args);
        assert_eq!(disabled.environment["MANGOHUD"], "0");
        assert!(!sentinel.exists());
    }

    #[test]
    fn missing_requested_wrapper_is_actionable_and_default_is_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let tools = HostGameTools::from_path(dir.path().as_os_str());
        assert!(tools.capabilities().iter().all(|cap| !cap.available));
        let mut spec = command();
        tools
            .configure(
                &LaunchSettings::default(),
                &LaunchSettings::default(),
                &mut spec,
            )
            .unwrap();
        assert_eq!(spec.program, command().program);
        assert_eq!(spec.args, command().args);
        let requested = LaunchSettings {
            gamemode: Some(true),
            ..Default::default()
        };
        let error = tools
            .configure(&LaunchSettings::default(), &requested, &mut spec)
            .unwrap_err();
        assert_eq!(error.code, "game_tool_unavailable");
        assert!(error.message.contains("gamemoderun"));
        assert_eq!(spec.program, command().program);
    }
}
