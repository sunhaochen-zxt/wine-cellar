// SPDX-License-Identifier: GPL-3.0-only
use crate::{contracts::*, domain::*, storage::JsonStorage};
use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

struct LinuxRuntime;
impl RuntimeService for LinuxRuntime {
    fn discover(&self) -> Result<Vec<Runtime>> {
        let mut runtimes = vec![];
        let path = std::env::var_os("PATH").unwrap_or_default();
        for name in ["wine", "wine64"] {
            let executable = std::env::split_paths(&path)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(name))
                .find(|p| is_executable(p));
            if let Some(executable) = executable {
                runtimes.push(Runtime {
                    id: format!("system-{name}"),
                    name: format!("System {name}"),
                    executable: executable.to_string_lossy().into_owned(),
                });
            }
        }
        Ok(runtimes)
    }
}

fn is_executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

struct LinuxDisplay;
impl DisplayService for LinuxDisplay {
    fn capabilities(&self) -> Vec<Capability> {
        // Presence of a session variable is only a discovery hint, NOT proof of Wine rendering.
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let x11 = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
        vec![
            Capability::new(
                Feature::Wayland,
                false,
                if wayland {
                    "Host Wayland session detected; Wine display adapter not implemented"
                } else {
                    "No host Wayland session detected"
                },
            ),
            Capability::new(
                Feature::X11,
                false,
                if x11 {
                    "Host X11 session detected; compatibility adapter not implemented"
                } else {
                    "No host X11 session detected"
                },
            ),
        ]
    }
}
struct DeferredInput;
impl InputService for DeferredInput {
    fn capability(&self) -> Capability {
        Capability::new(Feature::Input, false, "Runtime input adapter pending")
    }
}
struct DeferredAudio;
impl AudioService for DeferredAudio {
    fn capability(&self) -> Capability {
        Capability::new(Feature::Audio, false, "Runtime audio adapter pending")
    }
}
struct DeferredProcess;
impl ProcessService for DeferredProcess {
    fn capability(&self) -> Capability {
        Capability::new(
            Feature::ProcessManagement,
            false,
            "Owned session process management pending",
        )
    }
}
struct DeferredLifecycle;
impl PlatformLifecycle for DeferredLifecycle {
    fn capability(&self) -> Capability {
        Capability::new(
            Feature::Lifecycle,
            false,
            "Independent runtime session lifecycle pending",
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
        runtime: Box::new(LinuxRuntime),
        storage: Box::new(JsonStorage::new(root)),
        display: Box::new(LinuxDisplay),
        input: Box::new(DeferredInput),
        audio: Box::new(DeferredAudio),
        process: Box::new(DeferredProcess),
        lifecycle: Box::new(DeferredLifecycle),
        host: Box::new(LinuxHost),
    }
}
