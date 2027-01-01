// SPDX-License-Identifier: GPL-3.0-only
//! Per-prefix DXVK transaction. All target paths are fixed relative to the
//! managed Wine prefix, and the caller holds the prefix session lock.
use crate::{
    components::{DxvkBundle, GraphicsLayer, LockedDxvk},
    domain::{CellarError, Result},
    dxvk_integrity::{hash_file, read_json, regular, write_json},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, Permissions},
    io::{self, Read},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Snapshot {
    Missing,
    File { sha256: String, mode: u32 },
    Symlink { target: String },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Active {
    locked: LockedDxvk,
    hashes: Vec<String>,
    originals: Vec<Snapshot>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct State {
    serial: String,
    active: Option<Active>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Journal {
    before: State,
    after: State,
    rollback: Vec<Snapshot>,
    create_originals: bool,
}

fn err(code: &str, msg: impl Into<String>) -> CellarError {
    CellarError::new(code, msg)
}
fn layer_targets(prefix: &Path, layer: GraphicsLayer) -> Result<Vec<PathBuf>> {
    let mut result = Vec::new();
    let root = prefix.canonicalize()?;
    for spec in layer.layout() {
        let mut parent = root.clone();
        for part in ["drive_c", "windows", spec.target_dir] {
            parent.push(part);
            let meta = fs::symlink_metadata(&parent).map_err(|_| {
                err(
                    "prefix_not_initialized",
                    format!("Missing initialized Wine directory {part}"),
                )
            })?;
            if !meta.is_dir() || meta.file_type().is_symlink() {
                return Err(err(
                    "unsafe_prefix",
                    "DXVK target parent must be a real prefix directory",
                ));
            }
        }
        for dll in spec.dlls {
            result.push(parent.join(dll));
        }
    }
    Ok(result)
}
fn directory(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(err(
            "unsafe_activation",
            "Graphics metadata directory is not a real directory",
        ));
    }
    Ok(())
}
fn layer_root(prefix: &Path, layer: GraphicsLayer) -> Result<PathBuf> {
    let dir = prefix
        .parent()
        .ok_or_else(|| err("invalid_prefix", "Missing environment directory"))?
        .join(layer.directory());
    directory(&dir)?;
    Ok(dir)
}
fn layer_needed(prefix: &Path, bundle: Option<&DxvkBundle>, layer: GraphicsLayer) -> bool {
    bundle.is_some()
        || prefix
            .parent()
            .is_some_and(|p| p.join(layer.directory()).exists())
}
pub fn needed(prefix: &Path, bundle: Option<&DxvkBundle>) -> bool {
    layer_needed(prefix, bundle, GraphicsLayer::Dxvk)
}
pub fn vkd3d_needed(prefix: &Path, bundle: Option<&DxvkBundle>) -> bool {
    layer_needed(prefix, bundle, GraphicsLayer::Vkd3d)
}
pub fn nvapi_needed(prefix: &Path, bundle: Option<&DxvkBundle>) -> bool {
    layer_needed(prefix, bundle, GraphicsLayer::Nvapi)
}
#[cfg(test)]
fn targets(prefix: &Path) -> Result<Vec<PathBuf>> {
    layer_targets(prefix, GraphicsLayer::Dxvk)
}
#[cfg(test)]
fn root(prefix: &Path) -> Result<PathBuf> {
    layer_root(prefix, GraphicsLayer::Dxvk)
}
fn valid_sha(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn validate_snapshots(s: &[Snapshot], count: usize) -> Result<()> {
    if s.len() != count
        || s.iter().any(|item| match item {
            Snapshot::File { sha256, mode } => !valid_sha(sha256) || *mode > 0o777,
            Snapshot::Symlink { target } => {
                target.is_empty() || target.len() > 4096 || target.contains('\0')
            }
            Snapshot::Missing => false,
        })
    {
        return Err(err(
            "invalid_activation_metadata",
            "Invalid graphics backup metadata",
        ));
    }
    Ok(())
}
fn validate_state(state: &State, count: usize) -> Result<()> {
    if let Some(active) = &state.active {
        validate_snapshots(&active.originals, count)?;
        if active.hashes.len() != count
            || !active.hashes.iter().all(|s| valid_sha(s))
            || !valid_sha(&active.locked.artifact_sha256)
        {
            return Err(err(
                "invalid_activation_metadata",
                "Invalid graphics active-file records",
            ));
        }
    }
    Ok(())
}
fn read_state_count(dir: &Path, count: usize) -> Result<State> {
    let path = dir.join("state.json");
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            let state = read_json(&path)?;
            validate_state(&state, count)?;
            Ok(state)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(State::default()),
        Err(e) => Err(e.into()),
    }
}
/// Read only the authoritative applied layer and unfinished transaction
/// metadata; this must not recover or alter any prefix during removal.
#[cfg(target_os = "linux")]
pub(crate) fn references_component(
    parent: &Path,
    key: &crate::components::ComponentKey,
) -> Result<bool> {
    let references = |state: &State| {
        state
            .active
            .as_ref()
            .is_some_and(|active| &active.locked.key == key)
    };
    for layer in GraphicsLayer::ALL {
        let dir = parent.join(layer.directory());
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {}
            Ok(_) => {
                return Err(err(
                    "unsafe_activation",
                    "Graphics metadata is not a real directory",
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        }
        let count = layer.file_count();
        let state = read_state_count(&dir, count)?;
        if references(&state) {
            return Ok(true);
        }
        let txn = dir.join("transaction");
        match fs::symlink_metadata(&txn) {
            Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {}
            Ok(_) => {
                return Err(err(
                    "unsafe_activation",
                    "Graphics transaction path is not a real directory",
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if state.active.is_none() {
                    // A clean inactive layer removes original-file backups.
                    // If those remain with no state/journal identifying the
                    // applied version, removal cannot prove it is unused.
                    match fs::symlink_metadata(dir.join("originals")) {
                        Ok(_) => {
                            return Err(err(
                                "component_reference_unknown",
                                "Graphics backup remains without a matching applied state or transaction; recover the environment before removing components",
                            ));
                        }
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                        Err(e) => return Err(e.into()),
                    }
                }
                continue;
            }
            Err(e) => return Err(e.into()),
        }
        let journal: Journal = read_json(&txn.join("journal.json"))?;
        validate_state(&journal.before, count)?;
        validate_state(&journal.after, count)?;
        validate_snapshots(&journal.rollback, count)?;
        if references(&journal.before) || references(&journal.after) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
fn read_state(dir: &Path) -> Result<State> {
    read_state_count(dir, 10)
}
fn file_backup(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("{index}.bin"))
}
fn snapshot(path: &Path, backup: &Path, index: usize) -> Result<Snapshot> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Snapshot::Missing),
        Err(e) => return Err(e.into()),
    };
    if meta.file_type().is_symlink() {
        let target = fs::read_link(path)?
            .into_os_string()
            .into_string()
            .map_err(|_| err("unsafe_prefix", "Original DLL symlink is not UTF-8"))?;
        return Ok(Snapshot::Symlink { target });
    }
    if !meta.is_file() {
        return Err(err(
            "unsafe_prefix",
            "Expected existing DLL to be a regular file or symlink",
        ));
    }
    if meta.len() > 128 * 1024 * 1024 {
        return Err(err(
            "unsafe_prefix",
            "Original DLL exceeds backup size limit",
        ));
    }
    let destination = file_backup(backup, index);
    let source = regular(path)?;
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&destination)?;
    let count = io::copy(&mut source.take(128 * 1024 * 1024 + 1), &mut file)?;
    if count > 128 * 1024 * 1024 {
        return Err(err(
            "unsafe_prefix",
            "Original DLL exceeds backup size limit",
        ));
    }
    file.sync_all()?;
    Ok(Snapshot::File {
        sha256: hash_file(&destination)?,
        mode: meta.permissions().mode() & 0o777,
    })
}
fn matches(path: &Path, snapshot: &Snapshot) -> Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(matches!(snapshot, Snapshot::Missing));
        }
        Err(e) => return Err(e.into()),
    };
    Ok(match snapshot {
        Snapshot::Missing => false,
        Snapshot::Symlink { target } => {
            meta.file_type().is_symlink()
                && fs::read_link(path)?.as_os_str() == std::ffi::OsStr::new(target)
        }
        Snapshot::File { sha256, mode } => {
            meta.is_file()
                && !meta.file_type().is_symlink()
                && meta.permissions().mode() & 0o777 == *mode
                && hash_file(path)? == *sha256
        }
    })
}
fn ordinary_target(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() || meta.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(err(
            "unsafe_prefix",
            "DLL target is not a regular file or symlink",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
fn replace_file(source: &Path, dest: &Path, expected: &str, mode: u32) -> Result<()> {
    ordinary_target(dest)?;
    let parent = dest.parent().unwrap();
    let mut file = tempfile::Builder::new()
        .prefix(".cellar-dll-")
        .tempfile_in(parent)?;
    let source = regular(source)?;
    let count = io::copy(&mut source.take(128 * 1024 * 1024 + 1), &mut file)?;
    if count > 128 * 1024 * 1024 {
        return Err(err("unsafe_prefix", "DLL exceeds activation size limit"));
    }
    file.as_file()
        .set_permissions(Permissions::from_mode(mode))?;
    file.as_file().sync_all()?;
    if hash_file(file.path())? != expected {
        return Err(err(
            "component_modified",
            "DLL contents changed during activation",
        ));
    }
    file.persist(dest)
        .map_err(|e| err("activation_write_failed", e.to_string()))?;
    File::open(parent)?.sync_all()?;
    Ok(())
}
fn restore(dest: &Path, source_dir: &Path, index: usize, snapshot: &Snapshot) -> Result<()> {
    ordinary_target(dest)?;
    let parent = dest.parent().unwrap();
    match snapshot {
        Snapshot::Missing => match fs::remove_file(dest) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        },
        Snapshot::File { sha256, mode } => {
            replace_file(&file_backup(source_dir, index), dest, sha256, *mode)?
        }
        Snapshot::Symlink { target } => {
            let temp = tempfile::Builder::new()
                .prefix(".cellar-link-")
                .tempfile_in(parent)?
                .into_temp_path();
            fs::remove_file(&temp)?;
            symlink(target, &temp)?;
            temp.persist(dest)
                .map_err(|e| err("activation_write_failed", e.to_string()))?;
        }
    }
    File::open(parent)?.sync_all()?;
    Ok(())
}
fn verify_backups(dir: &Path, snapshots: &[Snapshot], count: usize) -> Result<()> {
    validate_snapshots(snapshots, count)?;
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(err("unsafe_activation", "Original DLL backups are unsafe"));
    }
    for (i, s) in snapshots.iter().enumerate() {
        if let Snapshot::File { sha256, .. } = s
            && hash_file(&file_backup(dir, i))? != *sha256
        {
            return Err(err(
                "backup_modified",
                "Original DLL backup checksum mismatch",
            ));
        }
    }
    Ok(())
}
fn verify_active(paths: &[PathBuf], active: &Active) -> Result<()> {
    for (path, sha) in paths.iter().zip(&active.hashes) {
        if hash_file(path).ok().as_ref() != Some(sha) {
            return Err(err(
                "prefix_modified",
                format!(
                    "Graphics-managed file changed externally: {}",
                    path.display()
                ),
            ));
        }
    }
    Ok(())
}
fn discard_originals(dir: &Path, count: usize) -> Result<()> {
    match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
        Ok(m) if !m.is_dir() || m.file_type().is_symlink() => {
            return Err(err("unsafe_activation", "Unexpected original backup path"));
        }
        _ => (),
    }
    // Delete only the ten known backup names. An unexpected file is preserved.
    for i in 0..count {
        match fs::remove_file(file_backup(dir, i)) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    fs::remove_dir(dir)?;
    Ok(())
}
fn cleanup_committed(dir: &Path, journal: &Journal, count: usize) -> Result<()> {
    if journal.after.active.is_none() {
        discard_originals(&dir.join("originals"), count)?;
    }
    fs::remove_dir_all(dir.join("transaction"))?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
fn recover(dir: &Path, paths: &[PathBuf]) -> Result<()> {
    let count = paths.len();
    let txn = dir.join("transaction");
    let meta = match fs::symlink_metadata(&txn) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(err(
            "unsafe_activation",
            "Unexpected activation transaction path",
        ));
    }
    let journal: Journal = read_json(&txn.join("journal.json"))?;
    validate_state(&journal.before, count)?;
    validate_state(&journal.after, count)?;
    validate_snapshots(&journal.rollback, count)?;
    let state = read_state_count(dir, count)?;
    if state == journal.after {
        return cleanup_committed(dir, &journal, count);
    }
    if state != journal.before {
        return Err(err(
            "recovery_required",
            "Activation state and journal do not agree",
        ));
    }
    let backup = txn.join("rollback");
    verify_backups(&backup, &journal.rollback, count)?;
    for (i, (path, s)) in paths.iter().zip(&journal.rollback).enumerate() {
        restore(path, &backup, i, s)?;
    }
    write_json(&dir.join("state.json"), &journal.before)?;
    if journal.create_originals {
        discard_originals(&dir.join("originals"), count)?;
    }
    fs::remove_dir_all(&txn)?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
fn prepare(
    dir: &Path,
    paths: &[PathBuf],
    before: State,
    bundle: Option<&DxvkBundle>,
) -> Result<Journal> {
    let count = paths.len();
    if let Some(active) = &before.active {
        verify_active(paths, active)?;
        verify_backups(&dir.join("originals"), &active.originals, count)?;
    } else if dir.join("originals").exists() {
        return Err(err(
            "recovery_required",
            "Unexpected original DLL backups without active state",
        ));
    }
    let prep = tempfile::Builder::new()
        .prefix(".prepare-")
        .tempdir_in(dir)?;
    let rollback_dir = prep.path().join("rollback");
    fs::create_dir(&rollback_dir)?;
    let mut rollback = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        rollback.push(snapshot(path, &rollback_dir, i)?);
    }
    validate_snapshots(&rollback, count)?;
    if let Some(active) = &before.active {
        for (s, expected) in rollback.iter().zip(&active.hashes) {
            if !matches!(s,Snapshot::File {sha256,..} if sha256==expected) {
                return Err(err(
                    "prefix_modified",
                    "A managed DLL changed while preparing activation",
                ));
            }
        }
    }
    File::open(&rollback_dir)?.sync_all()?;
    let create_originals = before.active.is_none() && bundle.is_some();
    if create_originals {
        let originals = prep.path().join("originals");
        fs::create_dir(&originals)?;
        for (i, item) in rollback.iter().enumerate() {
            if matches!(item, Snapshot::File { .. }) {
                fs::hard_link(file_backup(&rollback_dir, i), file_backup(&originals, i))?;
            }
        }
        File::open(&originals)?.sync_all()?;
    }
    let serial = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| err("clock_error", "Invalid system clock"))?
            .as_nanos()
    );
    let after = State {
        serial,
        active: bundle.map(|b| Active {
            locked: b.locked.clone(),
            hashes: b.files.iter().map(|f| f.sha256.clone()).collect(),
            originals: before
                .active
                .as_ref()
                .map_or_else(|| rollback.clone(), |a| a.originals.clone()),
        }),
    };
    validate_state(&after, count)?;
    let journal = Journal {
        before,
        after,
        rollback,
        create_originals,
    };
    write_json(&prep.path().join("journal.json"), &journal)?;
    File::open(prep.path())?.sync_all()?;
    let source = prep.keep();
    fs::rename(&source, dir.join("transaction"))?;
    File::open(dir)?.sync_all()?;
    Ok(journal)
}

pub fn apply(prefix: &Path, bundle: Option<&DxvkBundle>) -> Result<()> {
    apply_layer(prefix, bundle, GraphicsLayer::Dxvk)
}
pub fn apply_vkd3d(prefix: &Path, bundle: Option<&DxvkBundle>) -> Result<()> {
    apply_layer(prefix, bundle, GraphicsLayer::Vkd3d)
}
pub fn apply_nvapi(prefix: &Path, bundle: Option<&DxvkBundle>) -> Result<()> {
    apply_layer(prefix, bundle, GraphicsLayer::Nvapi)
}
fn apply_layer(prefix: &Path, bundle: Option<&DxvkBundle>, layer: GraphicsLayer) -> Result<()> {
    if !layer_needed(prefix, bundle, layer) {
        return Ok(());
    }
    let dir = layer_root(prefix, layer)?;
    let paths = layer_targets(prefix, layer)?;
    let count = paths.len();
    recover(&dir, &paths)?;
    let before = read_state_count(&dir, count)?;
    if let Some(b) = bundle {
        if b.files.len() != paths.len() {
            return Err(err(
                "invalid_dxvk_layout",
                "Incorrect number of graphics DLL files",
            ));
        }
        if let Some(active) = &before.active
            && active.locked == b.locked
        {
            verify_active(&paths, active)?;
            verify_backups(&dir.join("originals"), &active.originals, count)?;
            return Ok(());
        }
    } else if before.active.is_none() {
        return Ok(());
    }
    let journal = prepare(&dir, &paths, before, bundle)?;
    let transaction = dir.join("transaction");
    let result = (|| -> Result<()> {
        if journal.create_originals {
            fs::rename(transaction.join("originals"), dir.join("originals"))?;
            File::open(&dir)?.sync_all()?;
        }
        for (i, path) in paths.iter().enumerate() {
            if !matches(path, &journal.rollback[i])? {
                return Err(err(
                    "prefix_modified",
                    "DLL changed during activation transaction",
                ));
            }
            if let Some(b) = bundle {
                let file = &b.files[i];
                replace_file(&file.source, path, &file.sha256, 0o644)?;
            } else {
                let active = journal.before.active.as_ref().unwrap();
                restore(path, &dir.join("originals"), i, &active.originals[i])?;
            }
        }
        write_json(&dir.join("state.json"), &journal.after)?;
        cleanup_committed(&dir, &journal, count)?;
        Ok(())
    })();
    if let Err(cause) = result {
        return match recover(&dir, &paths) {
            Ok(()) => Err(cause),
            Err(rollback) => Err(err(
                "recovery_required",
                format!(
                    "Activation failed: {}. Recovery: {}",
                    cause.message, rollback.message
                ),
            )),
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{ComponentKey, DxvkFile};

    fn fixture(root: &Path, name: &str) -> PathBuf {
        let prefix = root.join(name).join("prefix");
        for arch in ["system32", "syswow64"] {
            fs::create_dir_all(prefix.join("drive_c/windows").join(arch)).unwrap();
        }
        for (i, path) in targets(&prefix).unwrap().iter().enumerate() {
            match i % 3 {
                0 => fs::write(path, format!("original-{i}")).unwrap(),
                1 => symlink("../original-builtin.dll", path).unwrap(),
                _ => (),
            }
        }
        prefix
    }
    fn bundle(root: &Path, version: &str) -> DxvkBundle {
        let dir = root.join(format!("component-{version}"));
        fs::create_dir(&dir).unwrap();
        let files = (0..10)
            .map(|i| {
                let source = dir.join(format!("{i}.dll"));
                fs::write(&source, format!("DXVK {version} DLL {i}")).unwrap();
                DxvkFile {
                    relative: format!("{i}.dll"),
                    sha256: hash_file(&source).unwrap(),
                    source,
                }
            })
            .collect();
        DxvkBundle {
            locked: LockedDxvk {
                key: ComponentKey {
                    id: "dxvk".into(),
                    version: version.into(),
                    os: "linux".into(),
                    arch: "x86_64".into(),
                    abi: "windows-pe".into(),
                },
                artifact_sha256: "a".repeat(64),
            },
            files,
        }
    }
    fn verify_bundle(prefix: &Path, b: &DxvkBundle) {
        for (target, file) in targets(prefix).unwrap().iter().zip(&b.files) {
            assert_eq!(hash_file(target).unwrap(), file.sha256);
        }
    }
    fn verify_original(prefix: &Path) {
        for (i, path) in targets(prefix).unwrap().iter().enumerate() {
            match i % 3 {
                0 => assert_eq!(fs::read_to_string(path).unwrap(), format!("original-{i}")),
                1 => assert_eq!(
                    fs::read_link(path).unwrap(),
                    PathBuf::from("../original-builtin.dll")
                ),
                _ => assert!(fs::symlink_metadata(path).is_err()),
            }
        }
    }
    #[test]
    fn version_switch_restore_original_and_separate_prefixes() {
        let tmp = tempfile::tempdir().unwrap();
        let a = fixture(tmp.path(), "a");
        let b = fixture(tmp.path(), "b");
        let v1 = bundle(tmp.path(), "1");
        let v2 = bundle(tmp.path(), "2");
        apply(&a, Some(&v1)).unwrap();
        verify_bundle(&a, &v1);
        verify_original(&b);
        apply(&a, Some(&v1)).unwrap();
        verify_bundle(&a, &v1);
        apply(&a, Some(&v2)).unwrap();
        verify_bundle(&a, &v2);
        verify_original(&b);
        apply(&a, None).unwrap();
        verify_original(&a);
        verify_original(&b);
        assert!(!root(&a).unwrap().join("originals").exists());
    }
    #[test]
    fn failed_switch_rolls_back_all_files_and_external_change_is_protected() {
        let tmp = tempfile::tempdir().unwrap();
        let p = fixture(tmp.path(), "a");
        let v1 = bundle(tmp.path(), "1");
        let mut v2 = bundle(tmp.path(), "2");
        apply(&p, Some(&v1)).unwrap();
        v2.files[6].sha256 = "0".repeat(64);
        assert_eq!(apply(&p, Some(&v2)).unwrap_err().code, "component_modified");
        verify_bundle(&p, &v1);
        let path = targets(&p).unwrap()[0].clone();
        fs::write(&path, b"external user modification").unwrap();
        assert_eq!(apply(&p, None).unwrap_err().code, "prefix_modified");
        assert_eq!(fs::read(path).unwrap(), b"external user modification");
    }
    #[test]
    fn interrupted_transaction_recovers_before_retry() {
        let tmp = tempfile::tempdir().unwrap();
        let p = fixture(tmp.path(), "a");
        let v1 = bundle(tmp.path(), "1");
        let v2 = bundle(tmp.path(), "2");
        apply(&p, Some(&v1)).unwrap();
        let dir = root(&p).unwrap();
        let paths = targets(&p).unwrap();
        let journal = prepare(&dir, &paths, read_state(&dir).unwrap(), Some(&v2)).unwrap();
        assert!(dir.join("transaction").exists());
        replace_file(&v2.files[0].source, &paths[0], &v2.files[0].sha256, 0o644).unwrap();
        // Simulate a crash before the state pointer is committed.
        recover(&dir, &paths).unwrap();
        verify_bundle(&p, &v1);
        assert_eq!(read_state(&dir).unwrap(), journal.before);
        assert!(!dir.join("transaction").exists());
        apply(&p, Some(&v2)).unwrap();
        verify_bundle(&p, &v2);
        apply(&p, None).unwrap();
        verify_original(&p);
    }
    #[test]
    fn vkd3d_and_dxvk_are_independent_small_transactions() {
        let tmp = tempfile::tempdir().unwrap();
        let p = fixture(tmp.path(), "both");
        let dx = bundle(tmp.path(), "dx");
        let mut vk = bundle(tmp.path(), "vk1");
        vk.files.truncate(4);
        vk.locked.key.id = "vkd3d-proton".into();
        let mut vk2 = bundle(tmp.path(), "vk2");
        vk2.files.truncate(4);
        vk2.locked.key.id = "vkd3d-proton".into();
        let vpaths = layer_targets(&p, GraphicsLayer::Vkd3d).unwrap();
        fs::write(&vpaths[0], b"original d3d12").unwrap();
        symlink("../original-d3d12core.dll", &vpaths[1]).unwrap();
        apply(&p, Some(&dx)).unwrap();
        apply_vkd3d(&p, Some(&vk)).unwrap();
        verify_bundle(&p, &dx);
        for (path, file) in vpaths.iter().zip(&vk.files) {
            assert_eq!(hash_file(path).unwrap(), file.sha256);
        }
        apply_vkd3d(&p, Some(&vk2)).unwrap();
        verify_bundle(&p, &dx);
        for (path, file) in vpaths.iter().zip(&vk2.files) {
            assert_eq!(hash_file(path).unwrap(), file.sha256);
        }
        let mut bad = vk.clone();
        bad.files[3].sha256 = "0".repeat(64);
        assert_eq!(
            apply_vkd3d(&p, Some(&bad)).unwrap_err().code,
            "component_modified"
        );
        for (path, file) in vpaths.iter().zip(&vk2.files) {
            assert_eq!(hash_file(path).unwrap(), file.sha256);
        }
        apply_vkd3d(&p, None).unwrap();
        assert_eq!(fs::read(&vpaths[0]).unwrap(), b"original d3d12");
        assert_eq!(
            fs::read_link(&vpaths[1]).unwrap(),
            PathBuf::from("../original-d3d12core.dll")
        );
        assert!(!vpaths[2].exists() && !vpaths[3].exists());
        verify_bundle(&p, &dx);
        apply(&p, None).unwrap();
        verify_original(&p);
        // Only targeted backup metadata; no complete-prefix snapshot.
        assert!(!tmp.path().join("snapshots").exists());
    }
}
