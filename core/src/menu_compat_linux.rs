// SPDX-License-Identifier: GPL-3.0-only
//! A relocatable managed runner may deliberately omit the menu builder while
//! its upstream wine.inf still installs the default RunServices command.
//! Remove only that exact stale default after the private wineserver has
//! stopped. Never replace a runner executable or delete a user-defined value.
use crate::domain::{CellarError, Result};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};
use xattr::FileExt;

const MAX_REGISTRY: u64 = 64 * 1024 * 1024;
const DEFAULT: &str = r#""winemenubuilder"="C:\\windows\\system32\\winemenubuilder.exe -a -r""#;
const KEY: &str = r"Software\\Microsoft\\Windows\\CurrentVersion\\RunServices";
const KEY_WOW: &str = r"Software\\Wow6432Node\\Microsoft\\Windows\\CurrentVersion\\RunServices";
const INF_DEFAULT: &str =
    r#"HKLM,%CurrentVersion%\RunServices,"winemenubuilder",2,"%11%\winemenubuilder.exe -a -r""#;

fn err(message: impl Into<String>) -> CellarError {
    CellarError::new("menu_compat", message)
}
fn regular(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
}
fn ordinary_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}
fn missing_from_runner(loader: &Path) -> bool {
    let Some(root) = loader.parent().and_then(Path::parent) else {
        return false;
    };
    let lib = root.join("lib/wine");
    let x64 = lib.join("x86_64-windows");
    // Only the verified standard managed layout. Unknown layouts and system
    // Wine are not guessed at; absence must be demonstrated, not inferred
    // from a brand or a Wine version number.
    let inf = root.join("share/wine/wine.inf");
    if !regular(&x64.join("ntdll.dll")) || !regular(&inf) {
        return false;
    }
    let Ok(file) = File::open(&inf) else {
        return false;
    };
    let mut contents = String::new();
    if file
        .take(2 * 1024 * 1024)
        .read_to_string(&mut contents)
        .is_err()
        || !contents
            .lines()
            .any(|line| line.trim().eq_ignore_ascii_case(INF_DEFAULT))
    {
        return false;
    }
    ["x86_64-windows", "i386-windows"].iter().all(|arch| {
        let path = lib.join(arch).join("winemenubuilder.exe");
        fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    })
}
fn prefix_has_builder(prefix: &Path) -> Result<bool> {
    let windows = prefix.join("drive_c/windows");
    if !ordinary_dir(&windows) {
        return Ok(true);
    } // unrecognized, skip
    for arch in ["system32", "syswow64"] {
        let dir = windows.join(arch);
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        }
        for e in fs::read_dir(dir)? {
            if e?
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("winemenubuilder.exe")
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
/// Input is Wine's stopped, v2 textual registry. Preserve every byte except
/// the exact default line in one of its exact two standard key sections.
fn remove_default(input: &str) -> Option<String> {
    if !input.starts_with("WINE REGISTRY Version 2\n")
        && !input.starts_with("WINE REGISTRY Version 2\r\n")
    {
        return None;
    }
    let mut section = false;
    let mut changed = false;
    let mut out = String::with_capacity(input.len());
    for line in input.split_inclusive('\n') {
        let text = line.trim_end_matches(['\r', '\n']);
        if let Some(rest) = text.strip_prefix('[') {
            section = rest.split_once(']').is_some_and(|(s, _)| {
                s.eq_ignore_ascii_case(KEY) || s.eq_ignore_ascii_case(KEY_WOW)
            });
        }
        if section && text.eq_ignore_ascii_case(DEFAULT) {
            changed = true;
            continue;
        }
        out.push_str(line);
    }
    changed.then_some(out)
}
pub(crate) fn repair(prefix: &Path, loader: &Path) -> Result<bool> {
    if !missing_from_runner(loader) || prefix_has_builder(prefix)? {
        return Ok(false);
    }
    let path = prefix.join("system.reg");
    let mut source = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let before = source.metadata()?;
    if !before.is_file()
        || before.uid() != unsafe { libc::geteuid() }
        || before.mode() & 0o022 != 0
        || before.len() > MAX_REGISTRY
    {
        return Ok(false);
    }
    let mut bytes = Vec::new();
    (&mut source)
        .take(MAX_REGISTRY + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != before.len() {
        return Err(err("Registry changed while reading"));
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok(false);
    };
    let Some(updated) = remove_default(text) else {
        return Ok(false);
    };
    let mut temp = tempfile::NamedTempFile::new_in(prefix)?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(before.mode() & 0o777))?;
    match source.list_xattr() {
        Ok(names) => {
            for n in names {
                if let Some(v) = source.get_xattr(&n)? {
                    temp.as_file().set_xattr(&n, &v)?;
                }
            }
        }
        Err(e) if e.raw_os_error() == Some(libc::EOPNOTSUPP) => {}
        Err(e) => return Err(e.into()),
    }
    temp.write_all(updated.as_bytes())?;
    temp.as_file().sync_all()?;
    let after = fs::symlink_metadata(&path)?;
    if !after.is_file()
        || (
            after.dev(),
            after.ino(),
            after.len(),
            after.mtime(),
            after.mtime_nsec(),
        ) != (
            before.dev(),
            before.ino(),
            before.len(),
            before.mtime(),
            before.mtime_nsec(),
        )
    {
        return Err(err("Registry changed before update; left unchanged"));
    }
    temp.persist(&path).map_err(|e| err(e.to_string()))?;
    File::open(prefix)?.sync_all()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_default_only_preserve_other_bytes_and_user_override() {
        let header = "WINE REGISTRY Version 2\n";
        let input = format!(
            "{header}[{KEY}] 42\n{DEFAULT}\n\"other\"=\"keep\"\n[Other] 3\n{DEFAULT}\n[{KEY_WOW}] 43\n\"winemenubuilder\"=\"C:\\\\custom.exe\"\n"
        );
        let expected = format!(
            "{header}[{KEY}] 42\n\"other\"=\"keep\"\n[Other] 3\n{DEFAULT}\n[{KEY_WOW}] 43\n\"winemenubuilder\"=\"C:\\\\custom.exe\"\n"
        );
        assert_eq!(remove_default(&input), Some(expected.clone()));
        assert!(remove_default(&expected).is_none());
        assert!(remove_default(&format!("[{KEY}]\n{DEFAULT}\n")).is_none());
    }
    #[test]
    fn managed_layout_missing_builder_repair_is_atomic_and_not_done_if_helper_exists() {
        let dir = tempfile::tempdir().unwrap();
        let runner = dir.path().join("runner");
        let lib = runner.join("lib/wine/x86_64-windows");
        fs::create_dir_all(&lib).unwrap();
        fs::create_dir_all(runner.join("share/wine")).unwrap();
        fs::create_dir_all(runner.join("bin")).unwrap();
        fs::write(lib.join("ntdll.dll"), "").unwrap();
        fs::write(runner.join("share/wine/wine.inf"), INF_DEFAULT).unwrap();
        let prefix = dir.path().join("prefix");
        fs::create_dir_all(prefix.join("drive_c/windows/system32")).unwrap();
        let reg = prefix.join("system.reg");
        let original = format!("WINE REGISTRY Version 2\n[{KEY}] 99\n{DEFAULT}\n");
        fs::write(&reg, &original).unwrap();
        let loader = runner.join("bin/wine");
        assert!(repair(&prefix, &loader).unwrap());
        assert_eq!(
            fs::read_to_string(&reg).unwrap(),
            format!("WINE REGISTRY Version 2\n[{KEY}] 99\n")
        );
        assert!(!repair(&prefix, &loader).unwrap());
        fs::write(&reg, &original).unwrap();
        fs::write(lib.join("winemenubuilder.exe"), "").unwrap();
        assert!(!repair(&prefix, &loader).unwrap());
        assert_eq!(fs::read_to_string(&reg).unwrap(), original);
    }
}
