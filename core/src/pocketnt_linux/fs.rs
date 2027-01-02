// SPDX-License-Identifier: GPL-3.0-only
//! Narrow helpers for the independent PocketNT data directory.
use crate::domain::{CellarError, Result};
use std::{fs, path::Path};

pub(super) fn error(code: &str, msg: &str) -> CellarError {
    CellarError::new(code, msg)
}

pub(super) fn regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
}

pub(super) fn directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}

pub(super) fn mkdir(path: &Path) -> Result<()> {
    if !path.exists() {
        fs::create_dir_all(path)?;
    }
    if !directory(path) {
        return Err(error("unsafe_path", "Expected a real directory"));
    }
    Ok(())
}

pub(super) fn pages_ok() -> bool {
    (unsafe { libc::sysconf(libc::_SC_PAGESIZE) }) == 4096
}
