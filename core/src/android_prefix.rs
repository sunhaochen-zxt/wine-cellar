// SPDX-License-Identifier: GPL-3.0-only
//! Initialize the pinned Bionic runner using its own relocatable prefix pack.
//! GameNative's ContainerManager also copies the matching Unix runner's
//! Windows PE files into system32 and syswow64 after extracting the pack.
use crate::domain::{CellarError, Result};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{Cursor, Read},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Component, Path},
};
const PACK_BYTES: u64 = 8_270_828;
const PACK_SHA256: &str = "d8d1d8af905af40ae7f37114de1cf87575f88827fd8e2780cd2f92d7852a8ed0";
const PACK_ENTRIES: usize = 452;
const PACK_CONTENT: u64 = 65_760_700;

fn invalid(message: impl Into<String>) -> CellarError {
    CellarError::new("android_prefix_invalid", message)
}

pub fn initialized(prefix: &Path) -> bool {
    prefix
        .parent()
        .is_some_and(|p| p.join(".android-prefix-initialized").is_file())
        && prefix.join("system.reg").is_file()
        && prefix
            .join("drive_c/windows/system32/kernel32.dll")
            .is_file()
        && prefix
            .join("drive_c/windows/syswow64/kernel32.dll")
            .is_file()
}

pub fn mark_initialized(prefix: &Path) -> Result<()> {
    if !prefix.join("system.reg").is_file()
        || !prefix
            .join("drive_c/windows/system32/kernel32.dll")
            .is_file()
        || !prefix
            .join("drive_c/windows/syswow64/kernel32.dll")
            .is_file()
    {
        return Err(invalid(
            "Wine prefix registry or matching system DLLs are missing",
        ));
    }
    let parent = prefix
        .parent()
        .ok_or_else(|| invalid("Missing prefix parent"))?;
    let marker = parent.join(".android-prefix-initialized");
    if !marker.exists() {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(marker)?
            .sync_all()?;
    }
    Ok(())
}

/// Only publish to a genuinely empty prefix while the caller holds its lease.
/// Never overwrite or move files of an existing Bottle.
pub fn seed_if_empty(prefix: &Path, runner: &Path) -> Result<bool> {
    if !fs::symlink_metadata(prefix)?.is_dir() {
        return Err(invalid("Prefix is not a real directory"));
    }
    if fs::read_dir(prefix)?.next().is_some() {
        return Ok(false);
    }
    let parent = prefix
        .parent()
        .ok_or_else(|| invalid("Missing prefix parent"))?;
    let pack = runner.join("prefixPack.txz");
    let metadata = fs::symlink_metadata(&pack)?;
    if !metadata.is_file() || metadata.len() != PACK_BYTES {
        return Err(invalid("Unexpected Bionic prefix pack"));
    }
    // Read and hash the exact bytes that will be decoded.
    let mut bytes = Vec::with_capacity(PACK_BYTES as usize);
    File::open(pack)?
        .take(PACK_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != PACK_BYTES || format!("{:x}", Sha256::digest(&bytes)) != PACK_SHA256 {
        return Err(invalid("Bionic prefix pack SHA-256 mismatch"));
    }
    let stage = tempfile::Builder::new()
        .prefix(".android-prefix-")
        .tempdir_in(parent)?;
    let dest = stage.path().join("prefix");
    fs::create_dir(&dest)?;
    fs::set_permissions(&dest, fs::Permissions::from_mode(0o700))?;
    extract_pack(Cursor::new(bytes), &dest, PACK_ENTRIES, PACK_CONTENT)?;
    // Same runner provides both PE architectures. Copy instead of hardlink:
    // later DLL/component changes in one Bottle must not affect any other.
    for (src, dst, expected) in [
        ("x86_64-windows", "system32", 1030usize),
        ("i386-windows", "syswow64", 1017usize),
    ] {
        let source = runner.join("lib/wine").join(src);
        let target = dest.join("drive_c/windows").join(dst);
        if !fs::symlink_metadata(&source)?.is_dir() || !fs::symlink_metadata(&target)?.is_dir() {
            return Err(invalid("Missing matching PE directory"));
        }
        let mut count = 0;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                return Err(invalid("Unexpected non-file in runner PE directory"));
            }
            count += 1;
            let name = entry.file_name();
            let out = target.join(name);
            match fs::symlink_metadata(&out) {
                Ok(m) if m.is_file() => continue, // preserve template-supplied files
                Ok(_) => return Err(invalid("Non-file in prefix PE directory")),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
            fs::copy(entry.path(), &out)?;
            fs::set_permissions(out, fs::Permissions::from_mode(0o600))?;
        }
        if count != expected {
            return Err(invalid("Unexpected number of runner PE files"));
        }
        let required: &[&str] = if dst == "system32" {
            &["kernel32.dll", "ntdll.dll", "wineboot.exe", "services.exe"]
        } else {
            &["kernel32.dll", "ntdll.dll"]
        };
        for name in required {
            if !target.join(name).is_file() {
                return Err(invalid(format!("Missing {dst}/{name}")));
            }
        }
    }
    // The original empty directory is replaced atomically; if any step above
    // fails, TempDir cleans the staging tree and the original is untouched.
    if fs::read_dir(prefix)?.next().is_some() {
        return Err(invalid("Prefix changed during initialization"));
    }
    fs::rename(&dest, prefix)?;
    Ok(true)
}
fn extract_pack<R: Read>(
    reader: R,
    dest: &Path,
    expected_entries: usize,
    expected_bytes: u64,
) -> Result<()> {
    let mut archive = tar::Archive::new(xz2::read::XzDecoder::new(reader));
    let mut seen = HashSet::new();
    let mut bytes = 0u64;
    let mut links = Vec::new();
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let rel = path
            .strip_prefix(".wine")
            .map_err(|_| invalid("Unexpected prefix pack root"))?;
        if !rel.components().all(|c| matches!(c, Component::Normal(_)))
            || !seen.insert(rel.to_owned())
            || seen.len() > expected_entries
        {
            return Err(invalid("Unsafe, duplicate or excessive prefix pack entry"));
        }
        let out = dest.join(rel);
        let kind = entry.header().entry_type();
        let size = entry.header().size()?;
        if kind.is_dir() && size == 0 {
            fs::create_dir_all(out)?;
        } else if kind.is_file() && !rel.as_os_str().is_empty() {
            bytes = bytes
                .checked_add(size)
                .ok_or_else(|| invalid("Prefix size overflow"))?;
            if bytes > expected_bytes {
                return Err(invalid("Prefix pack exceeds content size"));
            }
            fs::create_dir_all(out.parent().ok_or_else(|| invalid("Missing parent"))?)?;
            let mut file = OpenOptions::new().write(true).create_new(true).open(&out)?;
            if std::io::copy(&mut entry, &mut file)? != size {
                return Err(invalid("Truncated prefix file"));
            }
            fs::set_permissions(out, fs::Permissions::from_mode(0o600))?;
        } else if kind.is_symlink() && size == 0 {
            let link = entry
                .link_name()?
                .ok_or_else(|| invalid("Missing prefix link"))?;
            if !((rel == Path::new("dosdevices/c:") && link == Path::new("../drive_c"))
                || (rel == Path::new("dosdevices/z:") && link == Path::new("/")))
            {
                return Err(invalid("Unexpected prefix pack symlink"));
            }
            links.push((out, link.into_owned()));
        } else {
            return Err(invalid("Unsupported prefix pack entry"));
        }
    }
    if seen.len() != expected_entries || bytes != expected_bytes || links.len() != 2 {
        return Err(invalid("Unexpected prefix pack totals"));
    }
    // Create the two Wine drive maps after all files are written, never follow
    // them during extraction. Z: is the normal Wine root view, still Android-sandboxed.
    for (out, link) in links {
        symlink(link, out)?;
    }
    let mut decoder = archive.into_inner();
    let mut rest = Vec::new();
    decoder.by_ref().take(16384).read_to_end(&mut rest)?;
    if rest.iter().any(|b| *b != 0) || decoder.read(&mut [0u8; 1])? != 0 {
        return Err(invalid("Unexpected prefix pack trailer"));
    }
    Ok(())
}
