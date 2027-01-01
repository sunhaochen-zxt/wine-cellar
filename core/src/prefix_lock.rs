// SPDX-License-Identifier: GPL-3.0-only
//! One lock inode shared by session supervision and stopped-prefix operations.
use crate::domain::{CellarError, Result};
use std::{
    fs::{File, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

pub fn acquire(prefix: &Path) -> Result<File> {
    let path = prefix
        .parent()
        .ok_or_else(|| CellarError::new("invalid_prefix", "Prefix has no parent"))?
        .join(".session.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .mode(0o600)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } {
        return Err(CellarError::new(
            "unsafe_prefix",
            "Session lock is not an owned regular file",
        ));
    }
    file.try_lock()
        .map_err(|_| CellarError::new("environment_busy", "This environment is busy"))?;
    Ok(file)
}
