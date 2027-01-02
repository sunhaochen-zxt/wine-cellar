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
    pub gamescope: Option<bool>,
    /// 0 explicitly removes a cap; positive values are literal FPS requests.
    pub gamescope_fps: Option<u16>,
    pub dxvk_frame_rate: Option<u16>,
    /// Application-only DLL loading policy, not prefix component activation.
    pub disable_dxvk: Option<bool>,
    pub disable_vkd3d: Option<bool>,
    pub disable_nvapi: Option<bool>,
    pub wrapper: Option<Box<HostCommandSetting>>,
    pub pre_launch: Option<Box<HostCommandSetting>>,
    pub post_launch: Option<Box<HostCommandSetting>>,
    /// Android-only typed translator settings; ignored by Linux providers.
    pub android: Option<AndroidLaunchSettings>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Box64Mode {
    Default,
    Conservative,
    Interpreter,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AndroidLaunchSettings {
    pub box64_mode: Option<Box64Mode>,
    /// 0 uses the real CPU count; not CPU affinity or thermal throttling.
    pub box64_max_cpu: Option<u16>,
    pub box64_log_level: Option<u8>,
}
impl AndroidLaunchSettings {
    pub fn effective(defaults: Option<&Self>, overrides: Option<&Self>) -> Self {
        let d = defaults.cloned().unwrap_or_default();
        let o = overrides.cloned().unwrap_or_default();
        Self {
            box64_mode: o.box64_mode.or(d.box64_mode),
            box64_max_cpu: o.box64_max_cpu.or(d.box64_max_cpu),
            box64_log_level: o.box64_log_level.or(d.box64_log_level),
        }
    }
    fn validate(&self) -> Result<()> {
        if self.box64_max_cpu.is_some_and(|n| n > 64) || self.box64_log_level.is_some_and(|n| n > 2)
        {
            return Err(invalid(
                "Box64 exposed CPU count must be 0–64 and log level 0–2",
            ));
        }
        Ok(())
    }
}
impl LaunchSettings {
    pub fn effective_game_tools(&self, overrides: &Self) -> (Option<bool>, Option<bool>) {
        (
            overrides.mangohud.or(self.mangohud),
            overrides.gamemode.or(self.gamemode),
        )
    }
}
/// The caller explicitly selects a trusted local executable; each argument is
/// one literal argv element. No command string is parsed or passed to a shell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostCommandSetting {
    Disabled {},
    Command {
        executable: String,
        #[serde(default)]
        arguments: Vec<String>,
    },
}
impl HostCommandSetting {
    pub fn enabled(&self) -> bool {
        matches!(self, Self::Command { .. })
    }
    fn validate(&self) -> Result<()> {
        if let Self::Command {
            executable,
            arguments,
        } = self
            && (executable.len() > 4096
                || executable.contains('\0')
                || !Path::new(executable).is_absolute()
                || arguments.len() > 64
                || arguments.iter().any(|a| a.len() > 8192 || a.contains('\0')))
        {
            return Err(invalid(
                "Select an absolute trusted host executable and at most 64 literal arguments",
            ));
        }
        Ok(())
    }
}
impl LaunchSettings {
    pub fn clear_host_commands(&mut self) -> bool {
        let changed = [&self.wrapper, &self.pre_launch, &self.post_launch]
            .into_iter()
            .any(|v| v.as_deref().is_some_and(HostCommandSetting::enabled));
        self.wrapper = None;
        self.pre_launch = None;
        self.post_launch = None;
        changed
    }
    pub fn host_commands_requested(&self) -> bool {
        [&self.wrapper, &self.pre_launch, &self.post_launch]
            .into_iter()
            .any(|v| v.as_deref().is_some_and(HostCommandSetting::enabled))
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
        if let Some(android) = &self.android {
            android.validate()?;
        }
        for rate in [self.gamescope_fps, self.dxvk_frame_rate]
            .into_iter()
            .flatten()
        {
            if rate > 1000 {
                return Err(invalid("Frame-rate cap must be 0 (uncapped) or 1–1000 FPS"));
            }
        }
        for cmd in [&self.wrapper, &self.pre_launch, &self.post_launch]
            .into_iter()
            .flatten()
        {
            cmd.validate()?;
        }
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
    let dxvk_off = overrides.disable_dxvk.or(defaults.disable_dxvk) == Some(true);
    let vkd3d_off = dxvk_off || overrides.disable_vkd3d.or(defaults.disable_vkd3d) == Some(true);
    let nvapi_off = dxvk_off || overrides.disable_nvapi.or(defaults.disable_nvapi) == Some(true);
    if let Some(value) = plan.launch.environment.get_mut("WINEDLLOVERRIDES") {
        // Only replace the exact canonical managed rules emitted by core. Keep
        // the shared bundle locks and files unchanged for other processes.
        let mut segments: Vec<String> = value.split(';').map(str::to_owned).collect();
        for rule in &mut segments {
            if dxvk_off && plan.dxvk.is_some() && rule == "d3d8,d3d9,d3d10core,d3d11,dxgi=n" {
                *rule = "d3d8,d3d9,d3d10core,d3d11,dxgi=b".into();
            }
            if vkd3d_off && plan.vkd3d.is_some() && rule == "d3d12,d3d12core=n" {
                *rule = "d3d12,d3d12core=b".into();
            }
            if nvapi_off && plan.nvapi.is_some() && rule == "nvapi,nvapi64,nvofapi64=n" {
                *rule = "nvapi,nvapi64,nvofapi64=".into();
            }
        }
        *value = segments.join(";");
    }
    if nvapi_off && plan.nvapi.is_some() {
        plan.launch
            .unset_environment
            .retain(|k| k != "DXVK_ENABLE_NVAPI");
        plan.launch
            .environment
            .insert("DXVK_ENABLE_NVAPI".into(), "0".into());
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
    if let Some(rate) = overrides.dxvk_frame_rate.or(defaults.dxvk_frame_rate) {
        // DXVK removed DXVK_FRAME_RATE in current releases. Both the pinned
        // 2.7.1 and 3.1 configurations document DXGI/D3D9 maxFrameRate;
        // 3.1 additionally reads dxvk.maxFrameRate. 0 means request fully
        // disabled in our UI, mapped to upstream -1 (0 is their default).
        const KEYS: [&str; 3] = [
            "dxgi.maxFrameRate",
            "d3d9.maxFrameRate",
            "dxvk.maxFrameRate",
        ];
        let rate = if rate == 0 { -1 } else { i32::from(rate) };
        let existing = if plan
            .launch
            .unset_environment
            .iter()
            .any(|k| k == "DXVK_CONFIG")
        {
            String::new()
        } else {
            plan.launch
                .environment
                .remove("DXVK_CONFIG")
                .or_else(|| std::env::var("DXVK_CONFIG").ok())
                .unwrap_or_default()
        };
        // The env parser starts in the active global section and reads
        // semicolon-separated records. Put the typed keys first and omit
        // exact conflicting custom keys, preserving all other records/sections.
        let mut rules = KEYS
            .iter()
            .map(|k| format!("{k} = {rate}"))
            .collect::<Vec<_>>();
        rules.extend(
            existing
                .split(';')
                .filter(|rule| {
                    !rule.trim().is_empty()
                        && !rule
                            .split_once('=')
                            .is_some_and(|(name, _)| KEYS.contains(&name.trim()))
                })
                .map(str::to_owned),
        );
        plan.launch
            .unset_environment
            .retain(|k| k != "DXVK_CONFIG" && k != "DXVK_FRAME_RATE");
        plan.launch.environment.remove("DXVK_FRAME_RATE");
        plan.launch.unset_environment.push("DXVK_FRAME_RATE".into());
        plan.launch
            .environment
            .insert("DXVK_CONFIG".into(), rules.join(";"));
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
            pre_launch: None,
            post_launch: None,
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
