// SPDX-License-Identifier: GPL-3.0-only
//! Explicit prefix-local configuration. The platform provider determines
//! how the stopped-prefix lease and actual filesystem operations are applied.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefixConfigRequest {
    pub environment_id: String,
    pub runtime_id: String,
    pub operation: PrefixConfigOperation,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PrefixConfigOperation {
    Inspect {},
    AddDrive { letter: String, path: String },
    RemoveDrive { letter: String },
    InstallFont { path: String },
    RemoveFont { name: String },
}

#[derive(Clone, Debug, Serialize)]
pub struct DriveMapping {
    pub letter: String,
    pub target: String,
    pub editable: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PrefixConfiguration {
    pub drives: Vec<DriveMapping>,
    pub fonts: Vec<String>,
}
