// SPDX-License-Identifier: GPL-3.0-only
//! Component reference gate shared by independent managers. All mutating
//! reference-producing actions acquire the shared gate before choosing a
//! component; removal holds it exclusively before checking prefix locks.
//! Prefix locks remain authoritative for active environment groups.
use crate::{
    components::{ComponentKey, ComponentManifest, ComponentSize},
    contracts::StorageService,
    domain::{CellarError, Result},
    storage::JsonStorage,
};
use std::{
    collections::HashSet,
    fs::{self, File, Metadata, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

fn err(code: &str, message: impl Into<String>) -> CellarError {
    CellarError::new(code, message)
}
fn gate(data: &Path, exclusive: bool) -> Result<File> {
    fs::create_dir_all(data)?;
    let path = data.canonicalize()?.join(".component-usage.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } {
        return Err(err(
            "unsafe_store",
            "Component usage lock is not an owned file",
        ));
    }
    let result = if exclusive {
        file.try_lock()
    } else {
        file.try_lock_shared()
    };
    result.map_err(|_| {
        err(
            "component_busy",
            if exclusive {
                "Component install, launch planning, backup or other reference update is running; wait for it to finish"
            } else {
                "Component removal is running; retry when it finishes"
            },
        )
    })?;
    Ok(file)
}
pub(crate) fn shared(data: &Path) -> Result<File> {
    gate(data, false)
}
pub(crate) fn exclusive(data: &Path) -> Result<File> {
    gate(data, true)
}
fn metadata(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn plain_owned(meta: &Metadata) -> bool {
    meta.is_dir() && !meta.file_type().is_symlink() && meta.uid() == unsafe { libc::geteuid() }
}
fn valid_env(value: &str) -> bool {
    value.starts_with("env-")
        && value.len() <= 120
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
fn referenced(message: impl Into<String>) -> CellarError {
    err("component_in_use", message)
}

/// Hold every existing environment lock (without creating prefixes). This
/// conservative first policy also covers detached Wine children retained by a
/// prefix group. Includes orphaned environment directories, not just catalog
/// entries, so incomplete publication cannot hide a live binding.
pub(crate) fn lock_environments(data: &Path) -> Result<(Vec<PathBuf>, Vec<File>)> {
    let canonical = data.canonicalize()?;
    crate::deletion_linux::ensure_no_staged_references(&canonical)?;
    let base = canonical.join("environments");
    let Some(meta) = metadata(&base)? else {
        return Ok((vec![], vec![]));
    };
    if !plain_owned(&meta) {
        return Err(err(
            "unsafe_prefix",
            "Environment directory is not an owned real directory",
        ));
    }
    let mut parents = Vec::new();
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        let name = entry.file_name();
        if !name.to_str().is_some_and(valid_env) {
            // An unfinished environment publication may contain hidden
            // references; no deletion is safe until resolved.
            return Err(err(
                "component_reference_unknown",
                "Unexpected environment directory; resolve unfinished publication before removing components",
            ));
        }
        let path = entry.path();
        if !plain_owned(&fs::symlink_metadata(&path)?) {
            return Err(err(
                "unsafe_prefix",
                "Environment reference path is not an owned real directory",
            ));
        }
        parents.push(path);
        if parents.len() > 4096 {
            return Err(err(
                "component_reference_unknown",
                "Too many environment references to verify",
            ));
        }
    }
    parents.sort();
    let mut locks = Vec::with_capacity(parents.len());
    for parent in &parents {
        let lock = crate::prefix_lock::acquire(&parent.join("prefix")).map_err(|e| {
            if e.code == "environment_busy" {
                err("component_busy", format!("Environment {} has an active session or operation; close it before removing components", parent.file_name().unwrap().to_string_lossy()))
            } else {
                e
            }
        })?;
        if metadata(&parent.join(".session-active"))?.is_some() {
            return Err(err(
                "component_busy",
                "An environment has an unresolved active-session marker; recover it before removing components",
            ));
        }
        locks.push(lock);
    }
    Ok((parents, locks))
}
fn key_matches(lock: &Option<crate::components::LockedGraphics>, key: &ComponentKey) -> bool {
    lock.as_ref().is_some_and(|lock| &lock.key == key)
}

/// The caller holds the exclusive usage gate and every environment lock.
pub(crate) fn verify_unused(
    data: &Path,
    manifest: &ComponentManifest,
    parents: &[PathBuf],
) -> Result<()> {
    let key = &manifest.key;
    let runtime_id = (manifest.kind == crate::components::ComponentKind::Runner)
        .then(|| crate::runner_integrity::runtime_id(manifest))
        .transpose()?;
    let storage = JsonStorage::new(data.to_path_buf());
    let environments = storage.list()?;
    for env in &environments {
        if key_matches(&env.dxvk, key)
            || key_matches(&env.vkd3d, key)
            || key_matches(&env.nvapi, key)
        {
            return Err(referenced(format!(
                "{} selects this graphics version",
                env.name
            )));
        }
        if runtime_id.as_ref().is_some_and(|id| {
            env.managed_runtime_id.as_ref() == Some(id)
                || (env.managed_runtime_id.is_none() && env.default_runtime_id.as_ref() == Some(id))
        }) {
            return Err(referenced(format!(
                "{} selects or is bound to this Wine runner",
                env.name
            )));
        }
    }
    // Saved shortcuts in a fresh, unbound environment still need their
    // selected runner. Once bound, launch_application follows the current
    // binding, so a stale pre-migration shortcut is not a live requirement.
    if let Some(runtime) = &runtime_id {
        for app in storage.applications()? {
            if &app.launch.runtime_id == runtime
                && environments
                    .iter()
                    .find(|e| e.id == app.launch.environment_id)
                    .is_none_or(|e| e.managed_runtime_id.is_none())
            {
                return Err(referenced(format!(
                    "Shortcut {} selects this Wine runner",
                    app.name
                )));
            }
        }
    }
    for parent in parents {
        let env = parent.file_name().unwrap().to_string_lossy();
        // Fail closed on unreadable binding records, including orphaned dirs.
        let bound = crate::runner_binding::read(parent)?;
        if runtime_id
            .as_ref()
            .is_some_and(|id| bound.as_ref() == Some(id))
        {
            return Err(referenced(format!(
                "Environment {env} is bound to this Wine runner"
            )));
        }
        if crate::dxvk_activation::references_component(parent, key)? {
            return Err(referenced(format!(
                "Environment {env} still has this graphics version applied or in an unfinished transaction; launch with the new selection or recover first"
            )));
        }
    }
    crate::snapshot_linux::check_component_references(data, key, runtime_id.as_deref())
}

/// Measure the actual version directory without reading file contents or
/// following symlinks. Inodes are counted once per installation. Allocated
/// blocks are not a guarantee of eventual free space (hardlinks/COW).
pub(crate) fn measure(path: &Path) -> Result<ComponentSize> {
    let root = fs::symlink_metadata(path)?;
    if !plain_owned(&root) {
        return Err(err(
            "unsafe_store",
            "Installed version is not an owned real directory",
        ));
    }
    crate::snapshot_tree::no_nested_mounts(path).map_err(|e| {
        if e.code == "external_mount" {
            err("external_mount", "A filesystem is mounted inside the installed component; unmount it before measuring or removing")
        } else {
            e
        }
    })?;
    let dev = root.dev();
    let mut seen = HashSet::new();
    let mut pending = vec![(path.to_path_buf(), 0usize)];
    let mut size = ComponentSize::default();
    while let Some((entry, depth)) = pending.pop() {
        let meta = fs::symlink_metadata(&entry)?;
        if depth > 128 || meta.dev() != dev || meta.uid() != unsafe { libc::geteuid() } {
            return Err(err(
                "unsafe_store",
                "Unexpected owner, depth or filesystem in component installation",
            ));
        }
        let kind = meta.file_type();
        if !meta.is_file() && !meta.is_dir() && !kind.is_symlink() {
            return Err(err(
                "unsafe_store",
                "Unexpected special file in component installation",
            ));
        }
        if !seen.insert((meta.dev(), meta.ino())) {
            continue;
        }
        size.objects += 1;
        if size.objects > 70_000 {
            return Err(err(
                "component_limit",
                "Too many objects to measure or remove safely",
            ));
        }
        if !meta.is_dir() {
            size.logical_bytes = size
                .logical_bytes
                .checked_add(meta.len())
                .ok_or_else(|| err("component_limit", "Component size overflow"))?;
        }
        size.allocated_bytes = size
            .allocated_bytes
            .checked_add(
                meta.blocks()
                    .checked_mul(512)
                    .ok_or_else(|| err("component_limit", "Component size overflow"))?,
            )
            .ok_or_else(|| err("component_limit", "Component size overflow"))?;
        if meta.is_dir() {
            for child in fs::read_dir(entry)? {
                if pending.len() >= 70_000 {
                    return Err(err("component_limit", "Too many objects to measure safely"));
                }
                pending.push((child?.path(), depth + 1));
            }
        }
    }
    Ok(size)
}
