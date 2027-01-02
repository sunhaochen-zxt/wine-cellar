// SPDX-License-Identifier: GPL-3.0-only
//! Pinned, data-only Hangover installation for the Android graphical smoke
//! test. All ARM64 ELF executables and native libraries are APK-installed,
//! separate from these verified PE/NLS/XKB data files.
use crate::domain::{CellarError, Result};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
};
const SIZE: u64 = 339_589_120;
const SHA: &str = "09cc7c2f43a1607d64b5f79e916939d0fefc8e1d094d09aee923abc4b8608793";
const MAIN: &str = "hangover-wine_11.9_aarch64.deb";
const XKB: &str = "xkeyboard-config_2.48-1_all.deb";
fn invalid(m: impl Into<String>) -> CellarError {
    CellarError::new("hangover_data_invalid", m)
}
fn allowed(p: &Path, main: bool) -> bool {
    if main {
        let b = Path::new("usr/opt/hangover-wine");
        p.starts_with(b.join("lib/wine/aarch64-windows"))
            || p.starts_with(b.join("lib/wine/i386-windows"))
            || p.starts_with(b.join("share/wine"))
    } else {
        p.starts_with("usr/share/xkeyboard-config-2")
    }
}
fn extract_data<R: Read>(
    r: R,
    dest: &Path,
    main: bool,
    seen: &mut HashSet<PathBuf>,
    total: &mut u64,
) -> Result<()> {
    let mut archive = tar::Archive::new(xz2::read::XzDecoder::new(r));
    for entry in archive.entries()? {
        let mut e = entry?;
        let p = e.path()?.into_owned();
        if p.components()
            .any(|c| !matches!(c, Component::CurDir | Component::Normal(_)))
        {
            return Err(invalid("Unsafe deb entry"));
        }
        let p: PathBuf = p
            .components()
            .filter_map(|c| {
                if let Component::Normal(s) = c {
                    Some(s)
                } else {
                    None
                }
            })
            .collect();
        let Ok(rel) = p.strip_prefix("data/data/com.termux/files") else {
            continue;
        };
        if !allowed(rel, main) {
            continue;
        }
        if rel.extension().and_then(|e| e.to_str()) == Some("a") {
            continue;
        } // developer import libraries
        let output = dest.join(rel);
        let kind = e.header().entry_type();
        if kind.is_dir() {
            fs::create_dir_all(output)?;
            continue;
        }
        if kind.is_symlink() {
            // XKB xorg aliases are optional; use the verified real evdev/base files.
            if !main {
                continue;
            }
            return Err(invalid("Unexpected symlink in Wine data"));
        }
        if !kind.is_file() || !seen.insert(rel.to_owned()) || seen.len() > 5000 {
            return Err(invalid("Unexpected data entry"));
        }
        let size = e.header().size()?;
        *total = total
            .checked_add(size)
            .ok_or_else(|| invalid("Data size overflow"))?;
        if *total > 2_500_000_000 {
            return Err(invalid("Data extraction limit exceeded"));
        }
        fs::create_dir_all(
            output
                .parent()
                .ok_or_else(|| invalid("Missing data parent"))?,
        )?;
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output)?;
        if io::copy(&mut e, &mut f)? != size {
            return Err(invalid("Truncated data file"));
        }
    }
    let mut dec = archive.into_inner();
    io::copy(&mut dec, &mut io::sink())?;
    Ok(())
}
fn extract_deb<R: Read>(
    mut r: R,
    dest: &Path,
    main: bool,
    seen: &mut HashSet<PathBuf>,
    total: &mut u64,
) -> Result<()> {
    let mut magic = [0; 8];
    r.read_exact(&mut magic)?;
    if &magic != b"!<arch>\n" {
        return Err(invalid("Invalid deb ar header"));
    }
    loop {
        let mut h = [0; 60];
        r.read_exact(&mut h)?;
        let name = std::str::from_utf8(&h[..16])
            .map_err(|_| invalid("Invalid ar name"))?
            .trim()
            .trim_end_matches('/');
        let size = std::str::from_utf8(&h[48..58])
            .map_err(|_| invalid("Invalid ar length"))?
            .trim()
            .parse::<u64>()
            .map_err(|_| invalid("Invalid ar length"))?;
        if &h[58..] != b"`\n" || size > SIZE {
            return Err(invalid("Invalid ar member"));
        }
        let mut part = (&mut r).take(size);
        if name == "data.tar.xz" {
            extract_data(&mut part, dest, main, seen, total)?;
            return Ok(());
        }
        if io::copy(&mut part, &mut io::sink())? != size {
            return Err(invalid("Truncated ar member"));
        }
        if size % 2 == 1 {
            let mut pad = [0];
            r.read_exact(&mut pad)?;
        }
    }
}
fn install(archive: &Path, dest: &Path) -> Result<(usize, u64)> {
    if dest.exists() {
        return Err(invalid("Destination already exists"));
    }
    let mut file = File::open(archive)?;
    if file.metadata()?.len() != SIZE {
        return Err(invalid("Wrong Hangover archive size"));
    }
    let mut h = Sha256::new();
    io::copy(&mut file, &mut h)?;
    if format!("{:x}", h.finalize()) != SHA {
        return Err(invalid("Hangover archive SHA-256 mismatch"));
    }
    file.seek(SeekFrom::Start(0))?;
    let stage = tempfile::Builder::new()
        .prefix(".hangover-stage-")
        .tempdir_in(dest.parent().ok_or_else(|| invalid("Missing parent"))?)?;
    let tree = stage.path().join("data");
    fs::create_dir(&tree)?;
    let mut tar = tar::Archive::new(file);
    let mut seen = HashSet::new();
    let mut total = 0;
    let mut main = false;
    let mut xkb = false;
    for e in tar.entries()? {
        let e = e?;
        let p = e.path()?.into_owned();
        if p.components()
            .any(|c| !matches!(c, Component::CurDir | Component::Normal(_)))
        {
            return Err(invalid("Unsafe outer archive path"));
        }
        if p.file_name().and_then(|s| s.to_str()) == Some(MAIN) {
            if main || !e.header().entry_type().is_file() {
                return Err(invalid("Duplicate main package"));
            }
            extract_deb(e, &tree, true, &mut seen, &mut total)?;
            main = true;
        } else if p.file_name().and_then(|s| s.to_str()) == Some(XKB) {
            if xkb || !e.header().entry_type().is_file() {
                return Err(invalid("Duplicate XKB package"));
            }
            extract_deb(e, &tree, false, &mut seen, &mut total)?;
            xkb = true;
        }
    }
    if !main || !xkb {
        return Err(invalid("Missing Wine or XKB package"));
    }
    let wine = tree.join("usr/opt/hangover-wine");
    for rel in [
        "lib/wine/aarch64-windows/ntdll.dll",
        "lib/wine/aarch64-windows/kernel32.dll",
        "lib/wine/aarch64-windows/winewayland.drv",
        "lib/wine/aarch64-windows/libarm64ecfex.dll",
        "lib/wine/aarch64-windows/libwow64fex.dll",
        "lib/wine/aarch64-windows/notepad.exe",
        "share/wine/nls/l_intl.nls",
    ] {
        if !wine.join(rel).is_file() {
            return Err(invalid(format!("Missing required data: {rel}")));
        }
    }
    if !tree
        .join("usr/share/xkeyboard-config-2/rules/evdev")
        .is_file()
    {
        return Err(invalid("Missing XKB rules"));
    }
    fs::write(tree.join(".verified-hangover-data"), SHA)?;
    fs::rename(&tree, dest)?;
    Ok((seen.len(), total))
}
/// Initialize a new isolated prefix with the matching native and WoW64 PE
/// files; never overwrite a user prefix, share mutable hardlinks, or fabricate
/// a registry. Wineboot still has to create and validate the registry.
fn seed_prefix(data: &Path, prefix: &Path) -> Result<(usize, u64)> {
    use std::os::unix::fs::symlink;
    if fs::read_to_string(data.join(".verified-hangover-data"))?.trim() != SHA {
        return Err(invalid("Unverified Hangover data"));
    }
    if prefix.exists() {
        return Err(invalid("Prefix already exists"));
    }
    let parent = prefix
        .parent()
        .ok_or_else(|| invalid("Missing prefix parent"))?;
    let stage = tempfile::Builder::new()
        .prefix(".hangover-prefix-")
        .tempdir_in(parent)?;
    let tree = stage.path().join("prefix");
    let drive = tree.join("drive_c/windows");
    fs::create_dir_all(&drive)?;
    fs::create_dir(tree.join("dosdevices"))?;
    symlink("../drive_c", tree.join("dosdevices/c:"))?;
    symlink("/", tree.join("dosdevices/z:"))?;
    let wine = data.join("usr/opt/hangover-wine");
    let mut count = 0usize;
    let mut bytes = 0u64;
    for (src, dst) in [
        ("aarch64-windows", "system32"),
        ("i386-windows", "syswow64"),
    ] {
        let target = drive.join(dst);
        fs::create_dir(&target)?;
        for entry in fs::read_dir(wine.join("lib/wine").join(src))? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                return Err(invalid("Unexpected PE path"));
            }
            bytes = bytes
                .checked_add(fs::copy(entry.path(), target.join(entry.file_name()))?)
                .ok_or_else(|| invalid("Prefix size overflow"))?;
            count += 1;
        }
        if !target.join("kernel32.dll").is_file() || !target.join("ntdll.dll").is_file() {
            return Err(invalid("Missing matching Windows system DLLs"));
        }
    }
    for entry in fs::read_dir(wine.join("share/wine/nls"))? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && entry.path().extension().and_then(|e| e.to_str()) == Some("nls")
        {
            bytes = bytes
                .checked_add(fs::copy(
                    entry.path(),
                    drive.join("system32").join(entry.file_name()),
                )?)
                .ok_or_else(|| invalid("Prefix size overflow"))?;
            count += 1;
        }
    }
    fs::rename(tree, prefix)?;
    Ok((count, bytes))
}

#[cfg(any(target_os = "android", feature = "android-jni-smoke"))]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_winecellar_hangoverprobe_HangoverInstall_nativeSeedPrefix(
    mut env: jni::JNIEnv,
    _: jni::objects::JClass,
    data: jni::objects::JString,
    prefix: jni::objects::JString,
) -> jni::sys::jstring {
    let result = (|| -> std::result::Result<String, String> {
        let data: String = env.get_string(&data).map_err(|e| e.to_string())?.into();
        let prefix: String = env.get_string(&prefix).map_err(|e| e.to_string())?.into();
        let (n, b) = seed_prefix(Path::new(&data), Path::new(&prefix)).map_err(|e| e.message)?;
        Ok(format!("PREFIX_SEED=PASS files={n} bytes={b}"))
    })();
    match result {
        Ok(s) => env
            .new_string(s)
            .map(|v| v.into_raw())
            .unwrap_or(std::ptr::null_mut()),
        Err(e) => {
            let _ = env.throw_new("java/io/IOException", e);
            std::ptr::null_mut()
        }
    }
}
#[cfg(any(target_os = "android", feature = "android-jni-smoke"))]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_winecellar_hangoverprobe_HangoverInstall_nativeInstall(
    mut env: jni::JNIEnv,
    _: jni::objects::JClass,
    archive: jni::objects::JString,
    dest: jni::objects::JString,
) -> jni::sys::jstring {
    let result = (|| -> std::result::Result<String, String> {
        let a: String = env.get_string(&archive).map_err(|e| e.to_string())?.into();
        let d: String = env.get_string(&dest).map_err(|e| e.to_string())?.into();
        let (n, b) = install(Path::new(&a), Path::new(&d)).map_err(|e| e.message)?;
        Ok(format!("DATA_INSTALL=PASS files={n} bytes={b}"))
    })();
    match result {
        Ok(s) => env
            .new_string(s)
            .map(|v| v.into_raw())
            .unwrap_or(std::ptr::null_mut()),
        Err(e) => {
            let _ = env.throw_new("java/io/IOException", e);
            std::ptr::null_mut()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_hangover_data_archive() {
        let Ok(a) = std::env::var("CELLAR_HANGOVER_TAR") else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("data");
        let (count, bytes) = install(Path::new(&a), &dest).unwrap();
        assert!(count > 2000 && bytes > 1_000_000_000);
        assert!(!dest.join("usr/opt/hangover-wine/bin/wine").exists());
        assert!(
            !dest
                .join("usr/opt/hangover-wine/lib/wine/aarch64-unix/ntdll.so")
                .exists()
        );
        assert!(install(Path::new(&a), &dest).is_err());
        let prefix = tmp.path().join("prefix");
        let (n, b) = seed_prefix(&dest, &prefix).unwrap();
        assert!(n > 1500 && b > 1_000_000_000);
        assert_eq!(
            fs::read_link(prefix.join("dosdevices/c:")).unwrap(),
            Path::new("../drive_c")
        );
        assert!(
            prefix
                .join("dosdevices/c:/windows/system32/kernel32.dll")
                .is_file()
        );
        assert!(
            prefix
                .join("dosdevices/c:/windows/syswow64/kernel32.dll")
                .is_file()
        );
        assert!(!prefix.join("system.reg").exists());
        fs::write(prefix.join("system.reg"), "sentinel").unwrap();
        assert!(seed_prefix(&dest, &prefix).is_err());
        assert_eq!(
            fs::read_to_string(prefix.join("system.reg")).unwrap(),
            "sentinel"
        );
    }
}
