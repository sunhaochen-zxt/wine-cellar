// SPDX-License-Identifier: GPL-3.0-only
//! Versioned, bounded streaming archive. Import is always into a fresh private
//! directory; no source or destination symlink is ever followed by extraction.
use crate::{
    components::TaskStatus,
    contracts::{RuntimeService, StorageService},
    domain::{Application, CellarError, Environment, Result},
    portable::{BackupOperation, BackupTask},
    snapshot_linux::{plain_dir, quiescent, sync_dir},
    snapshot_tree::{
        MAX_BYTES, MAX_DEPTH, MAX_OBJECTS, PortableEntry, PortableKind, TreeDigest, TreeSink,
        portable_tree, walk_external_prefix, walk_tree,
    },
    storage::{JsonStorage, validate_name},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs::{self, File, FileTimes, OpenOptions, Permissions},
    io::{BufReader, BufWriter, Read, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink},
    },
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use xattr::FileExt;

pub(crate) const MAGIC: &[u8] = b"WINECELLAR-BACKUP-V1\0";
const MAX_FRAME: usize = 8 * 1024 * 1024;
const MAX_METADATA: u64 = 256 * 1024 * 1024;
const MAX_ARCHIVE: u64 = MAX_BYTES + MAX_METADATA;
const MAX_TASKS: usize = 64;

fn error(code: &str, message: impl Into<String>) -> CellarError {
    CellarError::new(code, message)
}
fn invalid(message: impl Into<String>) -> CellarError {
    error("invalid_backup", message)
}
fn unique(prefix: &str) -> Result<String> {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| invalid("System clock error"))?
        .as_nanos();
    Ok(format!("{prefix}-{}-{n}", std::process::id()))
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    environment: Environment,
    managed_runtime_id: Option<String>,
    source_prefix: String,
    applications: Vec<Application>,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Frame {
    Entry(PortableEntry),
    End {
        tree: TreeDigest,
        manifest_sha256: String,
    },
}

fn frame_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let json = serde_json::to_vec(value)?;
    if json.len() > MAX_FRAME {
        return Err(invalid("Backup metadata exceeds frame limit"));
    }
    Ok(json)
}
fn write_frame(out: &mut dyn Write, bytes: &[u8]) -> Result<()> {
    out.write_all(&(bytes.len() as u32).to_le_bytes())?;
    out.write_all(bytes)?;
    Ok(())
}
fn read_frame<T: DeserializeOwned>(input: &mut dyn Read) -> Result<(T, Vec<u8>)> {
    let mut length = [0; 4];
    input
        .read_exact(&mut length)
        .map_err(|_| invalid("Truncated backup frame"))?;
    let size = u32::from_le_bytes(length) as usize;
    if size == 0 || size > MAX_FRAME {
        return Err(invalid("Backup metadata frame exceeds limit"));
    }
    let mut bytes = vec![0; size];
    input
        .read_exact(&mut bytes)
        .map_err(|_| invalid("Truncated backup metadata"))?;
    let value = serde_json::from_slice(&bytes)
        .map_err(|e| invalid(format!("Malformed backup metadata: {e}")))?;
    Ok((value, bytes))
}
fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

struct ArchiveWriter<'a> {
    out: &'a mut dyn Write,
    total: u64,
    metadata_total: u64,
}
impl ArchiveWriter<'_> {
    fn add(&mut self, count: u64) -> Result<()> {
        self.total = self
            .total
            .checked_add(count)
            .filter(|v| *v <= MAX_ARCHIVE)
            .ok_or_else(|| invalid("Backup archive exceeds 64 GiB plus bounded metadata limit"))?;
        Ok(())
    }
}
impl TreeSink for ArchiveWriter<'_> {
    fn entry(&mut self, entry: &PortableEntry) -> Result<()> {
        let bytes = frame_bytes(&Frame::Entry(entry.clone()))?;
        self.add(bytes.len() as u64 + 4)?;
        self.metadata_total += bytes.len() as u64 + 4;
        if self.metadata_total > MAX_METADATA {
            return Err(invalid("Backup metadata exceeds 256 MiB"));
        }
        write_frame(self.out, &bytes)
    }
    fn bytes(&mut self, data: &[u8]) -> Result<()> {
        self.add(data.len() as u64)?;
        self.out.write_all(data)?;
        Ok(())
    }
}
fn path_bytes(bytes: &[u8]) -> Result<PathBuf> {
    if bytes.is_empty() || bytes.len() > 4096 || bytes.contains(&0) {
        return Err(invalid("Invalid archive path length"));
    }
    Ok(PathBuf::from(OsString::from_vec(bytes.to_vec())))
}
fn rel_path(bytes: &[u8]) -> Result<PathBuf> {
    let path = path_bytes(bytes)?;
    let p = path.components().collect::<Vec<_>>();
    if p.is_empty()
        || p.len() > MAX_DEPTH + 1
        || !p.iter().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(invalid("Archive path is not a bounded relative path"));
    }
    // Require a unique canonical spelling (prevent aliases of a prior path).
    let normalized = p.iter().map(|c| c.as_os_str()).collect::<PathBuf>();
    if normalized.as_os_str().as_bytes() != bytes {
        return Err(invalid("Noncanonical archive path"));
    }
    Ok(path)
}
fn valid_absolute(path: &Path) -> bool {
    path.is_absolute()
        && path
            .components()
            .all(|p| matches!(p, Component::RootDir | Component::Normal(_)))
}
fn mode_ok(mode: u32) -> bool {
    mode & !0o777 == 0
}
fn modified(entry: &PortableEntry) -> Result<FileTimes> {
    let (seconds, nanos) = entry
        .mtime
        .ok_or_else(|| invalid("Missing file modification time"))?;
    if !(0..1_000_000_000).contains(&nanos) {
        return Err(invalid("Invalid metadata timestamp"));
    }
    let span = Duration::from_secs(seconds.unsigned_abs());
    let time = if seconds >= 0 {
        UNIX_EPOCH.checked_add(span)
    } else {
        UNIX_EPOCH.checked_sub(span)
    }
    .and_then(|t| t.checked_add(Duration::from_nanos(nanos as u64)))
    .ok_or_else(|| invalid("Timestamp out of range"))?;
    Ok(FileTimes::new().set_modified(time))
}
fn validate_attrs(entry: &PortableEntry) -> Result<()> {
    let mut names = HashSet::new();
    let mut total = 0usize;
    if entry.attrs.len() > 1024 {
        return Err(invalid("Too many archive attributes"));
    }
    for (name, value) in &entry.attrs {
        total = total.saturating_add(name.len()).saturating_add(value.len());
        if name.len() <= 5
            || name.len() > 255
            || !name.starts_with(b"user.")
            || name.contains(&0)
            || !names.insert(name)
            || total > 1024 * 1024
        {
            return Err(invalid(
                "Unsupported or oversized portable extended attributes",
            ));
        }
    }
    Ok(())
}
fn apply_attrs(file: &File, entry: &PortableEntry) -> Result<()> {
    for (name, value) in &entry.attrs {
        file.set_xattr(OsString::from_vec(name.clone()), value)?;
    }
    Ok(())
}
fn finish_metadata(file: &File, entry: &PortableEntry) -> Result<()> {
    if !mode_ok(entry.mode) {
        return Err(invalid("Unsafe permission bits"));
    }
    file.set_permissions(Permissions::from_mode(entry.mode))?;
    apply_attrs(file, entry)?;
    file.set_times(modified(entry)?)?;
    file.sync_all()?;
    Ok(())
}
fn open_regular(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Backup path must be a regular file"));
    }
    Ok(file)
}
fn validate_top(rel: &Path, kind: &PortableKind) -> Result<()> {
    let mut components = rel.components();
    let first = components.next().unwrap().as_os_str().as_bytes();
    match first {
        b"prefix" | b".dxvk" | b".vkd3d" | b".nvapi" => {
            if components.next().is_none() && *kind != PortableKind::Directory {
                return Err(invalid("Expected directory in backup tree"));
            }
        }
        b".runner-binding.json" => {
            if components.next().is_some() || *kind != PortableKind::File {
                return Err(invalid("Invalid runner binding record"));
            }
        }
        _ => return Err(invalid("Unexpected root-level backup data")),
    }
    Ok(())
}

struct Extracted {
    symlinks: Vec<(PathBuf, PathBuf)>,
    app_files: HashMap<PathBuf, PortableKind>,
}
fn extract(
    input: &mut dyn Read,
    target: &Path,
    manifest_sha: &str,
    work: &Work,
) -> Result<Extracted> {
    let mut seen = HashMap::<PathBuf, PortableKind>::new();
    let mut dirs = Vec::new();
    let mut symlinks = Vec::new();
    let mut total = 0u64;
    let mut metadata_total = 0u64;
    loop {
        work.check()?;
        let (frame, frame_data) = read_frame::<Frame>(input)?;
        metadata_total += frame_data.len() as u64 + 4;
        if metadata_total > MAX_METADATA {
            return Err(invalid("Backup metadata exceeds 256 MiB"));
        }
        let entry = match frame {
            Frame::End {
                tree,
                manifest_sha256,
            } => {
                if manifest_sha != manifest_sha256
                    || tree.bytes != total
                    || tree.objects != seen.len() as u64
                {
                    return Err(invalid("Backup metadata or record counts do not match"));
                }
                if input.read(&mut [0u8; 1])? != 0 {
                    return Err(invalid("Trailing data after backup terminator"));
                }
                for (rel, info) in dirs.into_iter().rev() {
                    let file = OpenOptions::new()
                        .read(true)
                        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
                        .open(target.join(rel))?;
                    finish_metadata(&file, &info)?;
                }
                work.phase("verifying_import");
                let calculated = portable_tree(target, None, &mut |bytes| work.progress(bytes))?;
                if calculated != tree {
                    return Err(error(
                        "backup_checksum_mismatch",
                        "Backup tree checksum does not match",
                    ));
                }
                return Ok(Extracted {
                    symlinks,
                    app_files: seen,
                });
            }
            Frame::Entry(entry) => entry,
        };
        if seen.len() as u64 >= MAX_OBJECTS {
            return Err(invalid("Too many backup objects"));
        }
        let rel = rel_path(&entry.path)?;
        validate_top(&rel, &entry.kind)?;
        if seen.contains_key(&rel) {
            return Err(invalid("Duplicate backup object"));
        }
        let parent = rel.parent().unwrap();
        if !parent.as_os_str().is_empty() && seen.get(parent) != Some(&PortableKind::Directory) {
            return Err(invalid(
                "Backup object parent must be a previously created plain directory",
            ));
        }
        validate_attrs(&entry)?;
        let path = target.join(&rel);
        if !mode_ok(entry.mode) {
            return Err(invalid("Unsafe backup permissions"));
        }
        if entry.kind != PortableKind::File && entry.size != 0 {
            return Err(invalid("Only file entries may contain data"));
        }
        match entry.kind {
            PortableKind::Directory => {
                if entry.target.is_some() {
                    return Err(invalid("Directory entry has a link target"));
                }
                fs::create_dir(&path)?;
                fs::set_permissions(&path, Permissions::from_mode(0o700))?;
                dirs.push((rel.clone(), entry.clone()));
            }
            PortableKind::File => {
                if entry.target.is_some() {
                    return Err(invalid("File entry has a link target"));
                }
                if total.checked_add(entry.size).is_none_or(|n| n > MAX_BYTES) {
                    return Err(invalid("Backup payload exceeds 64 GiB"));
                }
                let mut f = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(&path)?;
                let mut remaining = entry.size;
                let mut buf = [0; 128 * 1024];
                while remaining > 0 {
                    let n = remaining.min(buf.len() as u64) as usize;
                    input
                        .read_exact(&mut buf[..n])
                        .map_err(|_| invalid("Truncated backup file"))?;
                    f.write_all(&buf[..n])?;
                    remaining -= n as u64;
                    total += n as u64;
                    work.progress(total)?;
                }
                finish_metadata(&f, &entry)?;
            }
            PortableKind::Symlink => {
                if entry.mode != 0 || entry.mtime.is_some() {
                    return Err(invalid("Unexpected symlink metadata"));
                }
                let link = path_bytes(
                    entry
                        .target
                        .as_deref()
                        .ok_or_else(|| invalid("Missing symlink target"))?,
                )?;
                symlink(&link, &path)?;
                for (name, value) in &entry.attrs {
                    xattr::set(&path, OsString::from_vec(name.clone()), value)?;
                }
                symlinks.push((rel.clone(), link));
            }
            PortableKind::Hardlink => {
                if entry.mtime.is_some() || !entry.attrs.is_empty() {
                    return Err(invalid("Unexpected hardlink metadata"));
                }
                let link = rel_path(
                    entry
                        .target
                        .as_deref()
                        .ok_or_else(|| invalid("Missing hardlink target"))?,
                )?;
                if seen.get(&link) != Some(&PortableKind::File) {
                    return Err(invalid("Hardlink target must be a previous regular file"));
                }
                let source = target.join(link);
                if fs::symlink_metadata(&source)?.mode() & 0o777 != entry.mode {
                    return Err(invalid("Hardlink mode differs from its target"));
                }
                fs::hard_link(source, &path)?;
            }
        }
        seen.insert(rel, entry.kind);
    }
}

fn is_plain_prefix_path(root: &Path, path: &Path, directory: bool) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    let mut current = root.to_path_buf();
    for part in relative.components() {
        let Component::Normal(name) = part else {
            return false;
        };
        current.push(name);
        let Ok(meta) = fs::symlink_metadata(&current) else {
            return false;
        };
        if meta.file_type().is_symlink() || (!meta.is_dir() && current != path) {
            return false;
        }
    }
    fs::symlink_metadata(current).is_ok_and(|meta| {
        if directory {
            meta.is_dir()
        } else {
            meta.is_file()
        }
    })
}
fn rebase_cwd(
    settings: &mut crate::launch_settings::LaunchSettings,
    old: &Path,
    staged: &Path,
    new: &Path,
) -> Result<bool> {
    let mut omitted = false;
    if let Some(cwd) = &settings.working_directory
        && !cwd.is_empty()
    {
        let candidate = Path::new(cwd);
        let relative = candidate
            .strip_prefix(old)
            .ok()
            .filter(|r| r.components().all(|p| matches!(p, Component::Normal(_))));
        if let Some(relative) = relative
            && is_plain_prefix_path(staged, &staged.join(relative), true)
        {
            settings.working_directory = Some(
                new.join(relative)
                    .to_str()
                    .ok_or_else(|| invalid("Non-UTF8 destination path"))?
                    .into(),
            );
        } else {
            settings.working_directory = None;
            omitted = true;
        }
    }
    settings.validate()?;
    Ok(omitted)
}
fn executable_relative<'a>(path: &'a Path, old: &Path) -> Option<&'a Path> {
    path.strip_prefix(old).ok().filter(|rel| {
        !rel.as_os_str().is_empty()
            && rel.components().all(|p| matches!(p, Component::Normal(_)))
            && rel
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    })
}
fn validate_graphics(environment: &Environment) -> Result<()> {
    // Verify component keys and checksums are bounded and structurally safe.
    for lock in [&environment.dxvk, &environment.vkd3d, &environment.nvapi]
        .into_iter()
        .flatten()
    {
        let key = &lock.key;
        if lock.artifact_sha256.len() != 64
            || !lock
                .artifact_sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || [&key.id, &key.version, &key.os, &key.arch, &key.abi]
                .into_iter()
                .any(|v| {
                    v.is_empty()
                        || v.len() > 128
                        || !v
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-.+".contains(&b))
                })
        {
            return Err(invalid("Invalid component selection in backup"));
        }
    }
    if environment.vkd3d.is_some()
        && !environment
            .dxvk
            .as_ref()
            .is_some_and(crate::components::dxvk_supports_vkd3d)
    {
        return Err(invalid("VKD3D backup has no compatible DXVK selection"));
    }
    if environment.nvapi.is_some()
        && !environment
            .dxvk
            .as_ref()
            .is_some_and(crate::components::dxvk_supports_nvapi)
    {
        return Err(invalid(
            "DXVK-NVAPI backup has no compatible DXVK selection",
        ));
    }
    Ok(())
}
fn rebase_manifest(
    mut manifest: Manifest,
    stage: &Path,
    final_path: &Path,
    new_id: String,
    name: &str,
    extracted: Extracted,
    external: bool,
) -> Result<(Environment, Vec<Application>, Vec<String>)> {
    crate::programs::validate_ignored(&manifest.environment.ignored_programs)?;
    let old = PathBuf::from(&manifest.source_prefix);
    if !(1..=2).contains(&manifest.schema_version)
        || !valid_absolute(&old)
        || (!external && old.file_name().is_none_or(|n| n != "prefix"))
        || manifest.applications.len() > 4096
    {
        return Err(invalid("Invalid portable environment metadata"));
    }
    let prefix = stage.join("prefix");
    let new_prefix = final_path.join("prefix");
    let binding = crate::runner_binding::read(stage)?;
    if binding != manifest.managed_runtime_id {
        return Err(invalid("Runner binding differs from backup manifest"));
    }
    quiescent(&prefix)?;
    let mut warnings = Vec::new();
    let mut omitted_commands =
        usize::from(manifest.environment.launch_settings.clear_host_commands());
    let mut omitted_dirs = 0;
    if rebase_cwd(
        &mut manifest.environment.launch_settings,
        &old,
        &prefix,
        &new_prefix,
    )? {
        omitted_dirs += 1;
    }
    validate_graphics(&manifest.environment)?;
    let old_id = manifest.environment.id.clone();
    manifest.environment.id = new_id.clone();
    manifest.environment.name = validate_name(name)?.to_owned();
    manifest.environment.managed_runtime_id = binding.clone();
    let mut applications = Vec::new();
    let mut omitted_apps = 0;
    let mut seen_names = HashSet::new();
    for mut app in manifest.applications {
        if app.launch.environment_id != old_id {
            return Err(invalid("Shortcut belongs to another environment"));
        }
        validate_name(&app.name)?;
        if !seen_names.insert(app.name.to_ascii_lowercase()) {
            return Err(invalid("Duplicate application names"));
        }
        let Some(rel) = executable_relative(Path::new(&app.launch.executable), &old) else {
            omitted_apps += 1;
            continue;
        };
        if !matches!(
            extracted.app_files.get(&PathBuf::from("prefix").join(rel)),
            Some(PortableKind::File | PortableKind::Hardlink)
        ) || !is_plain_prefix_path(&prefix, &prefix.join(rel), false)
        {
            omitted_apps += 1;
            continue;
        }
        app.launch.executable = new_prefix
            .join(rel)
            .to_str()
            .ok_or_else(|| invalid("Non-UTF8 destination path"))?
            .into();
        // A discovered icon is a separate, optional local file. Never
        // retain an old or external icon path from imported backup metadata.
        app.icon_path = app.icon_path.as_deref().and_then(|path| {
            let relative = Path::new(path).strip_prefix(&old).ok()?;
            if relative.as_os_str().is_empty()
                || !relative
                    .components()
                    .all(|part| matches!(part, Component::Normal(_)))
                || !relative
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|v| {
                        ["exe", "dll", "ico"]
                            .iter()
                            .any(|kind| v.eq_ignore_ascii_case(kind))
                    })
                || !matches!(
                    extracted
                        .app_files
                        .get(&PathBuf::from("prefix").join(relative)),
                    Some(PortableKind::File | PortableKind::Hardlink)
                )
                || !is_plain_prefix_path(&prefix, &prefix.join(relative), false)
            {
                return None;
            }
            Some(new_prefix.join(relative).to_str()?.to_owned())
        });
        if app.icon_path.is_none() {
            app.icon_index = None;
        }
        if rebase_cwd(&mut app.launch.launch_settings, &old, &prefix, &new_prefix)? {
            omitted_dirs += 1;
        }
        omitted_commands += usize::from(app.launch.launch_settings.clear_host_commands());
        crate::storage::validate_saved_launch(&app.launch)?;
        app.launch.environment_id = new_id.clone();
        app.id = unique("app")?;
        applications.push(app);
    }
    // Restore mapping *text* only. Never read or resolve an external link.
    // Rebase absolute links pointing inside the old prefix after checksum verification.
    let mut external = 0;
    for (rel, link) in extracted.symlinks {
        if link.is_absolute() {
            if let Ok(relative) = link.strip_prefix(&old)
                && relative
                    .components()
                    .all(|p| matches!(p, Component::Normal(_)))
            {
                let path = stage.join(&rel);
                let attrs = xattr::list(&path)?
                    .map(|n| {
                        Ok((
                            n.clone(),
                            xattr::get(&path, &n)?
                                .ok_or_else(|| invalid("Link xattr disappeared"))?,
                        ))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let parent = path.parent().unwrap();
                let file = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
                    .open(parent)?;
                let before = file.metadata()?;
                fs::remove_file(&path)?;
                symlink(new_prefix.join(relative), &path)?;
                for (name, value) in attrs {
                    xattr::set(&path, name, &value)?;
                }
                file.set_times(FileTimes::new().set_modified(before.modified()?))?;
                file.sync_all()?;
            } else {
                external += 1;
            }
        }
    }
    if omitted_apps > 0 {
        warnings.push(format!(
            "{omitted_apps} external or missing application shortcuts were not imported"
        ));
    }
    if omitted_commands > 0 {
        warnings.push(format!("Host wrappers and hooks were cleared from {omitted_commands} imported/duplicated settings; explicitly select trusted local executables again"));
    }
    if omitted_dirs > 0 {
        warnings.push(format!(
            "{omitted_dirs} nonportable working directories were reset"
        ));
    }
    if external > 0 {
        warnings.push(format!("{external} absolute external symlink mappings retained as text; review their targets before launching"));
    }
    warnings.push("Runner and component packages are not included. Install the recorded versions if missing. Opaque arguments and environment variables are unchanged.".into());
    Ok((manifest.environment, applications, warnings))
}

struct Work {
    state: Mutex<BackupTask>,
    cancel: AtomicBool,
}
impl Work {
    fn check(&self) -> Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            Err(error("cancelled", "Portable backup cancelled"))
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
        self.state.lock().unwrap().bytes_processed = bytes;
        Ok(())
    }
    fn complete(&self, result: Result<(Option<Environment>, Vec<String>)>) {
        let mut s = self.state.lock().unwrap();
        s.phase = "complete".into();
        match result {
            Ok((environment, warnings)) => {
                s.status = TaskStatus::Succeeded;
                if let Some(e) = &environment {
                    s.environment_id = Some(e.id.clone());
                }
                s.environment = environment;
                s.warnings = warnings;
            }
            Err(e) => {
                s.status = if e.code == "cancelled" {
                    TaskStatus::Cancelled
                } else {
                    TaskStatus::Failed
                };
                s.error = Some(e);
            }
        }
    }
}
enum Request {
    Duplicate {
        environment_id: String,
        name: String,
    },
    ExportConfig {
        environment_id: String,
        path: PathBuf,
    },
    ImportConfig {
        path: PathBuf,
        name: String,
    },
    ImportExternal {
        path: PathBuf,
        name: String,
        confirmed_stopped: bool,
    },
    Export {
        environment_id: String,
        path: PathBuf,
    },
    Import {
        path: PathBuf,
        name: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    schema_version: u32,
    name: String,
    template: crate::domain::Template,
    dxvk: Option<crate::components::LockedDxvk>,
    vkd3d: Option<crate::components::LockedVkd3d>,
    nvapi: Option<crate::components::LockedNvapi>,
    launch_settings: crate::launch_settings::LaunchSettings,
    sync: crate::launch_settings::SyncPreference,
}
fn export_config(
    root: &Path,
    id: &str,
    path: &Path,
    work: &Work,
) -> Result<(Option<Environment>, Vec<String>)> {
    let (environment, _) = JsonStorage::new(root.to_path_buf()).portable_metadata(id)?;
    let (parent, destination) = export_destination(root, path)?;
    let mut settings = environment.launch_settings;
    settings.working_directory = None;
    settings.clear_host_commands();
    let config = Config {
        schema_version: 1,
        name: environment.name,
        template: environment.template,
        dxvk: environment.dxvk,
        vkd3d: environment.vkd3d,
        nvapi: environment.nvapi,
        launch_settings: settings,
        sync: environment.sync,
    };
    let bytes = frame_bytes(&config)?;
    let mut tmp = tempfile::NamedTempFile::new_in(&parent)?;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;
    let _publish = work.state.lock().unwrap();
    work.check()?;
    tmp.persist_noclobber(destination)
        .map_err(|e| error("backup_publish_failed", e.error.to_string()))?;
    sync_dir(&parent)?;
    Ok((None, vec!["Configuration only: no prefix files, shortcuts, runner binding, working directory or host commands. Review opaque environment variables on import.".into()]))
}
fn import_config(
    root: &Path,
    path: &Path,
    name: &str,
    work: &Work,
) -> Result<(Option<Environment>, Vec<String>)> {
    let mut file = open_regular(path)?;
    let before = file.metadata()?;
    let mut bytes = vec![];
    (&mut file)
        .take(MAX_FRAME as u64 + 1)
        .read_to_end(&mut bytes)?;
    let after = file.metadata()?;
    if before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err(invalid("Configuration file changed while reading"));
    }
    if bytes.len() > MAX_FRAME {
        return Err(invalid("Configuration file exceeds 8 MiB"));
    }
    let mut config: Config = serde_json::from_slice(&bytes)
        .map_err(|e| invalid(format!("Invalid environment configuration: {e}")))?;
    if config.schema_version != 1 {
        return Err(invalid("Unsupported environment configuration schema"));
    }
    validate_name(&config.name)?;
    config.launch_settings.working_directory = None;
    config.launch_settings.clear_host_commands();
    config.launch_settings.validate()?;
    let id = unique("env")?;
    let environment = Environment {
        id: id.clone(),
        name: validate_name(name)?.to_owned(),
        template: config.template,
        dxvk: config.dxvk,
        vkd3d: config.vkd3d,
        nvapi: config.nvapi,
        launch_settings: config.launch_settings,
        sync: config.sync,
        managed_runtime_id: None,
        default_runtime_id: None,
        ignored_programs: vec![],
    };
    validate_graphics(&environment)?;
    let (env_root, _stage, data) = new_stage(root)?;
    plain_dir(&data.join("prefix"), true)?;
    publish(root, environment, vec![], &data, &env_root.join(id), work,
        vec!["Fresh environment; runner binding, applications and host wrappers/hooks are not imported. Install required components manually and review settings before launching.".into()])
}
struct MetadataCollector(Extracted);
impl TreeSink for MetadataCollector {
    fn entry(&mut self, entry: &PortableEntry) -> Result<()> {
        let path = rel_path(&entry.path)?;
        if entry.kind == PortableKind::Symlink {
            self.0.symlinks.push((
                path.clone(),
                path_bytes(
                    entry
                        .target
                        .as_ref()
                        .ok_or_else(|| invalid("Missing symlink target"))?,
                )?,
            ));
        }
        self.0.app_files.insert(path, entry.kind.clone());
        Ok(())
    }
    fn bytes(&mut self, _: &[u8]) -> Result<()> {
        Ok(())
    }
}
fn collected(stage: &Path, work: &Work) -> Result<Extracted> {
    let mut collector = MetadataCollector(Extracted {
        symlinks: vec![],
        app_files: HashMap::new(),
    });
    portable_tree(stage, Some(&mut collector), &mut |b| work.progress(b))?;
    Ok(collector.0)
}
fn publish(
    root: &Path,
    environment: Environment,
    applications: Vec<Application>,
    data: &Path,
    destination: &Path,
    work: &Work,
    warnings: Vec<String>,
) -> Result<(Option<Environment>, Vec<String>)> {
    sync_dir(data)?;
    work.phase("publishing_environment");
    let _publish = work.state.lock().unwrap();
    work.check()?;
    JsonStorage::new(root.to_path_buf()).publish_portable(
        environment.clone(),
        applications,
        data,
        destination,
    )?;
    Ok((Some(environment), warnings))
}
fn duplicate(
    root: &Path,
    runtime: &dyn RuntimeService,
    id: &str,
    name: &str,
    work: &Work,
) -> Result<(Option<Environment>, Vec<String>)> {
    let storage = JsonStorage::new(root.to_path_buf());
    let prefix = storage.prefix(id)?;
    let live = prefix.parent().unwrap();
    let _lease = crate::prefix_lock::acquire(&prefix)?;
    quiescent(&prefix)?;
    let (environment, applications) = storage.portable_metadata(id)?;
    runtime.check_stopped(&prefix, environment.managed_runtime_id.as_deref())?;
    let (env_root, _stage, data) = new_stage(root)?;
    work.phase("copying_prefix");
    let digest = walk_tree(live, Some(&data), false, &mut |b| work.progress(b))?;
    work.phase("checking_source");
    if walk_tree(live, None, false, &mut |b| work.progress(b))? != digest
        || walk_tree(&data, None, false, &mut |b| work.progress(b))? != digest
    {
        return Err(error("prefix_changed", "Prefix changed during duplication"));
    }
    quiescent(&prefix)?;
    runtime.check_stopped(&prefix, environment.managed_runtime_id.as_deref())?;
    if storage.portable_metadata(id)? != (environment.clone(), applications.clone()) {
        return Err(error(
            "environment_changed",
            "Environment settings changed during duplication",
        ));
    }
    let manifest = Manifest {
        schema_version: 2,
        managed_runtime_id: environment.managed_runtime_id.clone(),
        source_prefix: prefix
            .to_str()
            .ok_or_else(|| invalid("Prefix path not UTF-8"))?
            .into(),
        environment,
        applications,
    };
    let new_id = unique("env")?;
    let destination = env_root.join(&new_id);
    let extracted = collected(&data, work)?;
    let (environment, applications, warnings) = rebase_manifest(
        manifest,
        &data,
        &destination,
        new_id,
        name,
        extracted,
        false,
    )?;
    publish(
        root,
        environment,
        applications,
        &data,
        &destination,
        work,
        warnings,
    )
}
/// Recognize alternate Cellar libraries from their existing storage files,
/// not from directory names alone. This is a bounded ancestor-path check;
/// never scan other libraries or open their catalogs.
fn known_library(root: &Path) -> bool {
    let present = |name| fs::symlink_metadata(root.join(name)).is_ok();
    present(".cellar-storage-root")
        || (present(".catalog.lock") && present("environments.json"))
        || present(".ipc/daemon.lock")
}
fn managed_tree(path: &Path, current_root: &Path) -> bool {
    const INTERNAL: &[&str] = &[
        "environments",
        "snapshots",
        "components",
        ".deletion-pending",
        ".session-history",
        ".ipc",
    ];
    path.ancestors().any(|root| {
        (root == current_root || known_library(root))
            && path
                .strip_prefix(root)
                .ok()
                .and_then(|p| p.components().next())
                .is_some_and(|part| match part {
                    Component::Normal(name) => {
                        INTERNAL.iter().any(|n| name == std::ffi::OsStr::new(n))
                    }
                    _ => false,
                })
    })
}

fn external_import(
    root: &Path,
    path: &Path,
    name: &str,
    confirmed_stopped: bool,
    work: &Work,
) -> Result<(Option<Environment>, Vec<String>)> {
    if !confirmed_stopped {
        return Err(error(
            "external_prefix_active",
            "Confirm that all external Wine programs and its wineserver are stopped before importing",
        ));
    }
    let source = path.canonicalize()?;
    if source != path || !fs::symlink_metadata(path)?.is_dir() {
        return Err(invalid(
            "Select a real absolute prefix directory without symlink ancestors",
        ));
    }
    fs::create_dir_all(root)?;
    let managed_root = root.canonicalize()?;
    if source.starts_with(&managed_root)
        || managed_root.starts_with(&source)
        || managed_tree(&source, &managed_root)
        || known_library(&source)
    {
        return Err(invalid(
            "Use Duplicate in the owning Cellar library or a portable backup to move between libraries; external source may not overlap managed data",
        ));
    }
    for registry in ["system.reg", "user.reg"] {
        if !fs::symlink_metadata(source.join(registry)).is_ok_and(|m| m.is_file()) {
            return Err(error(
                "prefix_not_initialized",
                "Select the actual Wine prefix directory containing regular system.reg and user.reg files",
            ));
        }
    }
    let (env_root, _stage, data) = new_stage(root)?;
    let prefix = data.join("prefix");
    plain_dir(&prefix, true)?;
    work.phase("copying_external_prefix");
    let digest = walk_external_prefix(&source, Some(&prefix), &mut |b| work.progress(b))?;
    work.phase("checking_source");
    if walk_external_prefix(&source, None, &mut |b| work.progress(b))? != digest
        || walk_external_prefix(&prefix, None, &mut |b| work.progress(b))? != digest
    {
        return Err(error(
            "prefix_changed",
            "External Wine prefix changed while copying; close external Wine first",
        ));
    }
    let new_id = unique("env")?;
    let destination = env_root.join(&new_id);
    let environment = Environment {
        id: new_id.clone(),
        name: name.into(),
        template: crate::domain::Template::Custom,
        dxvk: None,
        vkd3d: None,
        nvapi: None,
        launch_settings: Default::default(),
        sync: Default::default(),
        managed_runtime_id: None,
        default_runtime_id: None,
        ignored_programs: vec![],
    };
    let manifest = Manifest {
        schema_version: 2,
        environment,
        managed_runtime_id: None,
        source_prefix: source
            .to_str()
            .ok_or_else(|| invalid("Prefix path not UTF-8"))?
            .into(),
        applications: vec![],
    };
    let extracted = collected(&data, work)?;
    let (environment, apps, mut warnings) =
        rebase_manifest(manifest, &data, &destination, new_id, name, extracted, true)?;
    if fs::symlink_metadata(prefix.join("bottle.yml")).is_ok_and(|m| m.is_file()) {
        warnings.push("Bottles metadata detected and copied as inert data; Bottles runner and settings are not translated.".into());
    }
    warnings.push("Imported external prefix files only. No foreign scripts or Wine were executed. Use compatible system Wine; existing external prefixes remain unbound and cannot be adopted by a managed runner automatically. Foreign launcher metadata, runner bindings, registry references and graphics configuration are not translated. Review external mappings before launch.".into());
    publish(root, environment, apps, &data, &destination, work, warnings)
}

fn export_destination(root: &Path, path: &Path) -> Result<(PathBuf, PathBuf)> {
    let out_parent = path
        .parent()
        .ok_or_else(|| invalid("Backup path has no parent"))?
        .canonicalize()?;
    let managed_root = root.canonicalize()?;
    if managed_tree(&out_parent, &managed_root) {
        return Err(invalid(
            "Choose a backup destination outside managed environment, snapshot, component and internal data directories (including other Cellar libraries)",
        ));
    }
    let destination = out_parent.join(
        path.file_name()
            .ok_or_else(|| invalid("Backup path has no filename"))?,
    );
    if fs::symlink_metadata(&destination).is_ok() {
        return Err(error(
            "backup_exists",
            "Choose a new backup filename; existing files are never overwritten",
        ));
    }
    Ok((out_parent, destination))
}

fn export(
    root: &Path,
    runtime: &dyn RuntimeService,
    environment_id: &str,
    path: &Path,
    work: &Work,
) -> Result<(Option<Environment>, Vec<String>)> {
    let storage = JsonStorage::new(root.to_path_buf());
    let prefix = storage.prefix(environment_id)?;
    let live = prefix.parent().unwrap();
    let _lease = crate::prefix_lock::acquire(&prefix)?;
    quiescent(&prefix)?;
    // Compare the original, unsanitized metadata at the end. Clearing
    // host commands only changes the archived copy, not the source catalog.
    let (environment, applications) = storage.portable_metadata(environment_id)?;
    let mut archived_environment = environment.clone();
    let mut archived_applications = applications.clone();
    archived_environment.launch_settings.clear_host_commands();
    for app in &mut archived_applications {
        app.launch.launch_settings.clear_host_commands();
    }
    runtime.check_stopped(&prefix, environment.managed_runtime_id.as_deref())?;
    let (out_parent, destination) = export_destination(root, path)?;
    let mut tmp = tempfile::NamedTempFile::new_in(&out_parent)?;
    if applications.len() > 4096 {
        return Err(invalid("Too many application shortcuts in one backup"));
    }
    let manifest = Manifest {
        schema_version: 2,
        managed_runtime_id: environment.managed_runtime_id.clone(),
        environment: archived_environment,
        source_prefix: prefix
            .to_str()
            .ok_or_else(|| invalid("Prefix path is not UTF-8"))?
            .into(),
        applications: archived_applications,
    };
    let manifest_bytes = frame_bytes(&manifest)?;
    work.phase("exporting_prefix");
    {
        let mut out = BufWriter::new(tmp.as_file_mut());
        out.write_all(MAGIC)?;
        write_frame(&mut out, &manifest_bytes)?;
        let mut sink = ArchiveWriter {
            out: &mut out,
            total: MAGIC.len() as u64 + manifest_bytes.len() as u64 + 4,
            metadata_total: manifest_bytes.len() as u64 + 4,
        };
        let digest = portable_tree(live, Some(&mut sink), &mut |bytes| work.progress(bytes))?;
        let end = frame_bytes(&Frame::End {
            tree: digest.clone(),
            manifest_sha256: sha(&manifest_bytes),
        })?;
        sink.add(end.len() as u64 + 4)?;
        write_frame(sink.out, &end)?;
        out.flush()?;
        work.phase("checking_source");
        if portable_tree(live, None, &mut |bytes| work.progress(bytes))? != digest {
            return Err(error(
                "prefix_changed",
                "Prefix changed during portable export",
            ));
        }
    }
    quiescent(&prefix)?;
    runtime.check_stopped(&prefix, environment.managed_runtime_id.as_deref())?;
    if storage.portable_metadata(environment_id)? != (environment, applications) {
        return Err(error(
            "environment_changed",
            "Environment settings changed during export",
        ));
    }
    tmp.as_file().sync_all()?;
    let _publish = work.state.lock().unwrap();
    work.check()?;
    tmp.persist_noclobber(destination)
        .map_err(|e| error("backup_publish_failed", e.error.to_string()))?;
    sync_dir(&out_parent)?;
    Ok((None,vec!["Backup contains prefix files and environment metadata only; runner packages, external drive contents and host wrappers/hooks are not included.".into()]))
}
fn new_stage(root: &Path) -> Result<(PathBuf, tempfile::TempDir, PathBuf)> {
    fs::create_dir_all(root)?;
    let env_root = root.canonicalize()?.join("environments");
    plain_dir(&env_root, true)?;
    // The extraction stage is private and its parent must not be replaceable
    // by other local users while absolute staging paths are used.
    for dir in [env_root.parent().unwrap(), env_root.as_path()] {
        let meta = fs::symlink_metadata(dir)?;
        if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o022 != 0 {
            return Err(invalid(
                "Backup import requires an owned, non-shared data directory",
            ));
        }
    }
    let stage = tempfile::Builder::new()
        .prefix(".import-stage-")
        .tempdir_in(&env_root)?;
    let data = stage.path().join("data");
    plain_dir(&data, true)?;
    Ok((env_root, stage, data))
}

fn import(
    root: &Path,
    path: &Path,
    name: &str,
    work: &Work,
) -> Result<(Option<Environment>, Vec<String>)> {
    let file = open_regular(path)?;
    let before = file.metadata()?;
    if before.len() > MAX_ARCHIVE {
        return Err(invalid(
            "Backup archive exceeds 64 GiB plus bounded metadata limit",
        ));
    }
    let mut reader = BufReader::new(file);
    let mut magic = vec![0; MAGIC.len()];
    reader
        .read_exact(&mut magic)
        .map_err(|_| invalid("Truncated backup header"))?;
    if magic != MAGIC {
        return Err(invalid("Unsupported Wine Cellar backup format"));
    }
    let (manifest, bytes) = read_frame::<Manifest>(&mut reader)?;
    if !(1..=2).contains(&manifest.schema_version) {
        return Err(invalid("Unsupported backup schema"));
    }
    let (env_root, _stage, data) = new_stage(root)?;
    work.phase("extracting_prefix");
    let extracted = extract(&mut reader, &data, &sha(&bytes), work)?;
    let after = reader.get_ref().metadata()?;
    if before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err(invalid("Backup file changed during import"));
    }
    let new_id = unique("env")?;
    let final_path = env_root.join(&new_id);
    let (environment, applications, warnings) =
        rebase_manifest(manifest, &data, &final_path, new_id, name, extracted, false)?;
    sync_dir(&data)?;
    work.phase("publishing_environment");
    let _publish = work.state.lock().unwrap();
    work.check()?;
    JsonStorage::new(root.to_path_buf()).publish_portable(
        environment.clone(),
        applications,
        &data,
        &final_path,
    )?;
    Ok((Some(environment), warnings))
}

pub(crate) struct PortableBackups {
    root: PathBuf,
    runtime: Arc<dyn RuntimeService>,
    tasks: Mutex<Vec<Arc<Work>>>,
}
impl PortableBackups {
    pub fn new(root: PathBuf, runtime: Arc<dyn RuntimeService>) -> Self {
        Self {
            root,
            runtime,
            tasks: Mutex::new(vec![]),
        }
    }
    fn start(&self, request: Request) -> Result<BackupTask> {
        let usage = crate::component_store::component_usage_shared(&self.root)?;
        let mut tasks = self.tasks.lock().unwrap();
        if tasks
            .iter()
            .any(|t| !t.state.lock().unwrap().status.terminal())
        {
            return Err(error("backup_busy", "A portable backup is already running"));
        }
        if tasks.len() >= MAX_TASKS {
            tasks.remove(0);
        }
        let (operation, id, path) = match &request {
            Request::Export {
                environment_id,
                path,
            } => (
                BackupOperation::Export,
                Some(environment_id.clone()),
                Some(path),
            ),
            Request::Import { path, .. } => (BackupOperation::Import, None, Some(path)),
            Request::Duplicate { environment_id, .. } => (
                BackupOperation::Duplicate,
                Some(environment_id.clone()),
                None,
            ),
            Request::ExportConfig {
                environment_id,
                path,
            } => (
                BackupOperation::ExportConfig,
                Some(environment_id.clone()),
                Some(path),
            ),
            Request::ImportConfig { path, .. } => (BackupOperation::ImportConfig, None, Some(path)),
            Request::ImportExternal { path, .. } => {
                (BackupOperation::ImportExternal, None, Some(path))
            }
        };
        if path
            .is_some_and(|path| !valid_absolute(path) || path.as_os_str().as_bytes().len() > 4096)
        {
            return Err(invalid("Choose an absolute local backup file path"));
        }
        let state = BackupTask {
            id: unique("backup-task")?,
            operation,
            environment_id: id,
            path: path
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            status: TaskStatus::Running,
            phase: "preparing".into(),
            bytes_processed: 0,
            error: None,
            environment: None,
            warnings: vec![],
        };
        let task = Arc::new(Work {
            state: Mutex::new(state.clone()),
            cancel: AtomicBool::new(false),
        });
        let worker = task.clone();
        let root = self.root.clone();
        let runtime = self.runtime.clone();
        thread::Builder::new()
            .name("cellar-backup".into())
            .spawn(move || {
                let result = match request {
                    Request::Export {
                        environment_id,
                        path,
                    } => export(&root, runtime.as_ref(), &environment_id, &path, &worker),
                    Request::Import { path, name } => import(&root, &path, &name, &worker),
                    Request::Duplicate {
                        environment_id,
                        name,
                    } => duplicate(&root, runtime.as_ref(), &environment_id, &name, &worker),
                    Request::ExportConfig {
                        environment_id,
                        path,
                    } => export_config(&root, &environment_id, &path, &worker),
                    Request::ImportConfig { path, name } => {
                        import_config(&root, &path, &name, &worker)
                    }
                    Request::ImportExternal {
                        path,
                        name,
                        confirmed_stopped,
                    } => external_import(&root, &path, &name, confirmed_stopped, &worker),
                };
                // Keep the component gate until export/import has fully
                // published or rolled back, then report terminal status.
                drop(usage);
                worker.complete(result);
            })?;
        tasks.push(task);
        Ok(state)
    }
    pub fn export(&self, id: &str, path: &str) -> Result<BackupTask> {
        self.start(Request::Export {
            environment_id: id.into(),
            path: path.into(),
        })
    }
    pub fn import(&self, path: &str, name: &str) -> Result<BackupTask> {
        self.start(Request::Import {
            path: path.into(),
            name: validate_name(name)?.into(),
        })
    }
    pub fn duplicate(&self, id: &str, name: &str) -> Result<BackupTask> {
        self.start(Request::Duplicate {
            environment_id: id.into(),
            name: validate_name(name)?.into(),
        })
    }
    pub fn export_config(&self, id: &str, path: &str) -> Result<BackupTask> {
        self.start(Request::ExportConfig {
            environment_id: id.into(),
            path: path.into(),
        })
    }
    pub fn import_config(&self, path: &str, name: &str) -> Result<BackupTask> {
        self.start(Request::ImportConfig {
            path: path.into(),
            name: validate_name(name)?.into(),
        })
    }
    pub fn import_external(
        &self,
        path: &str,
        name: &str,
        confirmed_stopped: bool,
    ) -> Result<BackupTask> {
        self.start(Request::ImportExternal {
            path: path.into(),
            name: validate_name(name)?.into(),
            confirmed_stopped,
        })
    }
    pub fn tasks(&self) -> Result<Vec<BackupTask>> {
        Ok(self
            .tasks
            .lock()
            .unwrap()
            .iter()
            .map(|t| t.state.lock().unwrap().clone())
            .collect())
    }
    pub fn cancel(&self, id: &str) -> Result<BackupTask> {
        let tasks = self.tasks.lock().unwrap();
        let t = tasks
            .iter()
            .find(|t| t.state.lock().unwrap().id == id)
            .ok_or_else(|| error("task_not_found", "Unknown portable backup task"))?;
        let state = t.state.lock().unwrap();
        if !state.status.terminal() {
            t.cancel.store(true, Ordering::Release);
        }
        Ok(state.clone())
    }
    pub fn active(&self) -> bool {
        self.tasks
            .lock()
            .unwrap()
            .iter()
            .any(|t| !t.state.lock().unwrap().status.terminal())
    }
}
