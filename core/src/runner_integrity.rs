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
/// Runner compatibility is selected by a declared and verified ABI/profile,
/// never by provider, brand name, release tag or an ad-hoc startup script.
/// New runtime families can get explicit profiles with separate invariants;
/// unsupported archives cannot masquerade as the existing WoW64 profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunnerProfile {
    LinuxX86_64GlibcWow64,
    LinuxX86_64GlibcMultilib,
}
impl RunnerProfile {
    pub fn for_manifest(manifest: &ComponentManifest) -> Option<Self> {
        if manifest.kind != ComponentKind::Runner {
            return None;
        }
        match (
            manifest.key.os.as_str(),
            manifest.key.arch.as_str(),
            manifest.key.abi.as_str(),
        ) {
            ("linux", "x86_64", "glibc-wow64")
                if cfg!(all(
                    target_os = "linux",
                    target_arch = "x86_64",
                    target_env = "gnu"
                )) =>
            {
                Some(Self::LinuxX86_64GlibcWow64)
            }
            ("linux", "x86_64", "glibc-multilib")
                if cfg!(all(
                    target_os = "linux",
                    target_arch = "x86_64",
                    target_env = "gnu"
                )) =>
            {
                Some(Self::LinuxX86_64GlibcMultilib)
            }
            _ => None,
        }
    }

    pub fn abi(self) -> &'static str {
        match self {
            Self::LinuxX86_64GlibcWow64 => "glibc-wow64",
            Self::LinuxX86_64GlibcMultilib => "glibc-multilib",
        }
    }
    fn validate_launchers(self, root: &Path) -> Result<()> {
        for name in ["wine", "wineserver"] {
            let file = root.join("bin").join(name).canonicalize()?;
            if !file.starts_with(root) {
                return Err(error("unsafe_runner", "Wine executable escapes its runner"));
            }
            elf64(&file)?;
        }
        Ok(())
    }
    pub fn host_readiness(self) -> Result<()> {
        if self == Self::LinuxX86_64GlibcMultilib {
            check_i386_loader(Path::new("/lib/ld-linux.so.2"))?;
        }
        Ok(())
    }
}
pub fn supported(manifest: &ComponentManifest) -> bool {
    RunnerProfile::for_manifest(manifest).is_some()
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
/// Check the host's standard i386 glibc loader, rather than executing a runner
/// to discover a missing architecture dependency during wineboot.
fn check_i386_loader(path: &Path) -> Result<()> {
    let valid = (|| -> Result<bool> {
        let file = path.canonicalize()?;
        let mut f = regular(&file)?;
        let mut header = [0u8; 52];
        f.read_exact(&mut header)?;
        Ok(&header[..4] == b"\x7fELF"
            && header[4..7] == [1, 1, 1]
            && header[16..18] == [3, 0]
            && header[18..20] == [3, 0]
            && f.metadata()?.permissions().mode() & 0o111 != 0
            && unsafe {
                libc::access(
                    std::ffi::CString::new(file.as_os_str().as_encoded_bytes())
                        .map_err(|_| error("invalid_path", "Invalid host loader path"))?
                        .as_ptr(),
                    libc::X_OK,
                )
            } == 0)
    })()
    .unwrap_or(false);
    if !valid {
        return Err(error(
            "runner_host_dependency",
            "This multilib runner requires a working executable i386 glibc loader at /lib/ld-linux.so.2 and 32-bit Wine host libraries. Install your distribution's 32-bit glibc and Wine dependencies manually, or choose a pure WoW64 runner.",
        ));
    }
    Ok(())
}
// Older pure WoW64 distributions can retain an i386 Unix library tree
// (including ELF32 shared objects) without a 32-bit native Wine launcher.
// Only actual native launchers determine the host ABI requirement.
fn has_i386_launcher(root: &Path) -> Result<bool> {
    let mut found = false;
    for relative in [
        "lib/wine/i386-unix/wine",
        "lib/wine/i386-unix/wine-preloader",
        "bin/wine32",
        "bin/wine-preloader",
    ] {
        let candidate = root.join(relative);
        match fs::symlink_metadata(&candidate) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }
        let path = candidate.canonicalize()?;
        if !path.starts_with(root) {
            return Err(error("unsafe_runner", "Wine launcher escapes its runner"));
        }
        let mut file = regular(&path)?;
        let mut header = [0u8; 20];
        file.read_exact(&mut header)?;
        if &header[..4] != b"\x7fELF"
            || header[5..7] != [1, 1]
            || file.metadata()?.permissions().mode() & 0o111 == 0
        {
            return Err(error(
                "invalid_runner_layout",
                "Invalid native Wine launcher",
            ));
        }
        match (header[4], &header[18..20]) {
            (1, [3, 0]) => found = true,
            (2, [62, 0]) => {}
            _ => {
                return Err(error(
                    "invalid_runner_layout",
                    "Unsupported native Wine launcher ABI",
                ));
            }
        }
    }
    Ok(found)
}
fn detect_layout(payload: &Path) -> Result<(RunnerProfile, PathBuf)> {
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
            "Expected one Wine bin/ and lib/wine/ tree with both Windows architectures",
        ));
    }
    let p = candidates.pop().unwrap();
    let profile = if has_i386_launcher(&p)? {
        RunnerProfile::LinuxX86_64GlibcMultilib
    } else {
        RunnerProfile::LinuxX86_64GlibcWow64
    };
    profile.validate_launchers(&p)?;
    Ok((profile, p))
}
pub fn detect_profile(payload: &Path) -> Result<RunnerProfile> {
    Ok(detect_layout(payload)?.0)
}
fn layout(payload: &Path, manifest: &ComponentManifest) -> Result<PathBuf> {
    let expected = RunnerProfile::for_manifest(manifest).ok_or_else(|| {
        error(
            "unsupported_runner",
            "Only Linux x86-64 glibc WoW64 or multilib runners are supported",
        )
    })?;
    let (actual, path) = detect_layout(payload)?;
    if actual != expected {
        return Err(error(
            "invalid_runner_layout",
            format!(
                "Archive requires {}, not declared {}",
                actual.abi(),
                expected.abi()
            ),
        ));
    }
    Ok(path)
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

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn multilib_loader_requires_executable_i386_shared_elf() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("loader");
        assert!(check_i386_loader(&path).is_err());
        let mut header = [0u8; 52];
        header[..7].copy_from_slice(b"\x7fELF\x01\x01\x01");
        header[16..20].copy_from_slice(&[3, 0, 3, 0]);
        fs::write(&path, header).unwrap();
        assert!(check_i386_loader(&path).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(check_i386_loader(&path).is_ok());
        header[4] = 2;
        fs::write(&path, header).unwrap();
        assert!(check_i386_loader(&path).is_err());
    }
}
