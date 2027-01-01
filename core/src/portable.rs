// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    components::TaskStatus,
    domain::{CellarError, Environment, Result},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupOperation {
    Export,
    Import,
    Duplicate,
    ExportConfig,
    ImportConfig,
    ImportExternal,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupTask {
    pub id: String,
    pub operation: BackupOperation,
    pub environment_id: Option<String>,
    pub path: String,
    pub status: TaskStatus,
    pub phase: String,
    pub bytes_processed: u64,
    pub error: Option<CellarError>,
    pub environment: Option<Environment>,
    pub warnings: Vec<String>,
}
pub(crate) fn unsupported<T>() -> Result<T> {
    Err(CellarError::new(
        "unsupported",
        "Portable environment backups are unavailable on this host",
    ))
}
