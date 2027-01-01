// SPDX-License-Identifier: GPL-3.0-only
//! Linux stopped-prefix snapshots and atomic in-place restore. The original
//! environment directory becomes a recovery snapshot through RENAME_EXCHANGE;
//! no original data is discarded, even if the process dies after the swap.
use crate::{
    components::{ComponentService, TaskStatus},
    contracts::{RuntimeService, StorageService},
    domain::{CellarError, Environment, Result},
    dxvk_integrity::{read_json, write_json},
    snapshot_tree::{TreeDigest, no_nested_mounts, walk_tree},
    snapshots::{PrefixSnapshot, SnapshotOperation, SnapshotService, SnapshotTask},
    storage::{JsonStorage, validate_name},
};
use std::{
    ffi::CString,
    fs::{self, File, OpenOptions},
    io,
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{SystemTime, UNIX_EPOCH},
};
const MAX_RECORDS: usize = 256;
const MAX_TASKS: usize = 64;
fn err(code: &str, message: impl Into<String>) -> CellarError {
    CellarError::new(code, message)
}
fn nonce() -> Result<u128> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| err("clock_error", "System clock is before Unix epoch"))?
        .as_nanos())
}
fn id(prefix: &str) -> Result<String> {
    Ok(format!("{prefix}-{}-{}", std::process::id(), nonce()?))
}
fn valid_id(value: &str, prefix: &str) -> bool {
    value.starts_with(prefix)
        && value.len() <= 120
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
fn present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
pub(crate) fn plain_dir(path: &Path, create: bool) -> Result<()> {
    if create {
        match fs::create_dir(path) {
            Ok(()) => fs::set_permissions(path, fs::Permissions::from_mode(0o700))?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.file_type().is_symlink() || m.uid() != unsafe { libc::geteuid() } {
        return Err(err(
            "unsafe_snapshot",
            "Snapshot storage path must be an owned directory",
        ));
    }
    Ok(())
}
pub(crate) fn sync_dir(path: &Path) -> Result<()> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?
        .sync_all()?;
    Ok(())
}
pub(crate) fn rename_flags(from: &Path, to: &Path, flags: u32) -> Result<()> {
    let a =
        CString::new(from.as_os_str().as_bytes()).map_err(|_| err("invalid_path", "NUL path"))?;
    let b = CString::new(to.as_os_str().as_bytes()).map_err(|_| err("invalid_path", "NUL path"))?;
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            flags,
        )
    };
    if result != 0 {
        return Err(err(
            "atomic_rename_failed",
            format!(
                "Atomic directory operation failed: {}",
                io::Error::last_os_error()
            ),
        ));
    }
    Ok(())
}
fn env(storage: &JsonStorage, environment_id: &str) -> Result<Environment> {
    if !valid_id(environment_id, "env-") {
        return Err(err("invalid_environment", "Invalid environment ID"));
    }
    storage
        .list()?
        .into_iter()
        .find(|e| e.id == environment_id)
        .ok_or_else(|| err("environment_not_found", "Unknown environment"))
}
fn record_dir(root: &Path, environment_id: &str) -> Result<PathBuf> {
    let storage = JsonStorage::new(root.to_path_buf());
    env(&storage, environment_id)?;
    let canonical = root.canonicalize()?;
    crate::deletion_linux::ensure_clear(&canonical, environment_id)?;
    let base = canonical.join("snapshots");
    plain_dir(&base, true)?;
    let path = base.join(environment_id);
    plain_dir(&path, true)?;
    Ok(path)
}
fn read_record(path: &Path, env_id: &str, snap_id: &str) -> Result<PrefixSnapshot> {
    if !valid_id(snap_id, "snapshot-") {
        return Err(err("invalid_snapshot", "Invalid snapshot ID"));
    }
    plain_dir(path, false)?;
    let mut s: PrefixSnapshot = read_json(&path.join("snapshot.json"))?;
    if s.schema_version != 1
        || s.id != snap_id
        || s.environment_id != env_id
        || s.tree_sha256.len() != 64
        || !s
            .tree_sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || s.logical_bytes > 64 * 1024 * 1024 * 1024
        || s.objects > 1_000_000
    {
        return Err(err("invalid_snapshot", "Snapshot metadata is invalid"));
    }
    validate_name(&s.name)?;
    plain_dir(&path.join("data"), false)?;
    s.pending_recovery = present(&path.join(".pending"))?;
    Ok(s)
}
fn list_records(root: &Path, environment_id: &str) -> Result<Vec<PrefixSnapshot>> {
    let dir = record_dir(root, environment_id)?;
    let mut result = vec![];
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| valid_id(n, "snapshot-")) else {
            continue;
        };
        result.push(read_record(&entry.path(), environment_id, name)?);
        if result.len() > MAX_RECORDS {
            return Err(err("snapshot_limit", "Too many snapshot records"));
        }
    }
    result.sort_by(|a, b| {
        b.created_unix_ms
            .cmp(&a.created_unix_ms)
            .then_with(|| b.id.cmp(&a.id))
    });
    Ok(result)
}
/// Scan persisted snapshot records, including orphaned environment records
/// and their actual applied graphics metadata, not just desired versions.
pub(crate) fn check_component_references(
    root: &Path,
    key: &crate::components::ComponentKey,
    runtime_id: Option<&str>,
) -> Result<()> {
    let base = root.canonicalize()?.join("snapshots");
    if !present(&base)? {
        return Ok(());
    }
    plain_dir(&base, false)?;
    let mut checked = 0usize;
    for environment in fs::read_dir(base)? {
        let environment = environment?;
        let name = environment.file_name();
        let env_id = name
            .to_str()
            .filter(|n| valid_id(n, "env-"))
            .ok_or_else(|| {
                err(
                    "component_reference_unknown",
                    "Unexpected snapshot environment directory",
                )
            })?;
        plain_dir(&environment.path(), false)?;
        for record in fs::read_dir(environment.path())? {
            let record = record?;
            let name = record.file_name();
            let snap_id = name.to_str().filter(|n| valid_id(n, "snapshot-")).ok_or_else(|| err("component_reference_unknown", "Unfinished or unexpected snapshot record; resolve it before removing components"))?;
            checked += 1;
            if checked > 65_536 {
                return Err(err(
                    "component_reference_unknown",
                    "Too many snapshot references to verify",
                ));
            }
            let record = record.path();
            let info = read_record(&record, env_id, snap_id)?;
            let data = record.join("data");
            let bound = crate::runner_binding::read(&data)?;
            if runtime_id.is_some_and(|id| {
                info.managed_runtime_id.as_deref() == Some(id) || bound.as_deref() == Some(id)
            }) || info.dxvk.as_ref().is_some_and(|lock| &lock.key == key)
                || info.vkd3d.as_ref().is_some_and(|lock| &lock.key == key)
                || info.nvapi.as_ref().is_some_and(|lock| &lock.key == key)
                || crate::dxvk_activation::references_component(&data, key)?
            {
                return Err(err(
                    "component_in_use",
                    format!(
                        "Snapshot {} ({snap_id}) references this component",
                        info.name
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn info(e: &Environment, name: String, digest: TreeDigest) -> Result<PrefixSnapshot> {
    Ok(PrefixSnapshot {
        schema_version: 1,
        id: id("snapshot")?,
        environment_id: e.id.clone(),
        name,
        created_unix_ms: (nonce()? / 1_000_000)
            .try_into()
            .map_err(|_| err("clock_error", "Clock overflow"))?,
        managed_runtime_id: e.managed_runtime_id.clone(),
        dxvk: e.dxvk.clone(),
        vkd3d: e.vkd3d.clone(),
        nvapi: e.nvapi.clone(),
        tree_sha256: digest.sha256,
        logical_bytes: digest.bytes,
        objects: digest.objects,
        pending_recovery: false,
    })
}
fn matches(s: &PrefixSnapshot, d: &TreeDigest) -> bool {
    s.tree_sha256 == d.sha256 && s.logical_bytes == d.bytes && s.objects == d.objects
}
pub(crate) fn quiescent(prefix: &Path) -> Result<()> {
    let parent = prefix
        .parent()
        .ok_or_else(|| err("invalid_prefix", "Prefix has no parent"))?;
    no_nested_mounts(parent)?;
    if present(&parent.join(".session-active"))?
        || present(&parent.join(".dxvk/transaction"))?
        || present(&parent.join(".vkd3d/transaction"))?
        || present(&parent.join(".nvapi/transaction"))?
    {
        return Err(err(
            "recovery_required",
            "An interrupted session or graphics transaction must be resolved before snapshot operations",
        ));
    }
    for name in ["system.reg", "user.reg"] {
        let m = fs::symlink_metadata(prefix.join(name)).map_err(|_| {
            err(
                "prefix_not_initialized",
                "Initialize this Wine prefix before taking a snapshot",
            )
        })?;
        if !m.is_file() || m.file_type().is_symlink() {
            return Err(err("unsafe_prefix", "Expected regular Wine registry files"));
        }
    }
    Ok(())
}
struct Work {
    state: Mutex<SnapshotTask>,
    cancelled: AtomicBool,
}
impl Work {
    fn check(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Acquire) {
            Err(err("cancelled", "Snapshot operation cancelled"))
        } else {
            Ok(())
        }
    }
    fn phase(&self, phase: &str) {
        let mut s = self.state.lock().unwrap();
        s.phase = phase.into();
        s.bytes_processed = 0;
    }
    fn progress(&self, bytes: u64) -> Result<()> {
        self.check()?;
        let mut s = self.state.lock().unwrap();
        s.bytes_processed = bytes;
        Ok(())
    }
    fn tree(&self, root: &Path, dest: Option<&Path>, phase: &str) -> Result<TreeDigest> {
        self.phase(phase);
        walk_tree(
            root,
            dest,
            phase == "checking_original" || phase == "checking_migrated",
            &mut |b| self.progress(b),
        )
    }
    fn complete(&self, result: Result<PrefixSnapshot>) {
        let mut s = self.state.lock().unwrap();
        match result {
            Ok(info) => {
                s.status = TaskStatus::Succeeded;
                s.snapshot = Some(info);
                s.phase = "complete".into();
            }
            Err(error) => {
                s.status = if error.code == "cancelled" {
                    TaskStatus::Cancelled
                } else {
                    TaskStatus::Failed
                };
                s.error = Some(error);
                s.phase = "complete".into();
            }
        }
    }
}
enum Request {
    Create(String, bool, Option<String>),
    Restore(String),
    Migrate(String),
}

/// Both restore and migration publish an independently validated stage using
/// the identical recovery-directory exchange. The live lock inode survives.
fn publish_exchange(
    prefix: &Path,
    lock: &File,
    records: &Path,
    stage: &tempfile::TempDir,
    recovery: PrefixSnapshot,
    work: &Work,
) -> Result<PrefixSnapshot> {
    let parent = prefix.parent().unwrap();
    let data = stage.path().join("data");
    fs::hard_link(parent.join(".session.lock"), data.join(".session.lock"))?;
    let linked = fs::symlink_metadata(data.join(".session.lock"))?;
    let held = lock.metadata()?;
    if !linked.is_file() || linked.dev() != held.dev() || linked.ino() != held.ino() {
        return Err(err("unsafe_prefix", "Session lock changed before exchange"));
    }
    sync_dir(&data)?;
    let mut recovery = recovery;
    recovery.pending_recovery = true;
    write_json(&stage.path().join("snapshot.json"), &recovery)?;
    File::create(stage.path().join(".pending"))?.sync_all()?;
    sync_dir(stage.path())?;
    let mut state = work.state.lock().unwrap();
    work.check()?;
    state.phase = "publishing_recovery".into();
    let recovery_path = records.join(&recovery.id);
    // The pending record exists before the exchange. On interruption after
    // exchange it contains the original tree; before exchange it cannot
    // pass the original-tree digest unless both contents were identical.
    rename_flags(stage.path(), &recovery_path, libc::RENAME_NOREPLACE)?;
    state.snapshot = Some(recovery.clone());
    sync_dir(records)?;
    let backup = recovery_path.join("data");
    rename_flags(parent, &backup, libc::RENAME_EXCHANGE)?;
    if let Err(e) = (|| -> Result<()> {
        sync_dir(parent.parent().unwrap())?;
        sync_dir(&recovery_path)?;
        fs::remove_file(recovery_path.join(".pending"))?;
        sync_dir(&recovery_path)?;
        Ok(())
    })() {
        return Err(err(
            "restore_recovery_pending",
            format!(
                "Directory exchange succeeded; recovery {} is retained. Final sync failed: {}",
                recovery.id, e.message
            ),
        ));
    }
    recovery.pending_recovery = false;
    state.snapshot = Some(recovery.clone());
    // The worker publishes terminal status only after this function returns,
    // the prefix lease drops, and the outer usage guard is released.
    Ok(recovery)
}

fn perform(
    root: &Path,
    runtime: &dyn RuntimeService,
    env_id: &str,
    req: Request,
    work: &Work,
) -> Result<PrefixSnapshot> {
    let storage = JsonStorage::new(root.to_path_buf());
    let prefix = storage.prefix(env_id)?;
    let parent = prefix.parent().unwrap();
    let lock = crate::prefix_lock::acquire(&prefix)?;
    quiescent(&prefix)?;
    let environment = env(&storage, env_id)?;
    work.phase("checking_stopped");
    runtime.check_stopped(&prefix, environment.managed_runtime_id.as_deref())?;
    work.check()?;
    let records = record_dir(root, env_id)?;
    if list_records(root, env_id)?.len() >= MAX_RECORDS {
        return Err(err("snapshot_limit", "Snapshot limit reached"));
    }
    let stage = tempfile::Builder::new()
        .prefix(".snapshot-stage-")
        .tempdir_in(&records)?;
    let data = stage.path().join("data");
    plain_dir(&data, true)?;
    match req {
        Request::Create(name, require_reflink, incremental_base) => {
            work.phase("copying_prefix");
            let strategy = if require_reflink {
                crate::snapshot_tree::CopyStrategy::RequireReflink
            } else {
                crate::snapshot_tree::CopyStrategy::PreferReflink
            };
            let digest = crate::snapshot_tree::walk_tree_with_strategy(
                parent,
                Some(&data),
                false,
                strategy,
                &mut |b| work.progress(b),
            )?;
            if digest != work.tree(&data, None, "verifying_snapshot")?
                || digest != work.tree(parent, None, "checking_source")?
            {
                return Err(err(
                    "prefix_changed",
                    "Prefix changed during snapshot, no snapshot published",
                ));
            }
            let mut deduplicated_bytes = 0;
            if let Some(base_id) = incremental_base {
                let base_path = records.join(&base_id);
                let base = read_record(&base_path, env_id, &base_id)?;
                if base.pending_recovery {
                    return Err(err(
                        "recovery_required",
                        "Choose a completed snapshot as the incremental base",
                    ));
                }
                let base_data = base_path.join("data");
                if !matches(
                    &base,
                    &work.tree(&base_data, None, "verifying_incremental_base")?,
                ) {
                    return Err(err(
                        "snapshot_modified",
                        "Incremental base checksum does not match",
                    ));
                }
                work.phase("deduplicating_unchanged_files");
                deduplicated_bytes = crate::snapshot_tree::deduplicate_snapshot(
                    parent,
                    &base_data,
                    &data,
                    &mut |b| work.progress(b),
                )?;
                if !matches(
                    &base,
                    &work.tree(&base_data, None, "verifying_incremental_base")?,
                ) || digest != work.tree(&data, None, "verifying_snapshot")?
                    || digest != work.tree(parent, None, "checking_source")?
                {
                    return Err(err(
                        "snapshot_modified",
                        "Incremental base, copied data, or live source changed; no snapshot published",
                    ));
                }
            }
            quiescent(&prefix)?;
            work.phase("checking_stopped");
            runtime.check_stopped(&prefix, environment.managed_runtime_id.as_deref())?;
            if env(&storage, env_id)? != environment {
                return Err(err(
                    "environment_changed",
                    "Environment settings changed during snapshot",
                ));
            }
            let snapshot = info(&environment, name, digest)?;
            write_json(&stage.path().join("snapshot.json"), &snapshot)?;
            sync_dir(stage.path())?;
            let mut state = work.state.lock().unwrap();
            work.check()?;
            state.phase = "publishing_snapshot".into();
            let dest = records.join(&snapshot.id);
            rename_flags(stage.path(), &dest, libc::RENAME_NOREPLACE)?;
            state.snapshot = Some(snapshot.clone());
            sync_dir(&records).map_err(|e| {
                err(
                    "snapshot_publication_pending",
                    format!(
                        "Snapshot {} may already be present; final directory sync failed: {}",
                        snapshot.id, e.message
                    ),
                )
            })?;
            state.deduplicated_bytes = deduplicated_bytes;
            // No Succeeded until both the prefix lease and component gate are released.
            Ok(snapshot)
        }
        Request::Restore(snap_id) => {
            let source = records.join(&snap_id);
            let snapshot = read_record(&source, env_id, &snap_id)?;
            if snapshot.managed_runtime_id != environment.managed_runtime_id {
                match (
                    &environment.managed_runtime_id,
                    &snapshot.managed_runtime_id,
                ) {
                    (Some(_), Some(target)) => {
                        work.phase("checking_snapshot_runner");
                        runtime.validate_managed(target)?;
                    }
                    _ => {
                        return Err(err(
                            "runner_mismatch",
                            "Cannot restore across system and managed Wine prefixes",
                        ));
                    }
                }
            }
            if snapshot.dxvk != environment.dxvk
                || snapshot.vkd3d != environment.vkd3d
                || snapshot.nvapi != environment.nvapi
            {
                return Err(err(
                    "graphics_mismatch",
                    "Select the DXVK, VKD3D-Proton and DXVK-NVAPI versions recorded in this snapshot before restoring",
                ));
            }
            let copied = work.tree(&source.join("data"), Some(&data), "copying_snapshot")?;
            if !matches(&snapshot, &copied)
                || !matches(&snapshot, &work.tree(&data, None, "verifying_snapshot")?)
            {
                return Err(err(
                    "snapshot_modified",
                    "Snapshot checksum does not match, original prefix remains unchanged",
                ));
            }
            quiescent(&data.join("prefix"))?;
            if crate::runner_binding::read(&data)? != snapshot.managed_runtime_id {
                return Err(err(
                    "runner_mismatch",
                    "Snapshot payload binding differs from its metadata",
                ));
            }
            quiescent(&prefix)?;
            work.phase("checking_stopped");
            runtime.check_stopped(&prefix, environment.managed_runtime_id.as_deref())?;
            let original = work.tree(parent, None, "checking_original")?;
            quiescent(&prefix)?;
            if env(&storage, env_id)? != environment {
                return Err(err(
                    "environment_changed",
                    "Environment settings changed during restore",
                ));
            }
            let recovery = info(
                &environment,
                format!("Before restore {}", snapshot.id),
                original,
            )?;
            publish_exchange(&prefix, &lock, &records, &stage, recovery, work)
        }
        Request::Migrate(target) => {
            let source = environment.managed_runtime_id.as_deref().ok_or_else(|| {
                err(
                    "runner_mismatch",
                    "Only initialized managed Wine prefixes support migration",
                )
            })?;
            if target == source || !target.starts_with("managed-") {
                return Err(err(
                    "invalid_runtime",
                    "Select a different managed Wine version",
                ));
            }
            if !runtime.migration_available() {
                return Err(err(
                    "migration_sandbox_unavailable",
                    "Install Linux bubblewrap to migrate Wine safely",
                ));
            }
            work.phase("checking_target_runner");
            runtime.validate_managed(&target)?;
            work.check()?;
            let initial = work.tree(parent, Some(&data), "copying_prefix")?;
            if initial != work.tree(&data, None, "verifying_copy")? {
                return Err(err(
                    "prefix_changed",
                    "Copied prefix does not match its source",
                ));
            }
            let staged_prefix = data.join("prefix");
            quiescent(&staged_prefix)?;
            if crate::runner_binding::read(&data)?.as_deref() != Some(source) {
                return Err(err(
                    "runner_mismatch",
                    "Staged prefix binding differs from source",
                ));
            }
            // Remove active DXVK from the clone before Wine changes builtin
            // DLLs. Only rebuild the desired component against the new runner.
            work.phase("restoring_graphics_builtins");
            crate::dxvk_activation::apply_nvapi(&staged_prefix, None)?;
            crate::dxvk_activation::apply_vkd3d(&staged_prefix, None)?;
            crate::dxvk_activation::apply(&staged_prefix, None)?;
            work.check()?;
            work.phase("migrating_runner");
            runtime.migrate_copy(&prefix, &staged_prefix, source, &target, &|| work.check())?;
            quiescent(&staged_prefix)?;
            crate::runner_binding::rebind_staged(&data, source, &target)?;
            if let Some(selected) = &environment.dxvk {
                work.phase("reapplying_graphics");
                let bundle = crate::component_store::ComponentManager::new(root.to_path_buf())
                    .resolve_dxvk(&selected.key)?;
                if &bundle.locked != selected {
                    return Err(err(
                        "component_lock_mismatch",
                        "Selected DXVK digest changed",
                    ));
                }
                crate::dxvk_activation::apply(&staged_prefix, Some(&bundle))?;
            }
            if let Some(selected) = &environment.vkd3d {
                if !environment
                    .dxvk
                    .as_ref()
                    .is_some_and(crate::components::dxvk_supports_vkd3d)
                {
                    return Err(err(
                        "graphics_dependency",
                        "VKD3D-Proton requires DXVK 2.1 or newer",
                    ));
                }
                let bundle = crate::component_store::ComponentManager::new(root.to_path_buf())
                    .resolve_vkd3d(&selected.key)?;
                if &bundle.locked != selected {
                    return Err(err(
                        "component_lock_mismatch",
                        "Selected VKD3D-Proton digest changed",
                    ));
                }
                crate::dxvk_activation::apply_vkd3d(&staged_prefix, Some(&bundle))?;
            }
            if let Some(selected) = &environment.nvapi {
                if !environment
                    .dxvk
                    .as_ref()
                    .is_some_and(crate::components::dxvk_supports_nvapi)
                {
                    return Err(err(
                        "graphics_dependency",
                        "DXVK-NVAPI requires DXVK 2.7 or newer",
                    ));
                }
                let bundle = crate::component_store::ComponentManager::new(root.to_path_buf())
                    .resolve_nvapi(&selected.key)?;
                if &bundle.locked != selected {
                    return Err(err(
                        "component_lock_mismatch",
                        "Selected DXVK-NVAPI digest changed",
                    ));
                }
                crate::dxvk_activation::apply_nvapi(&staged_prefix, Some(&bundle))?;
            }
            // Sync the migrated copy; all Wine processes inside the isolated
            // namespace have exited before it can be published.
            work.tree(&data, None, "checking_migrated")?;
            quiescent(&prefix)?;
            work.phase("checking_stopped");
            runtime.check_stopped(&prefix, Some(source))?;
            let original = work.tree(parent, None, "checking_original")?;
            if original != initial || env(&storage, env_id)? != environment {
                return Err(err(
                    "prefix_changed",
                    "Live prefix or its settings changed during migration; no switch committed",
                ));
            }
            quiescent(&prefix)?;
            let recovery = info(
                &environment,
                "Before Wine version migration".into(),
                original,
            )?;
            publish_exchange(&prefix, &lock, &records, &stage, recovery, work)
        }
    }
}
pub struct LinuxSnapshots {
    root: PathBuf,
    runtime: Arc<dyn RuntimeService>,
    tasks: Mutex<Vec<Arc<Work>>>,
    portable: crate::portable_linux::PortableBackups,
}
impl LinuxSnapshots {
    pub fn new(root: PathBuf, runtime: Arc<dyn RuntimeService>) -> Self {
        Self {
            portable: crate::portable_linux::PortableBackups::new(root.clone(), runtime.clone()),
            root,
            runtime,
            tasks: Mutex::new(vec![]),
        }
    }
    fn start(&self, environment_id: &str, request: Request) -> Result<SnapshotTask> {
        let usage_guard = crate::component_usage::shared(&self.root)?;
        env(&JsonStorage::new(self.root.clone()), environment_id)?;
        let mut tasks = self.tasks.lock().unwrap();
        if tasks
            .iter()
            .any(|t| !t.state.lock().unwrap().status.terminal())
        {
            return Err(err(
                "snapshot_busy",
                "A snapshot operation is already running",
            ));
        }
        if tasks.len() >= MAX_TASKS {
            tasks.remove(0);
        }
        let operation = match request {
            Request::Create(_, _, _) => SnapshotOperation::Create,
            Request::Restore(_) => SnapshotOperation::Restore,
            Request::Migrate(_) => SnapshotOperation::Migrate,
        };
        let state = SnapshotTask {
            id: id("snapshot-task")?,
            environment_id: environment_id.into(),
            operation,
            status: TaskStatus::Running,
            phase: "checking_stopped".into(),
            bytes_processed: 0,
            deduplicated_bytes: 0,
            error: None,
            snapshot: None,
        };
        let task = Arc::new(Work {
            state: Mutex::new(state.clone()),
            cancelled: AtomicBool::new(false),
        });
        let worker = task.clone();
        let root = self.root.clone();
        let runtime = self.runtime.clone();
        let environment_id = environment_id.to_owned();
        thread::Builder::new()
            .name("cellar-snapshot".into())
            .spawn(move || {
                let result = perform(&root, runtime.as_ref(), &environment_id, request, &worker);
                // No prefix mutation remains after perform returns.
                drop(usage_guard);
                worker.complete(result);
            })?;
        tasks.push(task);
        Ok(state)
    }
}
impl SnapshotService for LinuxSnapshots {
    fn deletion_available(&self) -> bool {
        true
    }
    fn available(&self) -> bool {
        true
    }
    fn list(&self, environment_id: &str) -> Result<Vec<PrefixSnapshot>> {
        list_records(&self.root, environment_id)
    }
    fn create(&self, environment_id: &str, name: &str) -> Result<SnapshotTask> {
        self.start(
            environment_id,
            Request::Create(validate_name(name)?.to_owned(), false, None),
        )
    }
    fn create_cow(&self, environment_id: &str, name: &str) -> Result<SnapshotTask> {
        self.start(
            environment_id,
            Request::Create(validate_name(name)?.to_owned(), true, None),
        )
    }
    fn create_incremental(
        &self,
        environment_id: &str,
        name: &str,
        base: &str,
    ) -> Result<SnapshotTask> {
        if !valid_id(base, "snapshot-") {
            return Err(err(
                "invalid_snapshot",
                "Choose a valid snapshot for incremental base",
            ));
        }
        self.start(
            environment_id,
            Request::Create(validate_name(name)?.to_owned(), false, Some(base.into())),
        )
    }
    fn restore(&self, environment_id: &str, snapshot_id: &str) -> Result<SnapshotTask> {
        if !valid_id(snapshot_id, "snapshot-") {
            return Err(err("invalid_snapshot", "Invalid snapshot ID"));
        }
        self.start(environment_id, Request::Restore(snapshot_id.to_owned()))
    }
    fn delete_snapshot(&self, environment_id: &str, snapshot_id: &str) -> Result<()> {
        let _usage = crate::component_usage::exclusive(&self.root)?;
        let storage = JsonStorage::new(self.root.clone());
        let environment = env(&storage, environment_id)?;
        if !valid_id(snapshot_id, "snapshot-") {
            return Err(err("invalid_snapshot", "Invalid snapshot ID"));
        }
        let root = self.root.canonicalize()?;
        let (_, _lease) = crate::deletion_linux::stopped_lease(
            &root,
            environment_id,
            self.runtime.as_ref(),
            environment.managed_runtime_id.as_deref(),
        )?;
        let source = record_dir(&root, environment_id)?.join(snapshot_id);
        let record = read_record(&source, environment_id, snapshot_id)?;
        if record.pending_recovery {
            return Err(err(
                "recovery_required",
                "This interrupted recovery snapshot cannot be deleted until recovery has been resolved",
            ));
        }
        crate::deletion_linux::Stage::begin(&root, environment_id, source, &record.name)?.commit()
    }

    fn delete_environment(&self, environment_id: &str, confirmed_name: &str) -> Result<()> {
        let _usage = crate::component_usage::exclusive(&self.root)?;
        let storage = JsonStorage::new(self.root.clone());
        let environment = env(&storage, environment_id)?;
        if environment.name != confirmed_name {
            return Err(err(
                "environment_changed",
                "Environment name changed; confirm the new name",
            ));
        }
        let root = self.root.canonicalize()?;
        let (source, _lease) = crate::deletion_linux::stopped_lease(
            &root,
            environment_id,
            self.runtime.as_ref(),
            environment.managed_runtime_id.as_deref(),
        )?;
        let snapshots = root.join("snapshots");
        if crate::deletion_linux::metadata(&snapshots)?.is_some() {
            plain_dir(&snapshots, false)?;
            let records = snapshots.join(environment_id);
            if crate::deletion_linux::metadata(&records)?.is_some() {
                plain_dir(&records, false)?;
                if fs::read_dir(&records)?.next().transpose()?.is_some() {
                    return Err(err(
                        "snapshots_exist",
                        "Delete this environment's internal snapshots individually in the Snapshots dialog first; unresolved recovery data must be kept",
                    ));
                }
            }
        }
        let stage =
            crate::deletion_linux::Stage::begin(&root, environment_id, source, &environment.name)?;
        match storage.delete_catalog_entry(environment_id, confirmed_name) {
            Ok(()) => stage.commit(),
            Err(e) if e.code == "deletion_pending" => Err(stage.retain(e.message)),
            Err(e) => {
                stage.rollback()?;
                Err(e)
            }
        }
    }

    fn migration_available(&self) -> bool {
        self.runtime.migration_available()
    }
    fn migrate(&self, environment_id: &str, runtime_id: &str) -> Result<SnapshotTask> {
        if !runtime_id.strip_prefix("managed-").is_some_and(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        }) {
            return Err(err("invalid_runtime", "Select a managed Wine runner"));
        }
        self.start(environment_id, Request::Migrate(runtime_id.into()))
    }
    fn tasks(&self) -> Result<Vec<SnapshotTask>> {
        Ok(self
            .tasks
            .lock()
            .unwrap()
            .iter()
            .map(|t| t.state.lock().unwrap().clone())
            .collect())
    }
    fn cancel(&self, task_id: &str) -> Result<SnapshotTask> {
        let tasks = self.tasks.lock().unwrap();
        let task = tasks
            .iter()
            .find(|t| t.state.lock().unwrap().id == task_id)
            .ok_or_else(|| err("task_not_found", "Unknown snapshot task"))?;
        let state = task.state.lock().unwrap();
        if !state.status.terminal() && !state.phase.starts_with("publishing_") {
            task.cancelled.store(true, Ordering::Release);
        }
        Ok(state.clone())
    }
    fn export_backup(
        &self,
        environment_id: &str,
        path: &str,
    ) -> Result<crate::portable::BackupTask> {
        self.portable.export(environment_id, path)
    }
    fn import_backup(&self, path: &str, name: &str) -> Result<crate::portable::BackupTask> {
        self.portable.import(path, name)
    }
    fn duplicate_environment(&self, id: &str, name: &str) -> Result<crate::portable::BackupTask> {
        self.portable.duplicate(id, name)
    }
    fn export_config(&self, id: &str, path: &str) -> Result<crate::portable::BackupTask> {
        self.portable.export_config(id, path)
    }
    fn import_config(&self, path: &str, name: &str) -> Result<crate::portable::BackupTask> {
        self.portable.import_config(path, name)
    }
    fn import_external_prefix(
        &self,
        path: &str,
        name: &str,
        confirmed_stopped: bool,
    ) -> Result<crate::portable::BackupTask> {
        self.portable.import_external(path, name, confirmed_stopped)
    }
    fn backup_tasks(&self) -> Result<Vec<crate::portable::BackupTask>> {
        self.portable.tasks()
    }
    fn cancel_backup(&self, id: &str) -> Result<crate::portable::BackupTask> {
        self.portable.cancel(id)
    }
    fn has_active(&self) -> bool {
        self.portable.active()
            || self
                .tasks
                .lock()
                .unwrap()
                .iter()
                .any(|t| !t.state.lock().unwrap().status.terminal())
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;
    use crate::{
        domain::{Runtime, Template},
        runner_binding,
    };
    use std::time::{Duration, Instant};

    struct FixtureRuntime {
        available: bool,
    }
    impl RuntimeService for FixtureRuntime {
        fn discover(&self) -> Result<Vec<Runtime>> {
            Ok(vec![])
        }
        fn migration_available(&self) -> bool {
            self.available
        }
        fn validate_managed(&self, runner: &str) -> Result<()> {
            if runner == managed('a') || runner == managed('b') || runner == managed('c') {
                Ok(())
            } else {
                Err(err("runtime_not_found", "Fixture runner missing"))
            }
        }
        fn check_stopped(&self, prefix: &Path, _managed_id: Option<&str>) -> Result<()> {
            if !prefix.join("system.reg").is_file() {
                return Err(err("invalid_prefix", "Fixture registry missing"));
            }
            Ok(())
        }
        fn migrate_copy(
            &self,
            live: &Path,
            staged: &Path,
            source: &str,
            target: &str,
            check: &dyn Fn() -> Result<()>,
        ) -> Result<()> {
            check()?;
            assert_ne!(live, staged);
            assert_eq!(
                runner_binding::read(staged.parent().unwrap())?.as_deref(),
                Some(source)
            );
            let original = fs::read(live.join("system.reg"))?;
            fs::write(staged.join("system.reg"), format!("registry-{target}"))?;
            fs::write(staged.join("migration-marker"), target)?;
            assert_eq!(fs::read(live.join("system.reg"))?, original);
            if target == managed('c') {
                return Err(err(
                    "migration_failed",
                    "Injected migration failure after staged write",
                ));
            }
            check()
        }
    }
    fn managed(c: char) -> String {
        format!("managed-{}", c.to_string().repeat(64))
    }
    fn wait(manager: &LinuxSnapshots, task: &SnapshotTask) -> SnapshotTask {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let current = manager
                .tasks()
                .unwrap()
                .into_iter()
                .find(|t| t.id == task.id)
                .unwrap();
            if current.status.terminal() {
                return current;
            }
            assert!(Instant::now() < deadline, "{current:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn fixture(root: &Path) -> (String, PathBuf) {
        let s = JsonStorage::new(root.to_path_buf());
        let env = s.create("Migration", Template::Gaming).unwrap();
        let prefix = s.prefix(&env.id).unwrap();
        runner_binding::bind(&prefix, &managed('a')).unwrap();
        fs::write(prefix.join("system.reg"), b"original-registry").unwrap();
        fs::write(prefix.join("user.reg"), b"original-user").unwrap();
        fs::write(prefix.join("user-data"), b"precious").unwrap();
        (env.id, prefix)
    }
    #[test]
    fn publication_stays_nonterminal_until_outer_usage_guard_is_released() {
        let tmp = tempfile::tempdir().unwrap();
        let (env_id, prefix) = fixture(tmp.path());
        let runtime = FixtureRuntime { available: true };
        let new_work = |operation| Work {
            state: Mutex::new(SnapshotTask {
                id: id("snapshot-task").unwrap(),
                environment_id: env_id.clone(),
                operation,
                status: TaskStatus::Running,
                phase: "checking_stopped".into(),
                bytes_processed: 0,
                deduplicated_bytes: 0,
                error: None,
                snapshot: None,
            }),
            cancelled: AtomicBool::new(false),
        };
        let work = new_work(SnapshotOperation::Create);
        let guard = crate::component_usage::shared(tmp.path()).unwrap();
        let result = perform(
            tmp.path(),
            &runtime,
            &env_id,
            Request::Create("Base".into(), false, None),
            &work,
        );
        let base = result.as_ref().unwrap().clone();
        assert_eq!(work.state.lock().unwrap().status, TaskStatus::Running);
        assert!(crate::component_usage::exclusive(tmp.path()).is_err());
        drop(guard);
        work.complete(result);
        assert_eq!(work.state.lock().unwrap().status, TaskStatus::Succeeded);
        assert!(crate::component_usage::exclusive(tmp.path()).is_ok());

        fs::write(prefix.join("user-data"), b"later").unwrap();
        let work = new_work(SnapshotOperation::Restore);
        let guard = crate::component_usage::shared(tmp.path()).unwrap();
        let result = perform(
            tmp.path(),
            &runtime,
            &env_id,
            Request::Restore(base.id),
            &work,
        );
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(work.state.lock().unwrap().status, TaskStatus::Running);
        assert!(crate::component_usage::exclusive(tmp.path()).is_err());
        drop(guard);
        work.complete(result);
        assert_eq!(work.state.lock().unwrap().status, TaskStatus::Succeeded);
        assert!(crate::component_usage::exclusive(tmp.path()).is_ok());
        assert_eq!(fs::read(prefix.join("user-data")).unwrap(), b"precious");
    }
    #[test]
    fn staged_migration_and_cross_version_restore_are_reversible() {
        let tmp = tempfile::tempdir().unwrap();
        let (env_id, prefix) = fixture(tmp.path());
        let manager = LinuxSnapshots::new(
            tmp.path().to_path_buf(),
            Arc::new(FixtureRuntime { available: true }),
        );
        let lock = crate::prefix_lock::acquire(&prefix).unwrap();
        let inode = lock.metadata().unwrap().ino();
        drop(lock);
        let task = manager.migrate(&env_id, &managed('b')).unwrap();
        let result = wait(&manager, &task);
        assert_eq!(result.status, TaskStatus::Succeeded, "{result:?}");
        assert_eq!(
            runner_binding::read(prefix.parent().unwrap()).unwrap(),
            Some(managed('b'))
        );
        let recovery = result.snapshot.unwrap();
        assert_eq!(recovery.managed_runtime_id, Some(managed('a')));
        assert_eq!(
            fs::read(prefix.join("migration-marker")).unwrap(),
            managed('b').as_bytes()
        );
        assert_eq!(fs::read(prefix.join("user-data")).unwrap(), b"precious");
        assert_eq!(
            fs::metadata(prefix.parent().unwrap().join(".session.lock"))
                .unwrap()
                .ino(),
            inode
        );
        fs::write(prefix.join("user-data"), b"newer").unwrap();
        let task = manager.restore(&env_id, &recovery.id).unwrap();
        let result = wait(&manager, &task);
        assert_eq!(result.status, TaskStatus::Succeeded, "{result:?}");
        let newer = result.snapshot.unwrap();
        assert_eq!(newer.managed_runtime_id, Some(managed('b')));
        assert_eq!(
            runner_binding::read(prefix.parent().unwrap()).unwrap(),
            Some(managed('a'))
        );
        assert_eq!(
            fs::read(prefix.join("system.reg")).unwrap(),
            b"original-registry"
        );
        assert_eq!(fs::read(prefix.join("user-data")).unwrap(), b"precious");
        assert!(!prefix.join("migration-marker").exists());
        let retained = tmp
            .path()
            .join("snapshots")
            .join(&env_id)
            .join(newer.id)
            .join("data/prefix/user-data");
        assert_eq!(fs::read(retained).unwrap(), b"newer");
    }
    #[test]
    fn failed_migration_and_missing_sandbox_never_publish() {
        let tmp = tempfile::tempdir().unwrap();
        let (env_id, prefix) = fixture(tmp.path());
        let manager = LinuxSnapshots::new(
            tmp.path().to_path_buf(),
            Arc::new(FixtureRuntime { available: true }),
        );
        let task = manager.migrate(&env_id, &managed('c')).unwrap();
        assert_eq!(
            wait(&manager, &task).error.unwrap().code,
            "migration_failed"
        );
        assert!(manager.list(&env_id).unwrap().is_empty());
        assert_eq!(
            fs::read(prefix.join("system.reg")).unwrap(),
            b"original-registry"
        );
        assert_eq!(
            runner_binding::read(prefix.parent().unwrap()).unwrap(),
            Some(managed('a'))
        );
        assert!(!prefix.join("migration-marker").exists());
        let task = manager.migrate(&env_id, &managed('d')).unwrap();
        assert_eq!(
            wait(&manager, &task).error.unwrap().code,
            "runtime_not_found"
        );
        let manager = LinuxSnapshots::new(
            tmp.path().to_path_buf(),
            Arc::new(FixtureRuntime { available: false }),
        );
        let task = manager.migrate(&env_id, &managed('b')).unwrap();
        assert_eq!(
            wait(&manager, &task).error.unwrap().code,
            "migration_sandbox_unavailable"
        );
        assert!(manager.list(&env_id).unwrap().is_empty());
        assert_eq!(
            fs::read(prefix.join("system.reg")).unwrap(),
            b"original-registry"
        );
        assert_eq!(
            runner_binding::read(prefix.parent().unwrap()).unwrap(),
            Some(managed('a'))
        );
    }
}
