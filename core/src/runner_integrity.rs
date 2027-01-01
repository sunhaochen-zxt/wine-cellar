// SPDX-License-Identifier: GPL-3.0-only
//! Linux relocatable Wine runner profile. An artifact digest identifies the
//! selected version; a deterministic tree digest detects later payload changes.
use crate::{
    components::{ComponentKind, ComponentManifest},
    domain::{CellarError, Result, Runtime},
    dxvk_integrity::{hash_file, read_json, regular, write_json},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerIndex {
    schema_version: u32,
    artifact_sha256: String,
    layout: String,
    tree_sha256: String,
}
fn error(code: &str, message: impl Into<String>) -> CellarError {
    CellarError::new(code, message)
}
pub fn supported(manifest: &ComponentManifest) -> bool {
    manifest.kind == ComponentKind::Runner
        && manifest.key.os == "linux"
        && manifest.key.arch == "x86_64"
        && manifest.key.abi == "glibc-wow64"
        && cfg!(all(
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))
}
pub fn runtime_id(manifest: &ComponentManifest) -> Result<String> {
    let identity = serde_json::to_vec(&(&manifest.key, &manifest.artifact.sha256))?;
    Ok(format!("managed-{:x}", Sha256::digest(identity)))
}
fn elf64(path: &Path) -> Result<()> {
    let mut f = regular(path)?;
    let mut header = [0u8; 20];
    f.read_exact(&mut header)?;
    if &header[..4] != b"\x7fELF"
        || header[4..6] != [2, 1]
        || header[18..20] != [62, 0]
        || f.metadata()?.permissions().mode() & 0o111 == 0
    {
        return Err(error(
            "invalid_runner_layout",
            "Expected executable Linux x86-64 ELF Wine loader/server",
        ));
    }
    Ok(())
}
fn layout(payload: &Path, manifest: &ComponentManifest) -> Result<PathBuf> {
    if !supported(manifest) {
        return Err(error(
            "unsupported_runner",
            "Only Linux x86-64 glibc WoW64 runners are supported",
        ));
    }
    let root = payload.canonicalize()?;
    let mut candidates = vec![root.clone()];
    for e in fs::read_dir(&root)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            candidates.push(e.path());
        }
    }
    candidates.retain(|p| {
        p.join("bin/wine").is_file()
            && p.join("bin/wineserver").is_file()
            && p.join("lib/wine/x86_64-unix").is_dir()
            && p.join("lib/wine/x86_64-windows").is_dir()
            && p.join("lib/wine/i386-windows").is_dir()
    });
    if candidates.len() != 1 {
        return Err(error(
            "invalid_runner_layout",
            "Expected one Wine bin/ and WoW64 lib/wine/ layout",
        ));
    }
    let p = candidates.pop().unwrap();
    for name in ["wine", "wineserver"] {
        let file = p.join("bin").join(name).canonicalize()?;
        if !file.starts_with(&p) {
            return Err(error("unsafe_runner", "Wine executable escapes its runner"));
        }
        elf64(&file)?;
    }
    Ok(p)
}
pub fn build_index(payload: &Path, manifest: &ComponentManifest) -> Result<RunnerIndex> {
    let root = payload.canonicalize()?;
    let layout = layout(&root, manifest)?;
    let relative_layout = layout
        .strip_prefix(&root)
        .unwrap()
        .to_str()
        .ok_or_else(|| error("invalid_runner_layout", "Runner path must be UTF-8"))?
        .to_owned();
    let mut paths = vec![root.clone()];
    let mut digest = Sha256::new();
    let mut count = 0usize;
    let mut bytes = 0u64;
    while let Some(dir) = paths.pop() {
        let mut entries = fs::read_dir(&dir)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            count += 1;
            if count > 65_536 {
                return Err(error("runner_limit", "Runner tree has too many entries"));
            }
            let path = entry.path();
            let rel = path.strip_prefix(&root).unwrap();
            let name = rel
                .to_str()
                .ok_or_else(|| error("invalid_runner_layout", "Runner path must be UTF-8"))?;
            if name.len() > 4096 || rel.components().count() > 48 {
                return Err(error("runner_limit", "Runner path exceeds limits"));
            }
            let meta = fs::symlink_metadata(&path)?;
            let kind = meta.file_type();
            let mode = meta.permissions().mode() & 0o7777;
            let (typ, value) = if kind.is_symlink() {
                let target = fs::read_link(&path)?;
                if !path.canonicalize()?.starts_with(&root) {
                    return Err(error("unsafe_runner", "Runner symlink escapes payload"));
                }
                (
                    "link",
                    target
                        .to_str()
                        .ok_or_else(|| error("unsafe_runner", "Invalid link"))?
                        .to_owned(),
                )
            } else if kind.is_dir() {
                paths.push(path.clone());
                ("dir", String::new())
            } else if kind.is_file() {
                bytes = bytes
                    .checked_add(meta.len())
                    .ok_or_else(|| error("runner_limit", "Runner size overflow"))?;
                if bytes > 3 * 1024 * 1024 * 1024 {
                    return Err(error("runner_limit", "Runner tree exceeds 3 GiB"));
                }
                ("file", hash_file(&path)?)
            } else {
                return Err(error("unsafe_runner", "Unexpected runner payload object"));
            };
            digest.update(serde_json::to_vec(&(name, mode, typ, value))?);
            digest.update(b"\n");
        }
    }
    Ok(RunnerIndex {
        schema_version: 1,
        artifact_sha256: manifest.artifact.sha256.clone(),
        layout: relative_layout,
        tree_sha256: format!("{:x}", digest.finalize()),
    })
}
pub fn index_path(payload: &Path) -> PathBuf {
    payload.parent().unwrap().join("runner-integrity.json")
}
pub fn write_index(payload: &Path, index: &RunnerIndex) -> Result<()> {
    write_json(&index_path(payload), index)
}
/// Listing never executes downloaded code. Full tree verification is deferred to
/// explicit launch, and both loader and server get a bounded version probe.
pub fn describe(payload: &Path, manifest: &ComponentManifest, verify: bool) -> Result<Runtime> {
    let stored: RunnerIndex = read_json(&index_path(payload)).map_err(|_| {
        error(
            "integrity_index_missing",
            "Reverify runner from its pinned archive before launching",
        )
    })?;
    let p = layout(payload, manifest)?;
    if stored.schema_version != 1
        || stored.artifact_sha256 != manifest.artifact.sha256
        || p.strip_prefix(payload.canonicalize()?)
            .ok()
            .and_then(Path::to_str)
            != Some(stored.layout.as_str())
        || (verify && stored != build_index(payload, manifest)?)
    {
        return Err(error(
            "component_modified",
            "Runner payload no longer matches verified installation",
        ));
    }
    Ok(Runtime {
        id: runtime_id(manifest)?,
        name: manifest.name.clone(),
        executable: p
            .join("bin/wine")
            .to_str()
            .ok_or_else(|| error("invalid_runner_layout", "Runner path must be UTF-8"))?
            .to_owned(),
    })
}
