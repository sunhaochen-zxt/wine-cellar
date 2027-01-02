// SPDX-License-Identifier: GPL-3.0-only
//! Platform-neutral runtime family identities. A runtime version is not an
//! engine: Wine and PocketNT environments have different persistent formats.
pub mod pocketnt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineKind {
    #[default]
    #[serde(rename = "wine")]
    Wine,
    #[serde(rename = "pocketnt")]
    PocketNt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineStage {
    DevelopmentPreview,
    Alpha,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EngineDescriptor {
    pub engine: EngineKind,
    pub label: &'static str,
    pub stage: EngineStage,
    /// A host provider is registered; this does not imply a runner is installed.
    pub available: bool,
    pub environment_format: &'static str,
}

impl EngineDescriptor {
    pub fn wine() -> Self {
        Self {
            engine: EngineKind::Wine,
            label: "Wine",
            stage: EngineStage::DevelopmentPreview,
            available: true,
            environment_format: "wine_prefix",
        }
    }

    pub fn pocketnt(available: bool) -> Self {
        Self {
            engine: EngineKind::PocketNt,
            label: "PocketNT",
            stage: EngineStage::Alpha,
            available,
            environment_format: "windows_rootfs",
        }
    }
}
