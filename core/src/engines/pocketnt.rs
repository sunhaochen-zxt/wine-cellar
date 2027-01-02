// SPDX-License-Identifier: GPL-3.0-only
//! PocketNT provider contract shared by the protocol and future host adapters.
//! No Wine-specific runner, prefix, DXVK or wineserver parameters occur here.
use super::EngineKind;
use crate::domain::{CellarError, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PocketBottle {
    pub id: String,
    pub name: String,
    pub engine: EngineKind,
}

#[derive(Serialize)]
pub struct PocketStatus {
    pub bottle: PocketBottle,
    pub rootfs: String,
    pub initialized: bool,
    pub running: bool,
    pub exit_code: Option<i32>,
}

#[derive(Serialize)]
pub struct PocketOverview {
    pub version: &'static str,
    pub architecture: &'static str,
    pub installed: bool,
    pub page_size_supported: bool,
    pub download_url: String,
    pub bottles: Vec<PocketStatus>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchMode {
    Desktop,
    Console,
}

impl TryFrom<&str> for LaunchMode {
    type Error = CellarError;
    fn try_from(mode: &str) -> Result<Self> {
        match mode {
            "desktop" => Ok(Self::Desktop),
            "console" => Ok(Self::Console),
            _ => Err(CellarError::new("invalid_mode", "Unknown launch mode")),
        }
    }
}

pub trait PocketNtService: Send + Sync {
    fn active(&self) -> bool;
    fn overview(&self) -> Result<PocketOverview>;
    fn create(&self, name: &str) -> Result<PocketBottle>;
    fn delete(&self, id: &str, confirmed_name: &str) -> Result<()>;
    fn install(&self, local_archive: Option<&str>) -> Result<()>;
    fn launch(
        &self,
        id: &str,
        mode: LaunchMode,
        executable: Option<&str>,
        arguments: &[String],
    ) -> Result<()>;
    fn logs(&self, id: &str) -> Result<String>;
}
