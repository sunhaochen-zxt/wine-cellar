// SPDX-License-Identifier: GPL-3.0-only
//! Android Bionic runner storage. The only downloadable runner currently
//! accepted is the exact publisher WCP validated by the device diagnostic.
use crate::domain::{CellarError, Result, Runtime};
use sha2::{Digest, Sha256};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};
pub const ID: &str = "managed-aef2dde1d2af22801bcff09d0df66505543d89d2a13e564e11a203d1b09ab542";
pub const SHA256: &str = "aef2dde1d2af22801bcff09d0df66505543d89d2a13e564e11a203d1b09ab542";
pub const SIZE: u64 = 78_337_732;
const UNPACKED: u64 = 398_679_820;
const ENTRIES: usize = 2255;
const LINKS: usize = 14;

fn invalid(message: impl Into<String>) -> CellarError {
    CellarError::new("android_runner_invalid", message)
}
fn private_dir(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Ok(()) => fs::set_permissions(path, fs::Permissions::from_mode(0o700))?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.file_type().is_symlink() {
        return Err(invalid("Unsafe Android private directory"));
    }
    Ok(())
}
fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|c| matches!(c, Component::Normal(_)))
}
fn valid_link(path: &Path, target: &Path) -> bool {
    let Some(p) = path.to_str() else { return false };
    let Some(t) = target.to_str() else {
        return false;
    };
    match p {
        "bin/wine" => t == "../lib/wine/x86_64-unix/wine",
        "bin/wine-preloader" => t == "../lib/wine/x86_64-unix/wine-preloader",
        "bin/winedbg" | "bin/winepath" | "bin/winemine" | "bin/winecfg" | "bin/wineconsole"
        | "bin/regsvr32" | "bin/msiexec" | "bin/msidb" | "bin/winefile" | "bin/notepad"
        | "bin/regedit" | "bin/wineboot" => t == "wine",
        _ => false,
    }
}
pub struct RunnerStore {
    root: PathBuf,
}
impl RunnerStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
    fn parent(&self) -> PathBuf {
        self.root.join("android-runners")
    }
    pub fn path(&self) -> PathBuf {
        self.parent().join(ID)
    }
    pub fn discover(&self) -> Result<Vec<Runtime>> {
        let path = self.path();
        if !path.exists() {
            return Ok(vec![]);
        }
        self.verify_layout(&path)?;
        Ok(vec![Runtime {
            id: ID.into(),
            name: "GameNative Proton 11.0-3 · Android Bionic".into(),
            executable: path.join("bin/wine").to_string_lossy().into_owned(),
        }])
    }
    pub fn verify_layout(&self, path: &Path) -> Result<()> {
        for dir in [self.parent(), path.to_path_buf()] {
            let m = fs::symlink_metadata(&dir)?;
            if !m.is_dir() || m.file_type().is_symlink() {
                return Err(invalid("Runner root is not a real directory"));
            }
        }
        if fs::read_to_string(path.join(".cellar-ready"))?.trim() != SHA256 {
            return Err(invalid(
                "Runner digest marker does not match the pinned release",
            ));
        }
        let root = path.canonicalize()?;
        for name in [
            "bin/wine",
            "bin/wineserver",
            "lib/wine/x86_64-unix/ntdll.so",
        ] {
            let resolved = path.join(name).canonicalize()?;
            if !resolved.starts_with(&root) || !resolved.is_file() {
                return Err(invalid("Missing or escaping runner file"));
            }
            let mut f = File::open(&resolved)?;
            let mut h = [0u8; 20];
            f.read_exact(&mut h)?;
            if &h[..4] != b"\x7fELF"
                || h[4] != 2
                || h[5] != 1
                || u16::from_le_bytes([h[18], h[19]]) != 62
            {
                return Err(invalid("Runner is not x86-64 little-endian ELF"));
            }
        }
        Ok(())
    }
    pub fn install(&self, archive: &Path) -> Result<Runtime> {
        private_dir(&self.root)?;
        let inbox = self.root.join("runner-inbox");
        private_dir(&inbox)?;
        let canonical = inbox.canonicalize()?;
        if archive
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .as_ref()
            != Some(&canonical)
            || archive.file_name().and_then(|s| s.to_str()) != Some("bionic-proton.wcp.xz")
        {
            return Err(invalid(
                "Only the application-owned runner inbox is accepted",
            ));
        }
        let m = fs::symlink_metadata(archive)?;
        if !m.is_file() || m.file_type().is_symlink() || m.len() != SIZE {
            return Err(invalid("Unexpected archive type or size"));
        }
        private_dir(&self.parent())?;
        let path = self.path();
        if path.exists() {
            return self
                .discover()?
                .pop()
                .ok_or_else(|| invalid("Runner missing"));
        }
        // Verify a private staging copy, then extract that same immutable file.
        let stage = tempfile::Builder::new()
            .prefix(".install-")
            .tempdir_in(self.parent())?;
        let staged = stage.path().join("archive.xz");
        let mut source = File::open(archive)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)?;
        let mut hasher = Sha256::new();
        let mut count = 0u64;
        let mut buf = [0u8; 65536];
        loop {
            let n = source.read(&mut buf)?;
            if n == 0 {
                break;
            }
            count += n as u64;
            if count > SIZE {
                return Err(invalid("Archive exceeds expected size"));
            }
            hasher.update(&buf[..n]);
            output.write_all(&buf[..n])?;
        }
        output.sync_all()?;
        drop(output);
        if count != SIZE || format!("{:x}", hasher.finalize()) != SHA256 {
            return Err(invalid("Runner SHA-256 mismatch"));
        }
        let extracted = stage.path().join("runner");
        private_dir(&extracted)?;
        extract(File::open(staged)?, &extracted, ENTRIES, UNPACKED, LINKS)?;
        fs::write(extracted.join(".cellar-ready"), SHA256)?;
        self.verify_layout(&extracted)?;
        // Same private filesystem; never replace an installed runner.
        if path.exists() {
            return Err(invalid("Runner was installed concurrently"));
        }
        fs::rename(&extracted, &path)?;
        self.discover()?
            .pop()
            .ok_or_else(|| invalid("Runner installation incomplete"))
    }
}
fn extract<R: Read>(
    reader: R,
    root: &Path,
    expected_entries: usize,
    expected_bytes: u64,
    expected_links: usize,
) -> Result<()> {
    let mut archive = tar::Archive::new(xz2::read::XzDecoder::new(reader));
    let mut seen = HashSet::new();
    let mut links = BTreeMap::new();
    let mut total = 0u64;
    for entry in archive.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.into_owned();
        if !safe_relative(&name) || !seen.insert(name.clone()) || seen.len() > expected_entries {
            return Err(invalid("Unsafe, duplicate or excessive WCP entry"));
        }
        let top = name
            .components()
            .next()
            .and_then(|p| p.as_os_str().to_str())
            .unwrap_or("");
        if !["bin", "lib", "share", "profile.json", "prefixPack.txz"].contains(&top) {
            return Err(invalid("Unexpected WCP root"));
        }
        let dest = root.join(&name);
        let kind = entry.header().entry_type();
        let size = entry.header().size()?;
        if kind.is_dir() {
            if size != 0 {
                return Err(invalid("Directory with payload"));
            }
            fs::create_dir_all(&dest)?;
        } else if kind.is_symlink() {
            let target = entry
                .link_name()?
                .ok_or_else(|| invalid("Missing alias"))?
                .into_owned();
            if size != 0 || !valid_link(&name, &target) {
                return Err(invalid("Unexpected WCP alias"));
            }
            links.insert(dest, target);
        } else if kind.is_file() {
            total = total
                .checked_add(size)
                .ok_or_else(|| invalid("Entry size overflow"))?;
            if total > expected_bytes {
                return Err(invalid("WCP exceeds unpacked size"));
            }
            fs::create_dir_all(dest.parent().ok_or_else(|| invalid("Missing parent"))?)?;
            let mode = entry.header().mode()?;
            let mut out = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&dest)?;
            if std::io::copy(&mut entry, &mut out)? != size {
                return Err(invalid("Truncated WCP file"));
            }
            fs::set_permissions(
                &dest,
                fs::Permissions::from_mode(if mode & 0o111 != 0 { 0o700 } else { 0o600 }),
            )?;
        } else {
            return Err(invalid("Unsupported WCP entry type"));
        }
    }
    if seen.len() != expected_entries || total != expected_bytes || links.len() != expected_links {
        return Err(invalid("Unexpected WCP content totals"));
    }
    // No alias can be followed during extraction of regular files.
    for (link, target) in &links {
        symlink(target, link)?;
    }
    let canonical = root.canonicalize()?;
    for link in links.keys() {
        let resolved = link.canonicalize()?;
        if !resolved.starts_with(&canonical) || !resolved.is_file() {
            return Err(invalid("Escaping/missing alias target"));
        }
    }
    // Finish decoding to check the XZ trailer.
    let mut decoder = archive.into_inner();
    let mut rest = Vec::new();
    decoder.by_ref().take(16384).read_to_end(&mut rest)?;
    if rest.iter().any(|b| *b != 0) {
        return Err(invalid("Unexpected WCP trailer"));
    }
    if decoder.read(&mut [0u8; 1])? != 0 {
        return Err(invalid("Excess WCP trailer"));
    }
    Ok(())
}
