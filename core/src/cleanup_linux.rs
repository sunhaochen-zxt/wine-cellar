// SPDX-License-Identifier: GPL-3.0-only
//! Offline, explicitly confirmed test-library reset. Never remove a selected
//! root itself or follow mapped-drive symlinks. The ordinary manager must be
//! closed; its daemon and every owned prefix/provider lease stay locked until
//! cleanup completes.
use crate::{
    component_usage, deletion_linux,
    domain::{CellarError, Result},
    platform_linux, runner_binding, snapshot_tree,
    storage::{self, JsonStorage},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const DATA_DIRS: &[&str] = &[
    "environments",
    "components",
    "snapshots",
    ".session-history",
    "pocketnt",
];
const DATA_FILES: &[&str] = &["environments.json"];
const COORDINATION: &[&str] = &[
    ".ipc",
    ".cellar-storage-root",
    ".catalog.lock",
    ".component-usage.lock",
];
const MAX_OBJECTS: u64 = 2_000_000;
fn err(code: &str, message: impl Into<String>) -> CellarError {
    CellarError::new(code, message)
}
fn uid() -> u32 {
    unsafe { libc::geteuid() }
}
fn config() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .ok_or_else(|| err("cleanup_config", "No absolute configuration directory"))?;
    Ok(base.join("wine-cellar/storage-roots"))
}
fn own_dir(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.uid() != uid() || m.mode() & 0o022 != 0 {
        return Err(err(
            "unsafe_cleanup",
            format!(
                "Not an owned, non-shared real directory: {}",
                path.display()
            ),
        ));
    }
    Ok(())
}
fn owned_file(path: &Path) -> Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = f.metadata()?;
    if !m.is_file() || m.uid() != uid() || m.mode() & 0o022 != 0 {
        return Err(err(
            "unsafe_cleanup",
            format!("Not an owned regular file: {}", path.display()),
        ));
    }
    Ok(f)
}
fn lock_file(path: &Path) -> Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = f.metadata()?;
    if !m.is_file() || m.uid() != uid() || m.mode() & 0o022 != 0 {
        return Err(err(
            "unsafe_cleanup",
            format!("Unsafe lock: {}", path.display()),
        ));
    }
    f.try_lock().map_err(|_| {
        err(
            "cleanup_busy",
            format!(
                "Close all Wine Cellar windows and sessions; wait for the daemon to exit: {}",
                path.display()
            ),
        )
    })?;
    Ok(f)
}
fn hash(value: &[u8]) -> String {
    format!("{:x}", Sha256::digest(value))
}
/// Best-effort record of manager-created/opened libraries. No disk crawling.
/// Each root has its own atomic record, so simultaneous alternate windows
/// cannot overwrite one another.
pub(crate) fn remember(root: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    own_dir(&root)?;
    let dir = config()?;
    fs::create_dir_all(&dir)?;
    own_dir(&dir)?;
    let path = dir.join(format!(
        "{}.json",
        hash(root.as_os_str().as_encoded_bytes())
    ));
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    serde_json::to_writer(tmp.as_file_mut(), &root)?;
    tmp.as_file().sync_all()?;
    tmp.persist(&path)
        .map_err(|e| err("cleanup_config", e.to_string()))?;
    Ok(())
}
fn known_roots(current: &Path, explicit: &[PathBuf]) -> Result<BTreeSet<PathBuf>> {
    if !explicit.is_empty() {
        return Ok(explicit.iter().cloned().collect());
    }
    let default = storage::default_root()?;
    let mut roots = BTreeSet::from([
        current.to_owned(),
        default.with_file_name("wine-cellar-pocketnt-alpha"),
        default,
    ]);
    let dir = config()?;
    if dir.exists() {
        own_dir(&dir)?;
        for item in fs::read_dir(dir)? {
            let item = item?;
            if roots.len() >= 128 {
                return Err(err(
                    "cleanup_limit",
                    "Too many registered libraries; specify explicit paths",
                ));
            }
            if item.path().extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            let f = owned_file(&item.path())?;
            let mut bytes = Vec::new();
            f.take(16385).read_to_end(&mut bytes)?;
            if bytes.len() > 16384 {
                return Err(err("cleanup_config", "Oversized library record"));
            }
            let path: PathBuf = serde_json::from_slice(&bytes)?;
            if item.file_name().to_string_lossy()
                != format!("{}.json", hash(path.as_os_str().as_encoded_bytes()))
            {
                return Err(err("cleanup_config", "Library record identity mismatch"));
            }
            roots.insert(path);
        }
    }
    Ok(roots)
}
fn valid_root(root: &Path) -> Result<()> {
    if !root.is_absolute() || root.file_name().is_none() || root.canonicalize()? != root {
        return Err(err(
            "unsafe_cleanup",
            format!(
                "Choose a real absolute Wine Cellar library: {}",
                root.display()
            ),
        ));
    }
    own_dir(root)?;
    let marker = root.join(".cellar-storage-root");
    let catalog = root.join("environments.json");
    if fs::symlink_metadata(&marker).is_ok() {
        let mut b = Vec::new();
        owned_file(&marker)?.take(65).read_to_end(&mut b)?;
        if b != b"wine-cellar-storage-v1\n" {
            return Err(err(
                "unsafe_cleanup",
                "Unrecognized Wine Cellar storage marker",
            ));
        }
    } else if fs::symlink_metadata(&catalog).is_ok() {
        let _ = owned_file(&catalog)?;
        JsonStorage::new(root.to_owned()).cleanup_catalog()?;
    } else {
        // A newly opened manager may have downloaded runtimes but not
        // created its first Bottle. Require an owned private daemon lock.
        let ipc = root.join(".ipc");
        own_dir(&ipc)?;
        let _ = owned_file(&ipc.join("daemon.lock"))?;
        let default = storage::default_root()?;
        let registered = config()?.join(format!(
            "{}.json",
            hash(root.as_os_str().as_encoded_bytes())
        ));
        if root != default
            && root != default.with_file_name("wine-cellar-pocketnt-alpha")
            && !registered.is_file()
        {
            return Err(err(
                "unsafe_cleanup",
                "No recognized Wine Cellar library marker or catalog",
            ));
        }
    }
    if fs::symlink_metadata(&catalog).is_ok() {
        JsonStorage::new(root.to_owned()).cleanup_catalog()?;
    }
    // A library nested in another library is ambiguous. Never reset both.
    for ancestor in root.ancestors().skip(1) {
        if ancestor.join(".cellar-storage-root").exists()
            || ancestor.join("environments.json").exists()
        {
            return Err(err(
                "unsafe_cleanup",
                "Storage root is inside another Wine Cellar library",
            ));
        }
    }
    Ok(())
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Target {
    path: PathBuf,
    logical_bytes: u64,
    device: u64,
    inode: u64,
    directory: bool,
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct LibraryPlan {
    root: PathBuf,
    targets: Vec<Target>,
    desktop_entries: Vec<PathBuf>,
    preserved: Vec<PathBuf>,
    logical_bytes: u64,
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Plan {
    libraries: Vec<LibraryPlan>,
    unavailable: Vec<PathBuf>,
    blocked: Vec<String>,
    confirmation: String,
}
fn tree_size(path: &Path, device: u64, depth: u32, count: &mut u64) -> Result<u64> {
    *count += 1;
    if depth > 128 || *count > MAX_OBJECTS {
        return Err(err("cleanup_limit", "Managed tree exceeds cleanup limits"));
    }
    let m = fs::symlink_metadata(path)?;
    if m.uid() != uid() || m.dev() != device {
        return Err(err(
            "unsafe_cleanup",
            format!("Foreign filesystem or owner: {}", path.display()),
        ));
    }
    if m.is_symlink() {
        return Ok(0);
    }
    if m.is_dir() {
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)?;
        let now = dir.metadata()?;
        if (now.dev(), now.ino()) != (m.dev(), m.ino()) {
            return Err(err("unsafe_cleanup", "Directory changed during preview"));
        }
        use std::os::fd::AsRawFd;
        let mut sum = 0u64;
        for item in fs::read_dir(format!("/proc/self/fd/{}", dir.as_raw_fd()))? {
            sum = sum.saturating_add(tree_size(&item?.path(), device, depth + 1, count)?);
        }
        Ok(sum)
    } else {
        Ok(m.len())
    }
}
fn library_plan(root: &Path) -> Result<LibraryPlan> {
    valid_root(root)?;
    let mut targets = Vec::new();
    let mut preserved = Vec::new();
    let mut size = 0u64;
    let mut count = 0;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let n = entry.file_name();
        let path = entry.path();
        let n = n.to_str().unwrap_or("");
        if n.starts_with(".cleanup-stage-") || n == ".deletion-pending" {
            // Do not discard interrupted staged data without explicit review.
            if !fs::symlink_metadata(&path)?.is_dir()
                || fs::read_dir(&path)?.next().transpose()?.is_some()
            {
                return Err(err(
                    "cleanup_pending",
                    format!("Inspect previously staged data first: {}", path.display()),
                ));
            }
        }
        if DATA_DIRS.contains(&n) || DATA_FILES.contains(&n) {
            let m = fs::symlink_metadata(&path)?;
            if m.uid() != uid()
                || m.is_symlink()
                || DATA_DIRS.contains(&n) != m.is_dir()
                || (!m.is_dir() && !m.is_file())
            {
                return Err(err(
                    "unsafe_cleanup",
                    format!("Unsafe managed path: {}", path.display()),
                ));
            }
            let bytes = if m.is_dir() {
                snapshot_tree::no_nested_mounts(&path)?;
                tree_size(&path, m.dev(), 0, &mut count)?
            } else {
                m.len()
            };
            size = size.saturating_add(bytes);
            targets.push(Target {
                path,
                logical_bytes: bytes,
                device: m.dev(),
                inode: m.ino(),
                directory: m.is_dir(),
            });
        } else if !COORDINATION.contains(&n) {
            preserved.push(path)
        }
    }
    targets.sort_by(|a, b| a.path.cmp(&b.path));
    preserved.sort();
    let mut desktop_entries = Vec::new();
    let apps = JsonStorage::new(root.to_owned()).cleanup_catalog()?;
    for id in std::iter::once(None).chain(apps.iter().map(|a| Some(a.id.as_str()))) {
        if let Some(path) = crate::desktop_linux::cleanup_entry(root, id)? {
            desktop_entries.push(path);
        }
    }
    desktop_entries.sort();
    Ok(LibraryPlan {
        root: root.to_owned(),
        targets,
        desktop_entries,
        preserved,
        logical_bytes: size,
    })
}
pub(crate) fn preview(current: &Path, explicit: &[PathBuf]) -> Result<Plan> {
    let mut libs = Vec::new();
    let mut unavailable = Vec::new();
    let mut blocked = Vec::new();
    for root in known_roots(current, explicit)? {
        match fs::symlink_metadata(&root) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                unavailable.push(root);
                continue;
            }
            Err(e) => {
                blocked.push(format!("{}: {e}", root.display()));
                continue;
            }
            Ok(_) => {}
        }
        match library_plan(&root) {
            Ok(p) => libs.push(p),
            Err(e) => blocked.push(format!("{}: {}", root.display(), e.message)),
        }
    }
    let confirmation = hash(&serde_json::to_vec(&(&libs, &unavailable, &blocked))?);
    Ok(Plan {
        libraries: libs,
        unavailable,
        blocked,
        confirmation,
    })
}
/// Same-user PocketNT processes can survive a killed older manager. Never
/// signal them. An executable or working directory inside owned data is a
/// conservative reason to refuse reset (even if it is not a Wine process).
fn check_local_processes(root: &Path) -> Result<()> {
    let paths = DATA_DIRS.iter().map(|n| root.join(n)).collect::<Vec<_>>();
    for item in fs::read_dir("/proc")? {
        let item = item?;
        let pid = item.file_name().to_string_lossy().parse::<u32>();
        let Ok(pid) = pid else { continue };
        if pid == std::process::id() {
            continue;
        }
        let p = item.path();
        if fs::metadata(&p).is_ok_and(|m| m.uid() == uid()) {
            for name in ["exe", "cwd"] {
                if let Ok(link) = fs::read_link(p.join(name)) {
                    if paths.iter().any(|d| link.starts_with(d)) {
                        return Err(err(
                            "cleanup_busy",
                            format!("Close process {pid} using this library before cleanup"),
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}
struct LockedLibrary {
    plan: LibraryPlan,
    _locks: Vec<File>,
    application_ids: Vec<String>,
}
fn lock_library(plan: LibraryPlan) -> Result<LockedLibrary> {
    let root = &plan.root;
    valid_root(root)?;
    let ipc = root.join(".ipc");
    if !ipc.exists() {
        fs::DirBuilder::new().mode(0o700).create(&ipc)?;
    }
    own_dir(&ipc)?;
    let mut locks = vec![
        lock_file(&ipc.join("daemon.lock"))?,
        component_usage::exclusive(root)?,
    ];
    check_local_processes(root)?;
    let runtime = platform_linux::services(root.clone()).wine.runtime;
    // If an earlier manager was interrupted, recover only through its exact
    // recorded server identity, and never force-stop Wine to make reset pass.
    let base = root.join("environments");
    if base.exists() {
        own_dir(&base)?;
        for e in fs::read_dir(&base)? {
            let parent = e?.path();
            if !parent
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| {
                    n.starts_with("env-")
                        && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
            {
                return Err(err(
                    "cleanup_pending",
                    format!("Unrecognized environment directory: {}", parent.display()),
                ));
            }
            own_dir(&parent)?;
            if parent.join(".session-active").exists() {
                runtime.verify_prefix_recovery(&parent.join("prefix"))?;
            }
        }
    }
    let (parents, leases) = component_usage::lock_environments(root)?;
    locks.extend(leases);
    for parent in parents {
        let prefix = parent.join("prefix");
        if prefix.exists() {
            own_dir(&prefix)?;
            if fs::read_dir(&prefix)?.next().transpose()?.is_some() {
                runtime.check_stopped(&prefix, runner_binding::read(&parent)?.as_deref())?;
            }
        }
    }
    let pnt = root.join("pocketnt");
    if pnt.exists() {
        own_dir(&pnt)?;
        locks.push(lock_file(&pnt.join(".install.lock"))?);
        let bottles = pnt.join("bottles");
        if bottles.exists() {
            own_dir(&bottles)?;
            for e in fs::read_dir(&bottles)? {
                let b = e?.path();
                own_dir(&b)?;
                locks.push(lock_file(&b.join(".launch.lock"))?);
            }
        }
    }
    let catalog_lock = lock_file(&root.join(".catalog.lock"))?;
    locks.push(catalog_lock);
    let rechecked = library_plan(root)?;
    if rechecked
        .targets
        .iter()
        .map(|t| (&t.path, t.device, t.inode, t.directory))
        .collect::<Vec<_>>()
        != plan
            .targets
            .iter()
            .map(|t| (&t.path, t.device, t.inode, t.directory))
            .collect::<Vec<_>>()
        || rechecked.desktop_entries != plan.desktop_entries
    {
        return Err(err(
            "cleanup_changed",
            "Library contents changed while acquiring locks; preview again",
        ));
    }
    let application_ids = JsonStorage::new(root.clone())
        .cleanup_catalog()?
        .into_iter()
        .map(|a| a.id)
        .collect();
    for target in &plan.targets {
        let m = fs::symlink_metadata(&target.path)?;
        if (m.dev(), m.ino(), m.is_dir()) != (target.device, target.inode, target.directory) {
            return Err(err(
                "cleanup_changed",
                "Managed data changed since preview; run preview again",
            ));
        }
        if target.directory {
            deletion_linux::validate_tree(&target.path)?;
        } else {
            let _ = owned_file(&target.path)?;
        }
    }
    Ok(LockedLibrary {
        plan,
        _locks: locks,
        application_ids,
    })
}
fn clear_library(locked: LockedLibrary) -> Result<serde_json::Value> {
    let root = &locked.plan.root;
    if locked.plan.targets.is_empty() && locked.plan.desktop_entries.is_empty() {
        return Ok(serde_json::json!({"root":root,"removed":[],"logical_bytes":0}));
    }
    let stage = tempfile::Builder::new()
        .prefix(".cleanup-stage-")
        .tempdir_in(root)?
        .keep();
    let mut removed = Vec::new();
    for t in &locked.plan.targets {
        let name = t.path.file_name().unwrap();
        let dest = stage.join(name);
        fs::rename(&t.path, &dest).map_err(|e| {
            err(
                "cleanup_pending",
                format!(
                    "Cleanup stopped; inspected staged data remains at {}: {e}",
                    stage.display()
                ),
            )
        })?;
        let m = fs::symlink_metadata(&dest)?;
        if (m.dev(), m.ino(), m.is_dir()) != (t.device, t.inode, t.directory) {
            return Err(err(
                "cleanup_pending",
                format!("Path changed; staged data preserved at {}", stage.display()),
            ));
        }
        removed.push(t.path.clone());
    }
    // No symlink targets or nested mounts; verify again after detaching.
    deletion_linux::validate_tree(&stage).map_err(|e| {
        err(
            "cleanup_pending",
            format!(
                "Staged data preserved at {}: {}",
                stage.display(),
                e.message
            ),
        )
    })?;
    fs::remove_dir_all(&stage).map_err(|e| {
        err(
            "cleanup_pending",
            format!("Cleanup incomplete at {}: {e}", stage.display()),
        )
    })?;
    File::open(root)?.sync_all()?;
    let mut entry_errors = Vec::new();
    for id in std::iter::once(None).chain(locked.application_ids.iter().map(|s| Some(s.as_str()))) {
        match crate::desktop_linux::cleanup_entry(root, id) {
            Ok(Some(path)) if locked.plan.desktop_entries.contains(&path) => {
                if let Err(e) = crate::desktop_linux::remove_if_owned(root, id) {
                    entry_errors.push(e.message);
                }
            }
            Ok(_) => {}
            Err(e) => entry_errors.push(e.message),
        }
    }
    Ok(
        serde_json::json!({"root":root,"removed":removed,"logical_bytes":locked.plan.logical_bytes,"desktop_entry_warnings":entry_errors}),
    )
}
pub(crate) fn apply(
    current: &Path,
    explicit: &[PathBuf],
    confirmation: &str,
) -> Result<serde_json::Value> {
    let plan = preview(current, explicit)?;
    if confirmation != plan.confirmation {
        return Err(err(
            "cleanup_changed",
            "Cleanup preview changed; review it again",
        ));
    }
    if !plan.blocked.is_empty() {
        return Err(err("cleanup_blocked", plan.blocked.join("\n")));
    }
    // Preflight every selected library before deleting anything.
    let mut locked = Vec::new();
    for lib in plan.libraries {
        if !lib.targets.is_empty() || !lib.desktop_entries.is_empty() {
            locked.push(lock_library(lib)?);
        }
    }
    let mut outcomes = Vec::new();
    for lib in locked {
        match clear_library(lib) {
            Ok(v) => outcomes.push(v),
            Err(e) => {
                return Err(err(
                    "cleanup_partial",
                    format!(
                        "Completed: {}. Remaining cleanup stopped: {}",
                        serde_json::to_string(&outcomes)?,
                        e.message
                    ),
                ));
            }
        }
    }
    Ok(serde_json::json!({"completed":outcomes,"unavailable":plan.unavailable}))
}
pub(crate) fn interactive(current: &Path, explicit: &[PathBuf]) -> Result<serde_json::Value> {
    let plan = preview(current, explicit)?;
    println!("Wine Cellar · Test data cleanup (offline)");
    for lib in &plan.libraries {
        println!(
            "\nLibrary: {} — {:.2} GiB logical data",
            lib.root.display(),
            lib.logical_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
        );
        for target in &lib.targets {
            println!(
                "  DELETE {} ({:.1} MiB)",
                target.path.display(),
                target.logical_bytes as f64 / (1024.0 * 1024.0)
            );
        }
        for path in &lib.desktop_entries {
            println!("  DELETE desktop entry {}", path.display());
        }
        for path in &lib.preserved {
            println!("  KEEP {}", path.display());
        }
    }
    for path in &plan.unavailable {
        println!("  UNAVAILABLE (not cleaned) {}", path.display());
    }
    for reason in &plan.blocked {
        println!("  BLOCKED {reason}");
    }
    println!(
        "Mapped external drives, external EXEs, unknown files and library roots are kept. No automatic backup."
    );
    if !plan.blocked.is_empty() {
        return Err(err(
            "cleanup_blocked",
            "Resolve blocked libraries or explicitly choose a safe library first",
        ));
    }
    if plan
        .libraries
        .iter()
        .all(|l| l.targets.is_empty() && l.desktop_entries.is_empty())
    {
        return Ok(serde_json::json!({"completed":[],"unavailable":plan.unavailable}));
    }
    print!("Permanently delete managed test data in the listed libraries? Type DELETE TEST DATA: ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    if line.trim() != "DELETE TEST DATA" {
        return Ok(serde_json::json!({"cancelled":true}));
    }
    apply(current, explicit, &plan.confirmation)
}
