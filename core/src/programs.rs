// SPDX-License-Identifier: GPL-3.0-only
//! Explicit installed-program discovery data. IDs are stable hashes of
//! prefix-relative Start Menu link paths, not user-supplied filesystem paths.
use crate::domain::{CellarError, Result};
use serde::{Deserialize, Serialize};

pub const MAX_IGNORED_PROGRAMS: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramCandidate {
    pub id: String,
    pub revision: String,
    pub name: String,
    pub source: String,
    pub executable: String,
    pub arguments: Vec<String>,
    pub working_directory: Option<String>,
    pub description: Option<String>,
    pub icon_path: Option<String>,
    pub icon_index: Option<i32>,
    pub ignored: bool,
    pub saved_application_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedShortcut {
    pub source: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramDiscovery {
    pub candidates: Vec<ProgramCandidate>,
    pub scanned_links: usize,
    pub skipped_links: usize,
    #[serde(default)]
    pub skipped_shortcuts: Vec<SkippedShortcut>,
    pub truncated: bool,
}

pub fn validate_id(id: &str) -> Result<()> {
    if id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        Ok(())
    } else {
        Err(CellarError::new(
            "invalid_program",
            "Invalid discovered program identity",
        ))
    }
}

pub fn validate_ignored(ids: &[String]) -> Result<()> {
    if ids.len() > MAX_IGNORED_PROGRAMS {
        return Err(CellarError::new(
            "program_limit",
            "Too many ignored program identities",
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        validate_id(id)?;
        if !seen.insert(id) {
            return Err(CellarError::new(
                "invalid_program",
                "Duplicate ignored program identity",
            ));
        }
    }
    Ok(())
}
