// SPDX-License-Identifier: GPL-3.0-only
//! Stopped-prefix tree copy and deterministic integrity verification. Walk
//! directory descriptors rather than following a prefix's symbolic links.
use crate::domain::{CellarError, Result};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    fs::{self, File, FileTimes, Metadata, OpenOptions, Permissions},
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink},
        },
    },
    path::{Path, PathBuf},
};
use xattr::FileExt;

pub(crate) const MAX_BYTES: u64 = 64 * 1024 * 1024 * 1024;
pub(crate) const MAX_OBJECTS: u64 = 1_000_000;
pub(crate) const MAX_DEPTH: usize = 96;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TreeDigest {
    pub sha256: String,
    pub bytes: u64,
    pub objects: u64,
}
fn err(code: &str, msg: impl Into<String>) -> CellarError {
    CellarError::new(code, msg)
}
fn metadata_same(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.mode() == b.mode()
        && a.uid() == b.uid()
        && a.gid() == b.gid()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
}
fn open_dir(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?)
}
fn preserve_group(file: &File, meta: &Metadata) -> Result<()> {
    if file.metadata()?.gid() != meta.gid()
        && unsafe { libc::fchown(file.as_raw_fd(), u32::MAX, meta.gid()) } != 0
    {
        return Err(err(
            "snapshot_ownership",
            format!(
                "Cannot preserve file group: {}",
                std::io::Error::last_os_error()
            ),
        ));
    }
    Ok(())
}
fn descriptor(dir: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()))
}

// Refuse real and bind-mounted descendants. Drive mappings represented by
// symlinks are copied as links only; their external targets are never read.
pub fn no_nested_mounts(root: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    let bytes = fs::read("/proc/self/mountinfo")?;
    for line in bytes.split(|&b| b == b'\n') {
        let Some(raw) = line.split(|&b| b == b' ').nth(4) else {
            continue;
        };
        let mut decoded = Vec::new();
        let mut i = 0;
        while i < raw.len() {
            if raw[i] == b'\\'
                && i + 3 < raw.len()
                && raw[i + 1..i + 4].iter().all(|b| (b'0'..=b'7').contains(b))
            {
                let v = (raw[i + 1] - b'0') as u16 * 64
                    + (raw[i + 2] - b'0') as u16 * 8
                    + (raw[i + 3] - b'0') as u16;
                if v > 255 {
                    return Err(err("unsafe_snapshot", "Invalid mount metadata"));
                }
                decoded.push(v as u8);
                i += 4;
            } else {
                decoded.push(raw[i]);
                i += 1;
            }
        }
        let mount = PathBuf::from(OsString::from_vec(decoded));
        if mount.starts_with(&root) {
            return Err(err(
                "external_mount",
                "A filesystem is mounted inside the environment; unmount it before snapshotting or restoring",
            ));
        }
    }
    Ok(())
}

type Attributes = Vec<(OsString, Vec<u8>)>;

fn read_attributes(
    names: std::io::Result<xattr::XAttrs>,
    mut get: impl FnMut(&OsStr) -> std::io::Result<Option<Vec<u8>>>,
) -> Result<Attributes> {
    let mut names = match names {
        Ok(names) => names.collect::<Vec<_>>(),
        Err(e) if e.raw_os_error() == Some(libc::EOPNOTSUPP) => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    names.sort();
    if names.len() > 1024 {
        return Err(err("snapshot_limit", "Too many extended attributes"));
    }
    let mut result = Vec::new();
    let mut total = 0usize;
    for name in names {
        let bytes = name.as_bytes();
        // Preserve Wine DOS attributes and user data/ACLs; never duplicate
        // privileged security capabilities or silently discard visible metadata.
        if !bytes.starts_with(b"user.")
            && bytes != b"system.posix_acl_access"
            && bytes != b"system.posix_acl_default"
        {
            return Err(err(
                "unsupported_snapshot_attribute",
                format!("Unsupported extended attribute {}", name.to_string_lossy()),
            ));
        }
        let value = get(&name)?
            .ok_or_else(|| err("prefix_changed", "An extended attribute disappeared"))?;
        total += name.as_bytes().len() + value.len();
        if total > 1024 * 1024 {
            return Err(err(
                "snapshot_limit",
                "Extended attribute data exceeds limit",
            ));
        }
        result.push((name, value));
    }
    Ok(result)
}

fn file_attributes(file: &File) -> Result<Attributes> {
    read_attributes(file.list_xattr(), |name| file.get_xattr(name))
}

fn set_attributes(file: &File, attributes: &Attributes) -> Result<()> {
    for (name, value) in attributes {
        file.set_xattr(name, value)?;
    }
    Ok(())
}

/// Raw filename bytes preserve Linux filenames without lossy UTF-8 conversion.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PortableKind {
    Directory,
    File,
    Symlink,
    Hardlink,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortableEntry {
    pub path: Vec<u8>,
    pub kind: PortableKind,
    pub mode: u32,
    pub mtime: Option<(i64, i64)>,
    pub size: u64,
    pub target: Option<Vec<u8>>,
    pub attrs: Vec<(Vec<u8>, Vec<u8>)>,
}
pub(crate) trait TreeSink {
    fn entry(&mut self, entry: &PortableEntry) -> Result<()>;
    fn bytes(&mut self, bytes: &[u8]) -> Result<()>;
}
impl PortableEntry {
    fn new(
        path: &Path,
        kind: PortableKind,
        mode: u32,
        mtime: Option<(i64, i64)>,
        size: u64,
        target: Option<&Path>,
        attrs: &Attributes,
    ) -> Self {
        Self {
            path: path.as_os_str().as_bytes().to_vec(),
            kind,
            mode,
            mtime,
            size,
            target: target.map(|t| t.as_os_str().as_bytes().to_vec()),
            attrs: attrs
                .iter()
                .map(|(n, v)| (n.as_bytes().to_vec(), v.clone()))
                .collect(),
        }
    }
}
/// New independent destination inode; opportunistic clone shares only
/// filesystem-managed copy-on-write extents, never a mutable hardlink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CopyStrategy {
    PreferReflink,
    RequireReflink,
}
fn try_reflink(input: &File, output: &File, strategy: CopyStrategy) -> Result<bool> {
    if input.metadata()?.len() == 0 {
        return Ok(false); // no allocated file contents worth cloning
    }
    let rc = unsafe { libc::ioctl(output.as_raw_fd(), libc::FICLONE, input.as_raw_fd()) };
    if rc == 0 {
        let src = input.metadata()?;
        let dst = output.metadata()?;
        if dst.len() != src.len() || (src.dev(), src.ino()) == (dst.dev(), dst.ino()) {
            return Err(err(
                "reflink_invalid",
                "Filesystem clone did not create an independent file of the correct size",
            ));
        }
        return Ok(true);
    }
    let e = std::io::Error::last_os_error();
    if matches!(
        e.raw_os_error(),
        Some(libc::EOPNOTSUPP | libc::EXDEV | libc::EINVAL | libc::ENOTTY | libc::ENOSYS)
    ) {
        if strategy == CopyStrategy::RequireReflink {
            return Err(err(
                "reflink_unavailable",
                "Copy-on-write cloning is not supported for this file/filesystem. No snapshot published; select normal snapshot to allow a byte copy.",
            ));
        }
        // Never assume an unsupported ioctl left an empty destination.
        output.set_len(0)?;
        return Ok(false);
    }
    Err(e.into())
}

struct Walker<'a> {
    hash: Sha256,
    bytes: u64,
    objects: u64,
    dev: u64,
    links: HashMap<(u64, u64), PathBuf>,
    dest: Option<&'a Path>,
    progress: &'a mut dyn FnMut(u64) -> Result<()>,
    sync_source: bool,
    portable: bool,
    managed_top: bool,
    copy_strategy: CopyStrategy,
    sink: Option<&'a mut dyn TreeSink>,
}
impl Walker<'_> {
    fn field(&mut self, bytes: &[u8]) {
        self.hash.update((bytes.len() as u64).to_le_bytes());
        self.hash.update(bytes);
    }
    fn record(&mut self, rel: &Path, kind: &[u8], mode: u32, mtime: Option<(i64, i64)>) {
        self.field(rel.as_os_str().as_bytes());
        self.field(kind);
        self.hash.update(mode.to_le_bytes());
        if let Some((sec, ns)) = mtime {
            self.hash.update(sec.to_le_bytes());
            self.hash.update(ns.to_le_bytes());
        }
    }
    fn portable_attributes(&self, values: &Attributes) -> Result<()> {
        if self.portable
            && values
                .iter()
                .any(|(name, _)| !name.as_bytes().starts_with(b"user."))
        {
            return Err(err(
                "nonportable_acl",
                "Portable backup cannot safely preserve host-specific POSIX ACL identities",
            ));
        }
        Ok(())
    }
    fn emit(&mut self, entry: PortableEntry) -> Result<()> {
        if let Some(sink) = &mut self.sink {
            sink.entry(&entry)?;
        }
        Ok(())
    }
    fn attributes(&mut self, values: &Attributes) {
        self.hash.update((values.len() as u64).to_le_bytes());
        for (name, value) in values {
            self.field(name.as_bytes());
            self.field(value);
        }
    }
    fn walk(&mut self, dir: &File, rel: &Path, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(err(
                "snapshot_limit",
                "Prefix directory nesting exceeds limit",
            ));
        }
        let before = dir.metadata()?;
        let base = descriptor(dir);
        let mut entries = fs::read_dir(&base)?
            .take((MAX_OBJECTS + 1) as usize)
            .collect::<std::io::Result<Vec<_>>>()?;
        if entries.len() as u64 > MAX_OBJECTS {
            return Err(err("snapshot_limit", "Too many prefix objects"));
        }
        entries.sort_by_key(|e| e.file_name());
        let mut found_prefix = false;
        for entry in entries {
            let name = entry.file_name();
            if depth == 0 && self.managed_top {
                if name == ".session.lock" {
                    continue;
                }
                match name.as_bytes() {
                    b"prefix" => found_prefix = true,
                    b".dxvk" | b".vkd3d" | b".nvapi" | b".runner-binding.json" => (),
                    b".session-active" => {
                        return Err(err(
                            "environment_busy",
                            "An unfinished session marker exists",
                        ));
                    }
                    _ => {
                        return Err(err(
                            "unknown_environment_data",
                            "Unexpected environment-level data; refusing to omit it",
                        ));
                    }
                }
            }
            self.objects += 1;
            if self.objects > MAX_OBJECTS {
                return Err(err("snapshot_limit", "Too many prefix objects"));
            }
            (self.progress)(self.bytes)?;
            let path = base.join(&name);
            let child_rel = rel.join(&name);
            let meta = fs::symlink_metadata(&path)?;
            if meta.dev() != self.dev {
                return Err(err(
                    "external_mount",
                    "Cross-filesystem prefix content is not included",
                ));
            }
            if meta.uid() != unsafe { libc::geteuid() } {
                return Err(err(
                    "snapshot_ownership",
                    "Prefix contains data owned by another user",
                ));
            }
            if !self.portable {
                self.hash.update(meta.uid().to_le_bytes());
                self.hash.update(meta.gid().to_le_bytes());
            }
            let mode = meta.mode() & 0o7777;
            let dst = self.dest.map(|root| root.join(&child_rel));
            if depth == 0
                && self.managed_top
                && ((name == "prefix" || name == ".dxvk" || name == ".vkd3d" || name == ".nvapi")
                    && !meta.is_dir()
                    || name == ".runner-binding.json" && !meta.is_file())
            {
                return Err(err(
                    "unsafe_snapshot",
                    "Unexpected environment metadata type",
                ));
            }
            if meta.file_type().is_symlink() {
                let target = fs::read_link(&path)?;
                let attrs = read_attributes(xattr::list(&path), |name| xattr::get(&path, name))?;
                if !metadata_same(&meta, &fs::symlink_metadata(&path)?) {
                    return Err(err("prefix_changed", "A link changed during snapshot"));
                }
                self.record(&child_rel, b"link", 0, None);
                self.field(target.as_os_str().as_bytes());
                self.portable_attributes(&attrs)?;
                self.attributes(&attrs);
                if self.portable {
                    self.emit(PortableEntry::new(
                        &child_rel,
                        PortableKind::Symlink,
                        0,
                        None,
                        0,
                        Some(&target),
                        &attrs,
                    ))?;
                }
                if let Some(dst) = dst {
                    symlink(target, &dst)?;
                    if fs::symlink_metadata(&dst)?.gid() != meta.gid() {
                        std::os::unix::fs::lchown(&dst, None, Some(meta.gid()))?;
                    }
                    for (name, value) in &attrs {
                        xattr::set(&dst, name, value)?;
                    }
                }
                continue;
            }
            if mode & 0o7000 != 0 {
                return Err(err(
                    "unsafe_snapshot",
                    "Special permission bits cannot be snapshotted safely",
                ));
            }
            let times = FileTimes::new()
                .set_modified(meta.modified()?)
                .set_accessed(meta.accessed()?);
            if meta.is_dir() {
                let opened = open_dir(&path)?;
                if !metadata_same(&meta, &opened.metadata()?) {
                    return Err(err("prefix_changed", "A directory changed during snapshot"));
                }
                self.record(
                    &child_rel,
                    b"directory",
                    mode,
                    Some((meta.mtime(), meta.mtime_nsec())),
                );
                let attrs = file_attributes(&opened)?;
                self.portable_attributes(&attrs)?;
                self.attributes(&attrs);
                if self.portable {
                    self.emit(PortableEntry::new(
                        &child_rel,
                        PortableKind::Directory,
                        mode,
                        Some((meta.mtime(), meta.mtime_nsec())),
                        0,
                        None,
                        &attrs,
                    ))?;
                }
                if let Some(dst) = &dst {
                    fs::create_dir(dst)?;
                }
                self.walk(&opened, &child_rel, depth + 1)?;
                if !metadata_same(&meta, &opened.metadata()?) {
                    return Err(err(
                        "prefix_changed",
                        "Directory metadata changed during snapshot",
                    ));
                }
                if let Some(dst) = dst {
                    let f = open_dir(&dst)?;
                    preserve_group(&f, &meta)?;
                    f.set_permissions(Permissions::from_mode(mode))?;
                    set_attributes(&f, &attrs)?;
                    f.set_times(times)?;
                    f.sync_all()?;
                }
            } else if meta.is_file() {
                let key = (meta.dev(), meta.ino());
                if let Some(first) = self.links.get(&key).cloned() {
                    self.record(&child_rel, b"hardlink", mode, None);
                    self.field(first.as_os_str().as_bytes());
                    if self.portable {
                        self.emit(PortableEntry::new(
                            &child_rel,
                            PortableKind::Hardlink,
                            mode,
                            None,
                            0,
                            Some(&first),
                            &vec![],
                        ))?;
                    }
                    if let (Some(root), Some(dst)) = (self.dest, dst) {
                        fs::hard_link(root.join(first), dst)?;
                    }
                    continue;
                }
                if meta.nlink() > 1 {
                    self.links.insert(key, child_rel.clone());
                }
                if self
                    .bytes
                    .checked_add(meta.len())
                    .is_none_or(|b| b > MAX_BYTES)
                {
                    return Err(err(
                        "snapshot_limit",
                        "Prefix data exceeds 64 GiB snapshot limit",
                    ));
                }
                let mut input = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                    .open(&path)?;
                if !metadata_same(&meta, &input.metadata()?) {
                    return Err(err("prefix_changed", "A file changed during snapshot"));
                }
                let mut output = match dst {
                    Some(dst) => Some(
                        OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .mode(0o600)
                            .open(dst)?,
                    ),
                    None => None,
                };
                let reflink = output
                    .as_ref()
                    .map(|file| try_reflink(&input, file, self.copy_strategy))
                    .transpose()?
                    .unwrap_or(false);
                self.record(
                    &child_rel,
                    b"file",
                    mode,
                    Some((meta.mtime(), meta.mtime_nsec())),
                );
                let attrs = file_attributes(&input)?;
                self.portable_attributes(&attrs)?;
                self.attributes(&attrs);
                if self.portable {
                    self.emit(PortableEntry::new(
                        &child_rel,
                        PortableKind::File,
                        mode,
                        Some((meta.mtime(), meta.mtime_nsec())),
                        meta.len(),
                        None,
                        &attrs,
                    ))?;
                }
                self.hash.update(meta.len().to_le_bytes());
                let mut content = Sha256::new();
                let mut remaining = meta.len();
                let mut buf = [0u8; 128 * 1024];
                while remaining > 0 {
                    let limit = remaining.min(buf.len() as u64) as usize;
                    let n = input.read(&mut buf[..limit])?;
                    if n == 0 {
                        return Err(err("prefix_changed", "A file shrank during snapshot"));
                    }
                    if let Some(output) = &mut output
                        && !reflink
                    {
                        output.write_all(&buf[..n])?;
                    }
                    if let Some(sink) = &mut self.sink {
                        sink.bytes(&buf[..n])?;
                    }
                    content.update(&buf[..n]);
                    remaining -= n as u64;
                    self.bytes += n as u64;
                    (self.progress)(self.bytes)?;
                }
                if input.read(&mut buf[..1])? != 0 || !metadata_same(&meta, &input.metadata()?) {
                    return Err(err("prefix_changed", "A file changed while copying"));
                }
                self.hash.update(content.finalize());
                if self.sync_source {
                    input.sync_all()?;
                }
                if let Some(output) = output {
                    preserve_group(&output, &meta)?;
                    output.set_permissions(Permissions::from_mode(mode))?;
                    set_attributes(&output, &attrs)?;
                    output.set_times(times)?;
                    output.sync_all()?;
                }
            } else {
                return Err(err(
                    "unsafe_snapshot",
                    "Special file (socket, FIFO or device) inside prefix",
                ));
            }
        }
        if depth == 0 && self.managed_top && !found_prefix {
            return Err(err("invalid_snapshot", "Snapshot has no prefix"));
        }
        if !metadata_same(&before, &dir.metadata()?) {
            return Err(err(
                "prefix_changed",
                "Directory changed while snapshotting",
            ));
        }
        if self.sync_source {
            dir.sync_all()?;
        }
        Ok(())
    }
}
/// Walk the allowlisted environment data. The top-level lock is deliberately
/// not copied; an in-place restore installs the identical inode separately.
pub fn walk_tree(
    root: &Path,
    dest: Option<&Path>,
    sync_source: bool,
    progress: &mut dyn FnMut(u64) -> Result<()>,
) -> Result<TreeDigest> {
    walk_tree_with_strategy(
        root,
        dest,
        sync_source,
        CopyStrategy::PreferReflink,
        progress,
    )
}
pub(crate) fn walk_tree_with_strategy(
    root: &Path,
    dest: Option<&Path>,
    sync_source: bool,
    copy_strategy: CopyStrategy,
    progress: &mut dyn FnMut(u64) -> Result<()>,
) -> Result<TreeDigest> {
    no_nested_mounts(root)?;
    let dir = open_dir(root)?;
    let mut walker = Walker {
        hash: Sha256::new(),
        bytes: 0,
        objects: 0,
        dev: dir.metadata()?.dev(),
        links: HashMap::new(),
        dest,
        progress,
        sync_source,
        portable: false,
        managed_top: true,
        copy_strategy,
        sink: None,
    };
    walker.field(b"wine-cellar-prefix-tree-v1-xattrs");
    walker.walk(&dir, Path::new(OsStr::new("")), 0)?;
    if let Some(dest) = dest {
        open_dir(dest)?.sync_all()?;
    }
    Ok(TreeDigest {
        sha256: format!("{:x}", walker.hash.finalize()),
        bytes: walker.bytes,
        objects: walker.objects,
    })
}

/// Same guarded, descriptor-relative traversal and bounds as snapshots, but
/// ownership is normalized so the digest is portable to another local user.
pub(crate) fn portable_tree<'a>(
    root: &Path,
    sink: Option<&'a mut dyn TreeSink>,
    progress: &'a mut dyn FnMut(u64) -> Result<()>,
) -> Result<TreeDigest> {
    no_nested_mounts(root)?;
    let dir = open_dir(root)?;
    let mut walker = Walker {
        hash: Sha256::new(),
        bytes: 0,
        objects: 0,
        dev: dir.metadata()?.dev(),
        links: HashMap::new(),
        dest: None,
        progress,
        sync_source: false,
        portable: true,
        managed_top: true,
        copy_strategy: CopyStrategy::PreferReflink,
        sink,
    };
    walker.field(b"wine-cellar-portable-tree-v1");
    walker.walk(&dir, Path::new(OsStr::new("")), 0)?;
    Ok(TreeDigest {
        sha256: format!("{:x}", walker.hash.finalize()),
        bytes: walker.bytes,
        objects: walker.objects,
    })
}

/// Explicit external prefix directory; do not interpret its root entries as
/// Cellar metadata. Traversal still uses descriptors, no symlink following,
/// same ownership, mount, object, attribute and size limits.
pub(crate) fn walk_external_prefix(
    root: &Path,
    dest: Option<&Path>,
    progress: &mut dyn FnMut(u64) -> Result<()>,
) -> Result<TreeDigest> {
    no_nested_mounts(root)?;
    let dir = open_dir(root)?;
    if dir.metadata()?.uid() != unsafe { libc::geteuid() } {
        return Err(err(
            "snapshot_ownership",
            "External prefix must belong to the current user",
        ));
    }
    let mut walker = Walker {
        hash: Sha256::new(),
        bytes: 0,
        objects: 0,
        dev: dir.metadata()?.dev(),
        links: HashMap::new(),
        dest,
        progress,
        sync_source: false,
        portable: false,
        managed_top: false,
        copy_strategy: CopyStrategy::PreferReflink,
        sink: None,
    };
    walker.field(b"wine-cellar-external-prefix-v1");
    walker.walk(&dir, Path::new(OsStr::new("")), 0)?;
    if let Some(dest) = dest {
        open_dir(dest)?.sync_all()?;
    }
    Ok(TreeDigest {
        sha256: format!("{:x}", walker.hash.finalize()),
        bytes: walker.bytes,
        objects: walker.objects,
    })
}

/// Visit regular files by directory descriptors, not symlink targets.
fn regular_files(
    root: &Path,
    visit: &mut dyn FnMut(&File, &Path, &Path, Metadata) -> Result<()>,
) -> Result<()> {
    fn scan(
        dir: &File,
        rel: &Path,
        dev: u64,
        depth: usize,
        count: &mut u64,
        visit: &mut dyn FnMut(&File, &Path, &Path, Metadata) -> Result<()>,
    ) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(err("snapshot_limit", "Directory nesting exceeds limit"));
        }
        let path = descriptor(dir);
        let entries = fs::read_dir(path)?
            .take((MAX_OBJECTS + 1) as usize)
            .collect::<std::io::Result<Vec<_>>>()?;
        for entry in entries {
            *count += 1;
            if *count > MAX_OBJECTS {
                return Err(err("snapshot_limit", "Too many prefix objects"));
            }
            let name = PathBuf::from(entry.file_name());
            if depth == 0 && name == Path::new(".session.lock") {
                continue;
            }
            let child = descriptor(dir).join(&name);
            let relative = rel.join(&name);
            let meta = fs::symlink_metadata(&child)?;
            if meta.dev() != dev || meta.uid() != unsafe { libc::geteuid() } {
                return Err(err(
                    "unsafe_snapshot",
                    "Unexpected source owner or filesystem",
                ));
            }
            if meta.is_dir() {
                let opened = open_dir(&child)?;
                if !metadata_same(&meta, &opened.metadata()?) {
                    return Err(err(
                        "prefix_changed",
                        "Directory changed during deduplication",
                    ));
                }
                scan(&opened, &relative, dev, depth + 1, count, visit)?;
            } else if meta.is_file() {
                visit(dir, &name, &relative, meta)?;
            } else if !meta.file_type().is_symlink() {
                return Err(err("unsafe_snapshot", "Special file in snapshot"));
            }
        }
        Ok(())
    }
    no_nested_mounts(root)?;
    let root = open_dir(root)?;
    scan(
        &root,
        Path::new(""),
        root.metadata()?.dev(),
        0,
        &mut 0,
        visit,
    )
}

fn optional_base_parent(root: &Path, relative: &Path) -> Result<Option<File>> {
    let mut dir = open_dir(root)?;
    for part in relative.parent().unwrap().components() {
        let std::path::Component::Normal(name) = part else {
            return Err(err("unsafe_snapshot", "Invalid relative snapshot path"));
        };
        match open_dir(&descriptor(&dir).join(name)) {
            Ok(next) => dir = next,
            Err(e) if e.code == "io_error" => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    Ok(Some(dir))
}
fn data_metadata_same(a: &Metadata, b: &Metadata) -> bool {
    a.is_file()
        && b.is_file()
        && a.mode() == b.mode()
        && a.uid() == b.uid()
        && a.gid() == b.gid()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
}

/// Deduplicate only newly staged, immutable snapshot files against an already
/// verified immutable base. Never link an inode belonging to the live tree.
/// Existing intra-tree hardlink groups remain untouched. Parent directory
/// mtimes are restored after each staged replacement, preserving tree digests.
/// The caller rechecks both whole snapshots and the live source before publish.
pub(crate) fn deduplicate_snapshot(
    live: &Path,
    base: &Path,
    stage: &Path,
    progress: &mut dyn FnMut(u64) -> Result<()>,
) -> Result<u64> {
    use std::collections::HashSet;
    let mut live_inodes = HashSet::new();
    regular_files(live, &mut |_, _, _, meta| {
        progress(0)?;
        live_inodes.insert((meta.dev(), meta.ino()));
        Ok(())
    })?;
    let mut used = HashSet::new();
    let mut shared = 0u64;
    regular_files(stage, &mut |parent, name, relative, meta| {
        progress(shared)?;
        // Never alter linkage among independent files inside the staged tree.
        if meta.nlink() != 1 || meta.len() == 0 {
            return Ok(());
        }
        let Some(base_dir) = optional_base_parent(base, relative)? else {
            return Ok(());
        };
        let base_path = descriptor(&base_dir).join(name);
        let base_meta = match fs::symlink_metadata(&base_path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        if !data_metadata_same(&meta, &base_meta) || meta.dev() != base_meta.dev() {
            return Ok(());
        }
        let identity = (base_meta.dev(), base_meta.ino());
        if live_inodes.contains(&identity) || used.contains(&identity) {
            return Ok(());
        }
        let current = descriptor(parent).join(name);
        let mut a = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&current)?;
        let mut b = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&base_path)?;
        if !metadata_same(&meta, &a.metadata()?) || !metadata_same(&base_meta, &b.metadata()?) {
            return Err(err(
                "prefix_changed",
                "A snapshot file changed during deduplication",
            ));
        }
        if file_attributes(&a)? != file_attributes(&b)? {
            return Ok(());
        }
        let mut left = [0u8; 64 * 1024];
        let mut right = [0u8; 64 * 1024];
        let mut remaining = meta.len();
        while remaining > 0 {
            progress(shared)?;
            let n = remaining.min(left.len() as u64) as usize;
            a.read_exact(&mut left[..n])?;
            b.read_exact(&mut right[..n])?;
            if left[..n] != right[..n] {
                return Ok(());
            }
            remaining -= n as u64;
        }
        if !metadata_same(&meta, &a.metadata()?) || !metadata_same(&base_meta, &b.metadata()?) {
            return Err(err(
                "prefix_changed",
                "A snapshot file changed while comparing content",
            ));
        }
        let parent_before = parent.metadata()?;
        let temp = tempfile::Builder::new()
            .prefix(".snapshot-link-")
            .tempfile_in(descriptor(parent))?;
        fs::remove_file(temp.path())?;
        fs::hard_link(&base_path, temp.path())?;
        let linked = fs::symlink_metadata(temp.path())?;
        if !linked.is_file()
            || (linked.dev(), linked.ino()) != identity
            || !data_metadata_same(&meta, &linked)
        {
            return Err(err(
                "snapshot_modified",
                "Base inode changed while linking staged data",
            ));
        }
        fs::rename(temp.path(), &current)?;
        parent.set_times(
            FileTimes::new()
                .set_modified(parent_before.modified()?)
                .set_accessed(parent_before.accessed()?),
        )?;
        parent.sync_all()?;
        used.insert(identity);
        shared = shared
            .checked_add(meta.len())
            .ok_or_else(|| err("snapshot_limit", "Shared size overflow"))?;
        progress(shared)?;
        Ok(())
    })?;
    Ok(shared)
}
