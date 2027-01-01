// SPDX-License-Identifier: GPL-3.0-only
//! Explicit owned-tree deletion. A durable per-environment marker is created
//! before detaching anything; interrupted publication is never retried or
//! cleaned automatically. The caller holds the exclusive component-use gate
//! and the original prefix lease throughout the entire transaction.
use crate::{
    contracts::RuntimeService,
    domain::{CellarError, Result},
    snapshot_linux::{plain_dir, rename_flags, sync_dir},
    snapshot_tree::{MAX_DEPTH, MAX_OBJECTS, no_nested_mounts},
};
use std::{
    fs::{self, DirBuilder, File, Metadata, OpenOptions},
    io::{self, Read},
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

const BASE: &str = ".deletion-pending";

fn error(code: &str, message: impl Into<String>) -> CellarError {
    CellarError::new(code, message)
}
pub(crate) fn metadata(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn pending(path: &Path, detail: impl std::fmt::Display) -> CellarError {
    error(
        "deletion_pending",
        format!(
            "Deletion requires manual inspection; staged data, if any, remains at {}. Do not remove this directory until the catalog and original data have been checked. {detail}",
            path.display()
        ),
    )
}

pub(crate) fn ensure_clear(root: &Path, environment_id: &str) -> Result<()> {
    let base = root.join(BASE);
    if metadata(&base)?.is_some() {
        plain_dir(&base, false)?;
        let stage = base.join(environment_id);
        if metadata(&stage)?.is_some() {
            return Err(pending(&stage, "An earlier deletion did not finish."));
        }
    }
    Ok(())
}

/// Component removal may not discard dependencies of a staged but not
/// conclusively deleted prefix/snapshot.
pub(crate) fn ensure_no_staged_references(root: &Path) -> Result<()> {
    let base = root.join(BASE);
    if metadata(&base)?.is_some() {
        plain_dir(&base, false)?;
        if let Some(entry) = fs::read_dir(&base)?.next() {
            return Err(pending(
                &entry?.path(),
                "Resolve the pending deletion before removing components.",
            ));
        }
    }
    Ok(())
}

/// Keep links as links. Refuse mounts, foreign ownership, excessive nesting,
/// and a portable backup archive stored inside a managed tree. External
/// drive mappings/shortcut targets are never traversed.
pub(crate) fn validate_tree(root: &Path) -> Result<()> {
    plain_dir(root, false)?;
    no_nested_mounts(root)?;
    let dev = fs::symlink_metadata(root)?.dev();
    let mut count = 0u64;
    fn visit(path: &Path, logical: &Path, dev: u64, depth: usize, count: &mut u64) -> Result<()> {
        *count += 1;
        if depth > MAX_DEPTH || *count > MAX_OBJECTS {
            return Err(error(
                "deletion_limit",
                "Managed tree exceeds deletion safety limits",
            ));
        }
        let m = fs::symlink_metadata(path)?;
        if m.uid() != unsafe { libc::geteuid() } || m.dev() != dev {
            return Err(error(
                "unsafe_deletion",
                "Managed tree contains a foreign owner or filesystem",
            ));
        }
        if m.file_type().is_symlink() {
            return Ok(());
        }
        if m.is_dir() {
            // Anchor traversal at a no-follow directory descriptor so even
            // an externally renamed parent cannot redirect header reads.
            let directory = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path)?;
            let current = directory.metadata()?;
            if current.dev() != m.dev() || current.ino() != m.ino() {
                return Err(error(
                    "unsafe_deletion",
                    "Managed tree changed during deletion preflight",
                ));
            }
            let descriptor = PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()));
            for entry in fs::read_dir(descriptor)? {
                let entry = entry?;
                visit(
                    &entry.path(),
                    &logical.join(entry.file_name()),
                    dev,
                    depth + 1,
                    count,
                )?;
            }
        } else if m.is_file() && m.len() >= crate::portable_linux::MAGIC.len() as u64 {
            // Existing versions allowed exports into another environment.
            // Refuse even an incomplete archive with the recognizable header
            // rather than deleting a user's portable copy. No symlink reads.
            let mut file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path)?;
            let current = file.metadata()?;
            if !current.is_file() || current.dev() != m.dev() || current.ino() != m.ino() {
                return Err(error(
                    "unsafe_deletion",
                    "Managed tree changed during deletion preflight",
                ));
            }
            let mut header = vec![0; crate::portable_linux::MAGIC.len()];
            file.read_exact(&mut header)?;
            if header == crate::portable_linux::MAGIC {
                return Err(error(
                    "backup_inside_deletion",
                    format!(
                        "Move this portable backup outside the managed directory before deleting: {}",
                        logical.display()
                    ),
                ));
            }
        }
        Ok(())
    }
    visit(root, root, dev, 0, &mut count)
}

/// Return the original lease. Never initialize an absent prefix or terminate
/// a Wine process. Only an empty/nonexistent prefix can skip server checking.
pub(crate) fn stopped_lease(
    root: &Path,
    environment_id: &str,
    runtime: &dyn RuntimeService,
    managed_id: Option<&str>,
) -> Result<(PathBuf, Option<File>)> {
    ensure_clear(root, environment_id)?;
    let base = root.join("environments");
    let parent = base.join(environment_id);
    if metadata(&base)?.is_none() {
        return Ok((parent, None));
    }
    plain_dir(&base, false)?;
    if metadata(&parent)?.is_none() {
        return Ok((parent, None));
    }
    plain_dir(&parent, false)?;
    no_nested_mounts(&parent)?;
    let prefix = parent.join("prefix");
    let lease = crate::prefix_lock::acquire(&prefix)?;
    if metadata(&parent.join(".session-active"))?.is_some() {
        return Err(error(
            "recovery_required",
            "Resolve the interrupted session using Prefix diagnostics before deleting",
        ));
    }
    for layer in [".dxvk", ".vkd3d", ".nvapi"] {
        let layer = parent.join(layer);
        if metadata(&layer)?.is_some() {
            plain_dir(&layer, false)?;
            if metadata(&layer.join("transaction"))?.is_some() {
                return Err(error(
                    "recovery_required",
                    "Resolve the interrupted graphics transaction before deleting",
                ));
            }
        }
    }
    if metadata(&prefix)?.is_some() {
        plain_dir(&prefix, false)?;
        if fs::read_dir(&prefix)?.next().transpose()?.is_some() {
            runtime.check_stopped(&prefix, managed_id)?;
        }
    }
    Ok((parent, Some(lease)))
}

pub(crate) struct Stage {
    dir: PathBuf,
    source: PathBuf,
    moved: bool,
}
impl Stage {
    pub(crate) fn begin(
        root: &Path,
        environment_id: &str,
        source: PathBuf,
        label: &str,
    ) -> Result<Self> {
        ensure_clear(root, environment_id)?;
        let expected = metadata(&source)?;
        if expected.is_some() {
            validate_tree(&source)?;
        }
        let base = root.join(BASE);
        plain_dir(&base, true)?;
        sync_dir(root)?;
        let dir = base.join(environment_id);
        DirBuilder::new().mode(0o700).create(&dir)?;
        // No data has moved yet. If this fails the marker remains, blocking
        // any creation/reuse of the original path until manually inspected.
        crate::dxvk_integrity::write_json(
            &dir.join("transaction.json"),
            &serde_json::json!({"schema_version":1,"environment_id":environment_id,
                "source":source,"label":label,"staged_path":"data"}),
        )
        .and_then(|_| sync_dir(&base))
        .map_err(|e| pending(&dir, e.message))?;
        let mut stage = Self {
            dir,
            source,
            moved: false,
        };
        if let Some(expected) = expected {
            if let Err(e) = rename_flags(
                &stage.source,
                &stage.dir.join("data"),
                libc::RENAME_NOREPLACE,
            ) {
                return match stage.clear_marker() {
                    Ok(()) => Err(e),
                    Err(e) => Err(pending(&stage.dir, e.message)),
                };
            }
            stage.moved = true;
            // The detached tree must be the exact original inode inspected
            // before publication, not a replacement raced into its path.
            let moved =
                fs::symlink_metadata(stage.dir.join("data")).map_err(|e| pending(&stage.dir, e))?;
            if !moved.is_dir() || moved.dev() != expected.dev() || moved.ino() != expected.ino() {
                return Err(pending(
                    &stage.dir,
                    "Source directory identity changed during deletion; nothing has been discarded.",
                ));
            }
            sync_dir(stage.source.parent().unwrap())
                .and_then(|_| sync_dir(&stage.dir))
                .map_err(|e| pending(&stage.dir, e.message))?;
        }
        Ok(stage)
    }

    fn clear_marker(&self) -> Result<()> {
        fs::remove_file(self.dir.join("transaction.json"))?;
        fs::remove_dir(&self.dir)?;
        sync_dir(self.dir.parent().unwrap())
    }

    pub(crate) fn rollback(self) -> Result<()> {
        if self.moved {
            rename_flags(&self.dir.join("data"), &self.source, libc::RENAME_NOREPLACE)
                .and_then(|_| sync_dir(self.source.parent().unwrap()))
                .and_then(|_| sync_dir(&self.dir))
                .map_err(|e| pending(&self.dir, e.message))?;
        }
        self.clear_marker()
            .map_err(|e| pending(&self.dir, e.message))
    }

    pub(crate) fn retain(self, detail: impl std::fmt::Display) -> CellarError {
        pending(&self.dir, detail)
    }

    /// The catalog publication (if any) is durable. Only now discard the
    /// detached, previously checked tree; remove_dir_all does not follow
    /// symlinks on Linux. Retain the marker on any uncertain cleanup.
    pub(crate) fn commit(self) -> Result<()> {
        if self.moved {
            let data = self.dir.join("data");
            validate_tree(&data).map_err(|e| pending(&self.dir, e.message))?;
            fs::remove_dir_all(&data).map_err(|e| pending(&self.dir, e))?;
            sync_dir(&self.dir).map_err(|e| pending(&self.dir, e.message))?;
        }
        self.clear_marker()
            .map_err(|e| pending(&self.dir, e.message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{contracts::StorageService, domain::Template, storage::JsonStorage};
    #[test]
    fn staged_rollback_preserves_lease_inode_and_blocks_recreation() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let storage = JsonStorage::new(root.clone());
        let env = storage
            .create("Rollback fixture", Template::Custom)
            .unwrap();
        let prefix = storage.prefix(&env.id).unwrap();
        fs::write(prefix.join("marker"), b"must keep").unwrap();
        let usage = crate::component_usage::exclusive(&root).unwrap();
        let lease = crate::prefix_lock::acquire(&prefix).unwrap();
        let original = lease.metadata().unwrap().ino();
        let parent = prefix.parent().unwrap().to_path_buf();
        let stage = Stage::begin(&root, &env.id, parent.clone(), &env.name).unwrap();
        assert!(!parent.exists());
        assert_eq!(
            storage.prefix(&env.id).unwrap_err().code,
            "deletion_pending"
        );
        assert_eq!(
            ensure_no_staged_references(&root).unwrap_err().code,
            "deletion_pending"
        );
        let staged = root.join(BASE).join(&env.id).join("data");
        assert_eq!(
            fs::metadata(staged.join(".session.lock")).unwrap().ino(),
            original
        );
        assert_eq!(
            fs::read(staged.join("prefix/marker")).unwrap(),
            b"must keep"
        );
        stage.rollback().unwrap();
        assert_eq!(
            fs::metadata(parent.join(".session.lock")).unwrap().ino(),
            original
        );
        assert_eq!(fs::read(prefix.join("marker")).unwrap(), b"must keep");
        assert_eq!(
            crate::prefix_lock::acquire(&prefix).unwrap_err().code,
            "environment_busy"
        );
        ensure_clear(&root, &env.id).unwrap();
        ensure_no_staged_references(&root).unwrap();
        drop(lease);
        drop(usage);
    }
}
