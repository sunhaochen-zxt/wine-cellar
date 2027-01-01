// SPDX-License-Identifier: GPL-3.0-only
//! A managed Wine version may initialize a fresh prefix, never migrate an
//! existing one. This binding lives next to the prefix and is checked while
//! holding the same exclusive lock used by every session.
use crate::{
    domain::{CellarError, Result},
    dxvk_integrity::{read_json, write_json},
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    schema_version: u32,
    runtime_id: String,
}
fn valid(id: &str) -> bool {
    id.strip_prefix("managed-").is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}
pub fn read(parent: &Path) -> Result<Option<String>> {
    let path = parent.join(".runner-binding.json");
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
        Ok(_) => {}
    }
    let binding: Binding = read_json(&path)?;
    if binding.schema_version != 1 || !valid(&binding.runtime_id) {
        return Err(CellarError::new(
            "invalid_runner_binding",
            "Invalid managed runner binding",
        ));
    }
    Ok(Some(binding.runtime_id))
}
pub fn bind(prefix: &Path, requested: &str) -> Result<()> {
    let parent = prefix
        .parent()
        .ok_or_else(|| CellarError::new("invalid_prefix", "Prefix has no parent"))?;
    if let Some(id) = read(parent)? {
        if id != requested {
            return Err(CellarError::new(
                "runner_locked",
                "This prefix is bound to another managed Wine version; create a new environment to use a different runner",
            ));
        }
        return Ok(());
    }
    if !requested.starts_with("managed-") {
        return Ok(());
    }
    if !valid(requested) {
        return Err(CellarError::new(
            "invalid_runtime",
            "Invalid managed runner ID",
        ));
    }
    // Do not trust only system.reg: interrupted initialization and prefixes
    // created outside Cellar can contain valuable files before registry exists.
    if fs::read_dir(prefix)?.next().is_some()
        || fs::symlink_metadata(parent.join(".session-active")).is_ok()
    {
        return Err(CellarError::new(
            "runner_migration_required",
            "Managed runners require a fresh prefix; automatic Wine upgrades/downgrades are not safe",
        ));
    }
    write_json(
        &parent.join(".runner-binding.json"),
        &Binding {
            schema_version: 1,
            runtime_id: requested.into(),
        },
    )
}

/// Replace a binding only in an isolated verified migration staging tree.
/// The caller still holds the live prefix lock and has not published the copy.
pub(crate) fn rebind_staged(parent: &Path, expected: &str, target: &str) -> Result<()> {
    if !valid(target) || read(parent)?.as_deref() != Some(expected) || target == expected {
        return Err(CellarError::new(
            "runner_mismatch",
            "Invalid staged runner binding",
        ));
    }
    write_json(
        &parent.join(".runner-binding.json"),
        &Binding {
            schema_version: 1,
            runtime_id: target.into(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fresh_prefix_binding_is_persistent_and_refuses_switch() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("prefix");
        fs::create_dir(&prefix).unwrap();
        let a = format!("managed-{}", "a".repeat(64));
        let b = format!("managed-{}", "b".repeat(64));
        bind(&prefix, &a).unwrap();
        assert_eq!(read(tmp.path()).unwrap(), Some(a.clone()));
        fs::write(prefix.join("system.reg"), "precious").unwrap();
        bind(&prefix, &a).unwrap();
        assert_eq!(bind(&prefix, &b).unwrap_err().code, "runner_locked");
        assert_eq!(
            bind(&prefix, "system-wine").unwrap_err().code,
            "runner_locked"
        );
        assert_eq!(
            fs::read_to_string(prefix.join("system.reg")).unwrap(),
            "precious"
        );
    }
    #[test]
    fn existing_or_interrupted_prefix_is_not_adopted() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("prefix");
        fs::create_dir(&prefix).unwrap();
        fs::write(prefix.join("data"), "partial init").unwrap();
        let id = format!("managed-{}", "a".repeat(64));
        assert_eq!(
            bind(&prefix, &id).unwrap_err().code,
            "runner_migration_required"
        );
        assert!(read(tmp.path()).unwrap().is_none());
        bind(&prefix, "system-wine").unwrap();
        fs::remove_file(prefix.join("data")).unwrap();
        fs::write(tmp.path().join(".session-active"), "").unwrap();
        assert_eq!(
            bind(&prefix, &id).unwrap_err().code,
            "runner_migration_required"
        );
    }
}
