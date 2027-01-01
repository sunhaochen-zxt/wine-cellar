// SPDX-License-Identifier: GPL-3.0-only
//! Explicit launch overrides. Only application commands see per-app settings;
//! runner/control/bootstrap commands keep their internal environment.
use crate::{
    domain::{CellarError, Result},
    launch::SessionPlan,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LaunchSettings {
    /// None inherits/defaults; empty string explicitly selects the EXE directory.
    pub working_directory: Option<String>,
    /// A null value removes a variable, including inherited environment defaults.
    pub environment: BTreeMap<String, Option<String>>,
    /// Null removes an inherited custom DLL rule.
    pub dll_overrides: BTreeMap<String, Option<DllMode>>,
    /// None inherits/defaults; Default explicitly uses the host's default.
    pub gpu: Option<GpuPreference>,
    /// None inherits/defaults; true explicitly requests the host overlay.
    pub mangohud: Option<bool>,
    /// None inherits/defaults; true requests host GameMode for this launch.
    pub gamemode: Option<bool>,
}
impl LaunchSettings {
    pub fn effective_game_tools(&self, overrides: &Self) -> (Option<bool>, Option<bool>) {
        (
            overrides.mangohud.or(self.mangohud),
            overrides.gamemode.or(self.gamemode),
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DllMode {
    Native,
    Builtin,
    NativeBuiltin,
    BuiltinNative,
    Disabled,
}
impl DllMode {
    fn wine_value(self) -> &'static str {
        match self {
            Self::Native => "n",
            Self::Builtin => "b",
            Self::NativeBuiltin => "n,b",
            Self::BuiltinNative => "b,n",
            Self::Disabled => "",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuPreference {
    Default,
    MesaDiscrete,
    NvidiaPrime,
}
/// Wine synchronization belongs to the whole running prefix, never an individual
/// program. These are requested runner flags, not proof of runner capabilities.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncPreference {
    #[default]
    RunnerDefault,
    Server,
    Esync,
    Fsync,
    Ntsync,
}
const SYNC_KEYS: [&str; 4] = [
    "WINEESYNC",
    "WINEFSYNC",
    "WINENTSYNC",
    "WINE_DISABLE_FAST_SYNC",
];
const GPU_KEYS: [&str; 4] = [
    "DRI_PRIME",
    "__NV_PRIME_RENDER_OFFLOAD",
    "__GLX_VENDOR_LIBRARY_NAME",
    "__VK_LAYER_NV_optimus",
];
const DXVK_DLLS: [&str; 5] = ["d3d8", "d3d9", "d3d10core", "d3d11", "dxgi"];
const VKD3D_DLLS: [&str; 2] = ["d3d12", "d3d12core"];
const NVAPI_DLLS: [&str; 3] = ["nvapi", "nvapi64", "nvofapi64"];

fn invalid(message: impl Into<String>) -> CellarError {
    CellarError::new("invalid_launch_settings", message)
}
fn reserved(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    // These can redirect the loader, control prefix, display, runtime discovery,
    // shared server synchronization or bounded component log routing.
    [
        "PATH",
        "HOME",
        "WINEPREFIX",
        "WINESERVER",
        "WINELOADER",
        "WINEARCH",
        "WINEDLLPATH",
        "WINELOADERNOEXEC",
        "WINEDLLOVERRIDES",
        "WINEDEBUG",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "XDG_RUNTIME_DIR",
        "DXVK_LOG_PATH",
        "VKD3D_LOG_FILE",
    ]
    .contains(&upper.as_str())
        || SYNC_KEYS.iter().any(|s| s.eq_ignore_ascii_case(key))
        || GPU_KEYS.iter().any(|s| s.eq_ignore_ascii_case(key))
        || upper.starts_with("LD_")
}
fn dll_name(name: &str) -> String {
    let name = name.to_ascii_lowercase();
    name.strip_suffix(".dll").unwrap_or(&name).to_owned()
}
impl LaunchSettings {
    /// Validate persisted and IPC input before a plan can be built. The
    /// filesystem existence check is delayed until launch so saved paths can
    /// refer to drives that are temporarily unmounted.
    pub fn validate(&self) -> Result<()> {
        if self.working_directory.as_ref().is_some_and(|cwd| {
            cwd.len() > 4096
                || cwd.contains('\0')
                || (!cwd.is_empty() && !Path::new(cwd).is_absolute())
        }) {
            return Err(invalid(
                "Working directory must be an absolute path or empty for the EXE directory",
            ));
        }
        if self.environment.len() > 128 || self.dll_overrides.len() > 128 {
            return Err(invalid(
                "At most 128 environment variables and DLL overrides",
            ));
        }
        for (key, value) in &self.environment {
            if key.is_empty()
                || key.len() > 128
                || key.as_bytes()[0].is_ascii_digit()
                || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                || value
                    .as_ref()
                    .is_some_and(|v| v.len() > 8192 || v.contains('\0'))
            {
                return Err(invalid("Invalid environment variable name or value"));
            }
            if reserved(key) {
                return Err(invalid(format!(
                    "{key} is controlled by Wine Cellar; use its dedicated setting"
                )));
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for name in self.dll_overrides.keys() {
            let base = dll_name(name);
            if base.is_empty()
                || base.len() > 128
                || !base
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
                || !seen.insert(base)
            {
                return Err(invalid(format!("Invalid or repeated DLL name: {name}")));
            }
        }
        Ok(())
    }
}

pub fn apply(
    plan: &mut SessionPlan,
    defaults: &LaunchSettings,
    overrides: &LaunchSettings,
    sync: SyncPreference,
) -> Result<()> {
    defaults.validate()?;
    overrides.validate()?;
    let cwd = overrides
        .working_directory
        .as_ref()
        .or(defaults.working_directory.as_ref());
    if let Some(cwd) = cwd.filter(|s| !s.is_empty()) {
        let resolved = PathBuf::from(cwd)
            .canonicalize()
            .map_err(|e| invalid(format!("Cannot open working directory {cwd}: {e}")))?;
        if !resolved.is_dir() {
            return Err(invalid("Working directory is not a directory"));
        }
        plan.launch.working_directory = Some(resolved);
    }
    let mut variables = defaults.environment.clone();
    variables.extend(overrides.environment.clone());
    let mut dlls = BTreeMap::new();
    for (name, mode) in defaults
        .dll_overrides
        .iter()
        .chain(&overrides.dll_overrides)
    {
        dlls.insert(dll_name(name), *mode);
    }
    let mut rules = Vec::new();
    for (name, mode) in dlls {
        let Some(mode) = mode else {
            continue;
        };
        if (plan.dxvk.is_some() && DXVK_DLLS.contains(&name.as_str()))
            || (plan.vkd3d.is_some() && VKD3D_DLLS.contains(&name.as_str()))
            || (plan.nvapi.is_some() && NVAPI_DLLS.contains(&name.as_str()))
        {
            return Err(invalid(format!(
                "{name} is controlled by the selected graphics component; disable it before overriding this DLL"
            )));
        }
        rules.push(format!("{name}={}", mode.wine_value()));
    }
    if !rules.is_empty() {
        let custom = rules.join(";");
        plan.launch
            .environment
            .entry("WINEDLLOVERRIDES".into())
            .and_modify(|current| {
                current.push(';');
                current.push_str(&custom);
            })
            .or_insert(custom);
    }
    for (key, value) in variables {
        if plan.nvapi.is_some()
            && ["DXVK_ENABLE_NVAPI", "DXVK_NVAPI_LOG_PATH"]
                .iter()
                .any(|k| k.eq_ignore_ascii_case(&key))
        {
            return Err(invalid(format!(
                "{key} is managed by the selected DXVK-NVAPI component; remove this override"
            )));
        }
        match value {
            Some(value) => {
                plan.launch.unset_environment.retain(|k| k != &key);
                plan.launch.environment.insert(key, value);
            }
            None => {
                plan.launch.environment.remove(&key);
                plan.launch.unset_environment.push(key);
            }
        }
    }
    if let Some(gpu) = overrides.gpu.or(defaults.gpu) {
        // Explicit selection overrides inherited offload variables; use the
        // driver-specific mechanism rather than guessing hardware.
        for key in GPU_KEYS {
            plan.launch.environment.remove(key);
            plan.launch.unset_environment.push(key.into());
        }
        let values: &[(&str, &str)] = match gpu {
            GpuPreference::Default => &[],
            GpuPreference::MesaDiscrete => &[("DRI_PRIME", "1")],
            GpuPreference::NvidiaPrime => &[
                ("__NV_PRIME_RENDER_OFFLOAD", "1"),
                ("__GLX_VENDOR_LIBRARY_NAME", "nvidia"),
                ("__VK_LAYER_NV_optimus", "NVIDIA_only"),
            ],
        };
        for (key, value) in values {
            plan.launch.unset_environment.retain(|k| k != key);
            plan.launch
                .environment
                .insert((*key).into(), (*value).into());
        }
    }
    if sync == SyncPreference::Ntsync
        && std::fs::OpenOptions::new()
            .read(true)
            .open("/dev/ntsync")
            .is_err()
    {
        return Err(CellarError::new(
            "sync_unavailable",
            "NTSync requested, but this process cannot open /dev/ntsync",
        ));
    }
    let flags = match sync {
        SyncPreference::RunnerDefault => None,
        SyncPreference::Server => Some(["0", "0", "0", "1"]),
        SyncPreference::Esync => Some(["1", "0", "0", "1"]),
        SyncPreference::Fsync => Some(["0", "1", "0", "1"]),
        SyncPreference::Ntsync => Some(["0", "0", "1", "0"]),
    };
    // Prefix-wide sync flags must apply consistently to init, Wine client and
    // wineserver controls. Default is resolved once from the manager's host env
    // so a shared-prefix coordinator can compare exact effective values.
    for spec in plan.commands_mut() {
        for (i, key) in SYNC_KEYS.into_iter().enumerate() {
            let value = match flags {
                Some(flags) => {
                    // Some runners test only *presence* of this opt-out flag.
                    if key == "WINE_DISABLE_FAST_SYNC" && flags[i] == "0" {
                        None
                    } else {
                        Some(flags[i].to_owned())
                    }
                }
                None => std::env::var(key).ok(),
            };
            spec.environment.remove(key);
            spec.unset_environment.retain(|k| k != key);
            if let Some(v) = value {
                spec.environment.insert(key.into(), v);
            } else {
                spec.unset_environment.push(key.into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{ComponentKey, GraphicsBundle, LockedGraphics},
        launch::CommandSpec,
    };
    fn plan() -> SessionPlan {
        let spec = CommandSpec {
            program: "/usr/bin/wine".into(),
            args: vec![],
            environment: BTreeMap::new(),
            unset_environment: vec![],
            working_directory: Some("/tmp".into()),
        };
        SessionPlan {
            prefix: "/tmp/test".into(),
            init: Some(spec.clone()),
            launch: spec.clone(),
            wait: spec.clone(),
            graceful_stop: spec.clone(),
            force_stop: spec.clone(),
            windows_probe: Some(spec),
            dxvk: None,
            vkd3d: None,
            nvapi: None,
        }
    }
    #[test]
    fn managed_graphics_rules_cannot_be_overwritten() {
        let mut plan = plan();
        plan.dxvk = Some(GraphicsBundle {
            locked: LockedGraphics {
                key: ComponentKey {
                    id: "dxvk".into(),
                    version: "3.1".into(),
                    os: "linux".into(),
                    arch: "x86_64".into(),
                    abi: "windows-pe".into(),
                },
                artifact_sha256: "0".repeat(64),
            },
            files: vec![],
        });
        plan.launch.environment.insert(
            "WINEDLLOVERRIDES".into(),
            "d3d8,d3d9,d3d10core,d3d11,dxgi=n".into(),
        );
        let mut settings = LaunchSettings::default();
        settings
            .dll_overrides
            .insert("D3D9.dll".into(), Some(DllMode::Builtin));
        assert_eq!(
            apply(
                &mut plan,
                &LaunchSettings::default(),
                &settings,
                SyncPreference::RunnerDefault
            )
            .unwrap_err()
            .code,
            "invalid_launch_settings"
        );
        settings.dll_overrides.clear();
        settings
            .dll_overrides
            .insert("foobar".into(), Some(DllMode::NativeBuiltin));
        apply(
            &mut plan,
            &LaunchSettings::default(),
            &settings,
            SyncPreference::RunnerDefault,
        )
        .unwrap();
        assert_eq!(
            plan.launch.environment["WINEDLLOVERRIDES"],
            "d3d8,d3d9,d3d10core,d3d11,dxgi=n;foobar=n,b"
        );
        assert!(!plan.wait.environment.contains_key("WINEDLLOVERRIDES"));
    }
}
