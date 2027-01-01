// SPDX-License-Identifier: GPL-3.0-only
//! Derive the exact DXVK DLL index from a verified archive extraction and
//! recheck it before use. Never executes a downloaded DLL.
use crate::{
    components::{ComponentManifest, DxvkBundle, DxvkFile, GraphicsLayer, LockedDxvk},
    domain::{CellarError, Result},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DllIndex {
    schema_version: u32,
    artifact_sha256: String,
    files: Vec<IndexedDll>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct IndexedDll {
    relative: String,
    sha256: String,
}
fn failure(code: &str, msg: impl Into<String>) -> CellarError {
    CellarError::new(code, msg)
}
pub fn regular(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(failure("unsafe_file", "Expected a regular file"));
    }
    Ok(file)
}
pub fn hash_file(path: &Path) -> Result<String> {
    let mut file = regular(path)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| failure("invalid_path", "Missing JSON parent directory"))?;
    let mut file = tempfile::Builder::new()
        .prefix(".cellar-json-")
        .tempfile_in(parent)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.write_all(b"\n")?;
    file.as_file().sync_all()?;
    file.persist(path)
        .map_err(|e| failure("write_failed", e.to_string()))?;
    File::open(parent)?.sync_all()?;
    Ok(())
}
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let mut bytes = Vec::new();
    regular(path)?
        .take(256 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 256 * 1024 {
        return Err(failure("invalid_metadata", "Metadata too large"));
    }
    Ok(serde_json::from_slice(&bytes)?)
}
fn pe_machine(path: &Path, machine: u16) -> Result<()> {
    let mut file = regular(path)?;
    let len = file.metadata()?.len();
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos)
        .map_err(|_| failure("invalid_dxvk_dll", "Invalid DOS header"))?;
    if &dos[..2] != b"MZ" {
        return Err(failure("invalid_dxvk_dll", "Not a PE executable"));
    }
    let offset = u32::from_le_bytes(dos[60..64].try_into().unwrap()) as u64;
    if offset > len.saturating_sub(6) {
        return Err(failure("invalid_dxvk_dll", "Invalid PE header offset"));
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut pe = [0u8; 6];
    file.read_exact(&mut pe)?;
    if &pe[..4] != b"PE\0\0" || u16::from_le_bytes(pe[4..6].try_into().unwrap()) != machine {
        return Err(failure(
            "invalid_dxvk_dll",
            format!("Wrong PE machine for {}", path.display()),
        ));
    }
    Ok(())
}
pub fn build_index(payload: &Path, manifest: &ComponentManifest) -> Result<DllIndex> {
    let layer = GraphicsLayer::from_kind(manifest.kind)
        .ok_or_else(|| failure("unsupported_component", "Not a graphics DLL component"))?;
    let root = payload.canonicalize()?;
    let mut candidates = vec![root.clone()];
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            candidates.push(entry.path());
        }
    }
    candidates.retain(|dir| {
        layer
            .layout()
            .iter()
            .all(|arch| dir.join(arch.archive_dir).is_dir())
    });
    if candidates.len() != 1 {
        return Err(failure(
            "invalid_dxvk_layout",
            "Expected exactly one graphics DLL architecture pair",
        ));
    }
    let layout = &candidates[0];
    let mut files = Vec::new();
    for spec in layer.layout() {
        let arch = spec.archive_dir;
        let machine = spec.pe_machine;
        for dll in spec.dlls {
            let canonical = layout
                .join(arch)
                .join(dll)
                .canonicalize()
                .map_err(|_| failure("invalid_dxvk_layout", format!("Missing {arch}/{dll}")))?;
            if !canonical.starts_with(&root) {
                return Err(failure(
                    "unsafe_dxvk_dll",
                    "Graphics DLL escapes installed payload",
                ));
            }
            pe_machine(&canonical, machine)?;
            if canonical.metadata()?.len() > 128 * 1024 * 1024 {
                return Err(failure(
                    "invalid_dxvk_dll",
                    "Graphics DLL exceeds size limit",
                ));
            }
            let relative = canonical
                .strip_prefix(&root)
                .unwrap()
                .to_str()
                .ok_or_else(|| failure("invalid_dxvk_layout", "DXVK path must be UTF-8"))?;
            files.push(IndexedDll {
                relative: relative.into(),
                sha256: hash_file(&canonical)?,
            });
        }
    }
    Ok(DllIndex {
        schema_version: 1,
        artifact_sha256: manifest.artifact.sha256.clone(),
        files,
    })
}
pub fn index_path(payload: &Path) -> PathBuf {
    graphics_index_path(payload, GraphicsLayer::Dxvk)
}
pub fn graphics_index_path(payload: &Path, layer: GraphicsLayer) -> PathBuf {
    payload.parent().unwrap().join(layer.index_name())
}
pub fn resolve(payload: &Path, manifest: &ComponentManifest) -> Result<DxvkBundle> {
    let layer = GraphicsLayer::from_kind(manifest.kind)
        .ok_or_else(|| failure("unsupported_component", "Not a graphics DLL component"))?;
    let stored: DllIndex = read_json(&graphics_index_path(payload, layer)).map_err(|_| {
        failure(
            "integrity_index_missing",
            "Reverify this graphics component version from its pinned archive before selecting it",
        )
    })?;
    let actual = build_index(payload, manifest)?;
    if stored != actual {
        return Err(failure(
            "component_modified",
            "Graphics DLLs no longer match verified installation",
        ));
    }
    Ok(DxvkBundle {
        locked: LockedDxvk {
            key: manifest.key.clone(),
            artifact_sha256: manifest.artifact.sha256.clone(),
        },
        files: stored
            .files
            .into_iter()
            .map(|f| DxvkFile {
                source: payload.join(&f.relative),
                relative: f.relative,
                sha256: f.sha256,
            })
            .collect(),
    })
}
