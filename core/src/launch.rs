// SPDX-License-Identifier: GPL-3.0-only
//! Typed launch commands are internal. IPC callers cannot supply command specs.
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Debug)]
pub struct CommandSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub environment: BTreeMap<String, String>,
    pub unset_environment: Vec<String>,
    pub working_directory: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayScope {
    #[default]
    Headless,
    Wayland,
    X11,
    /// A fresh Gamescope instance owns a unique nested X11 display.
    NestedX11,
}

#[derive(Clone, Debug)]
pub struct SessionPlan {
    /// Prefix-mutating setup must not share a live wineserver group.
    pub exclusive: bool,
    pub display_scope: DisplayScope,
    pub prefix: PathBuf,
    pub init: Option<CommandSpec>,
    pub launch: CommandSpec,
    pub pre_launch: Option<CommandSpec>,
    pub post_launch: Option<CommandSpec>,
    pub wait: CommandSpec,
    pub graceful_stop: CommandSpec,
    pub force_stop: CommandSpec,
    pub windows_probe: Option<CommandSpec>,
    pub dxvk: Option<crate::components::DxvkBundle>,
    pub vkd3d: Option<crate::components::Vkd3dBundle>,
    pub nvapi: Option<crate::components::NvapiBundle>,
}

impl SessionPlan {
    /// Apply a platform display environment overlay to every Wine command.
    pub fn commands_mut(&mut self) -> impl Iterator<Item = &mut CommandSpec> {
        self.init
            .iter_mut()
            .chain(self.windows_probe.iter_mut())
            .chain([
                &mut self.launch,
                &mut self.wait,
                &mut self.graceful_stop,
                &mut self.force_stop,
            ])
    }
}
