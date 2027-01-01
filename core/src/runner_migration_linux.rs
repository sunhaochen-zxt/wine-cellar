// SPDX-License-Identifier: GPL-3.0-only
//! Run Wine's upgrade on a disposable prefix inside a private bubblewrap
//! mount/PID/network namespace. The live prefix is *not* mounted; its usual
//! absolute path is backed by the staged copy. No ambient home, display
//! sockets, host writable drives or root privilege are required.
use crate::domain::{CellarError, Result};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    os::unix::{
        fs::{PermissionsExt, symlink},
        process::CommandExt,
    },
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const LIMIT: usize = 16 * 1024;
const TIMEOUT: Duration = Duration::from_secs(240);
fn error(code: &str, message: impl Into<String>) -> CellarError {
    CellarError::new(code, message)
}

pub fn sandbox() -> Option<PathBuf> {
    // A user-supplied executable or PATH shim is not a sandbox.
    ["/usr/bin/bwrap", "/bin/bwrap"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

fn valid_absolute(path: &Path) -> bool {
    path.is_absolute()
        && path.components().any(|p| matches!(p, Component::Normal(_)))
        && !path.components().any(|p| matches!(p, Component::ParentDir))
}
fn drain(mut input: impl Read) -> String {
    let mut latest = Vec::new();
    let mut buf = [0u8; 4096];
    while let Ok(n) = input.read(&mut buf) {
        if n == 0 {
            break;
        }
        latest.extend_from_slice(&buf[..n]);
        if latest.len() > LIMIT {
            latest.drain(..latest.len() - LIMIT);
        }
    }
    String::from_utf8_lossy(&latest).into_owned()
}
// Classify symbolic links lexically using the prefix's *production* path.
// Existing user drive/folder mappings should not be rewritten just because
// their external targets were unavailable in the isolated namespace.
fn lexical(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::RootDir => result.push("/"),
            Component::ParentDir => {
                result.pop();
            }
            Component::Normal(name) => result.push(name),
            _ => (),
        }
    }
    result
}
type LinkMap = BTreeMap<PathBuf, PathBuf>;
fn external_links(root: &Path, live: &Path, source: &Path, target: &Path) -> Result<LinkMap> {
    let mut result = LinkMap::new();
    let mut dirs = vec![PathBuf::new()];
    let mut objects = 0usize;
    while let Some(relative) = dirs.pop() {
        for item in fs::read_dir(root.join(&relative))? {
            let item = item?;
            objects += 1;
            if objects > 1_000_000 {
                return Err(error("migration_limit", "Too many prefix objects"));
            }
            let path = relative.join(item.file_name());
            if path.components().count() > 96 {
                return Err(error("migration_limit", "Prefix path is too deep"));
            }
            let metadata = item.file_type()?;
            if metadata.is_dir() {
                dirs.push(path);
            } else if metadata.is_symlink() {
                let link = fs::read_link(item.path())?;
                let full = if link.is_absolute() {
                    lexical(&link)
                } else {
                    lexical(&live.join(path.parent().unwrap()).join(&link))
                };
                if !full.starts_with(live) && !full.starts_with(source) && !full.starts_with(target)
                {
                    result.insert(path, link);
                }
            }
        }
    }
    Ok(result)
}
fn restore_external_links(root: &Path, original: &LinkMap) -> Result<()> {
    for (rel, expected) in original {
        let mut parent = root.to_path_buf();
        for part in rel.parent().unwrap().components() {
            parent.push(part);
            let m = fs::symlink_metadata(&parent).map_err(|_| {
                error(
                    "migration_link_conflict",
                    "Wine changed an external mapping's parent directory",
                )
            })?;
            if !m.is_dir() || m.file_type().is_symlink() {
                return Err(error(
                    "migration_link_conflict",
                    "Wine changed an external mapping's parent directory",
                ));
            }
        }
        let path = root.join(rel);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_symlink() => {
                if fs::read_link(&path)? == *expected {
                    continue;
                }
                fs::remove_file(&path)?;
            }
            Ok(_) => {
                return Err(error(
                    "migration_link_conflict",
                    "Wine replaced a mapped link with real data; original environment is unchanged",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        symlink(expected, &path)?;
    }
    Ok(())
}

const SCRIPT: &str = r#"
set -eu
export WINEDLLOVERRIDES=mscoree,mshtml=
"$1" wineboot.exe --update
"$2" -w
unset WINEDLLOVERRIDES
"$1" 'C:\windows\system32\cmd.exe' /c echo WINE_CELLAR_64_OK > /tmp/probe64
"$2" -w
grep -F WINE_CELLAR_64_OK /tmp/probe64
"$1" 'C:\windows\syswow64\cmd.exe' /c echo WINE_CELLAR_32_OK > /tmp/probe32
"$2" -w
grep -F WINE_CELLAR_32_OK /tmp/probe32
printf '\nWINE_CELLAR_MIGRATION_PASS\n'
"#;

pub fn migrate(
    live: &Path,
    staged: &Path,
    source_wine: &Path,
    target_wine: &Path,
    target_server: &Path,
    check: &dyn Fn() -> Result<()>,
) -> Result<()> {
    let bwrap = sandbox().ok_or_else(|| {
        error(
            "migration_sandbox_unavailable",
            "Install the Linux bubblewrap package to migrate Wine safely",
        )
    })?;
    let live = live.canonicalize()?;
    let staged = staged.canonicalize()?;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| valid_absolute(p))
        .ok_or_else(|| error("invalid_home", "Migration requires an absolute HOME"))?;
    // Keep the regular path of the prefix and runner inside the sandbox.
    // The actual live directory remains outside its mount namespace.
    let source_root = source_wine
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| error("invalid_runtime", "Invalid source runner layout"))?;
    let target_root = target_wine
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| error("invalid_runtime", "Invalid target runner layout"))?;
    let forbidden = [
        "/usr", "/bin", "/sbin", "/lib", "/lib64", "/etc", "/dev", "/proc", "/sys", "/run", "/tmp",
    ];
    if !valid_absolute(&live)
        || !valid_absolute(&staged)
        || live == staged
        || staged.starts_with(&live)
        || live.starts_with(&staged)
        || forbidden.iter().any(|p| home == Path::new(p))
        || live == home
        || home.starts_with(&live)
        || !valid_absolute(source_root)
        || !valid_absolute(target_root)
        || source_root.starts_with(&live)
        || target_root.starts_with(&live)
        || live.starts_with(source_root)
        || live.starts_with(target_root)
        || source_root.starts_with(&staged)
        || target_root.starts_with(&staged)
        || staged.starts_with(source_root)
        || staged.starts_with(target_root)
        || source_root.starts_with(target_root)
        || target_root.starts_with(source_root)
        || !target_server.starts_with(target_root)
    {
        return Err(error(
            "unsafe_migration_path",
            "Migration paths overlap or cannot be safely isolated",
        ));
    }
    // These host directories contain the native loader and shared libraries.
    // Every mounted host directory is read-only except the verified staged
    // prefix. In particular no host data root or home is bound in wholesale.
    let mut cmd = Command::new(bwrap);
    cmd.args([
        "--unshare-user",
        "--unshare-pid",
        "--unshare-net",
        "--unshare-ipc",
        "--unshare-uts",
        "--die-with-parent",
        "--new-session",
        "--clearenv",
    ]);
    for path in ["/usr", "/bin", "/sbin", "/lib", "/lib64", "/etc"] {
        if Path::new(path).exists() {
            cmd.args(["--ro-bind", path, path]);
        }
    }
    cmd.args([
        "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--tmpfs", "/run",
    ]);
    cmd.arg("--tmpfs").arg(&home);
    cmd.arg("--ro-bind")
        .arg(source_root)
        .arg(source_root)
        .arg("--ro-bind")
        .arg(target_root)
        .arg(target_root)
        .arg("--bind")
        .arg(&staged)
        .arg(&live)
        .arg("--chdir")
        .arg(&live)
        .args([
            "--setenv",
            "PATH",
            "/usr/bin:/bin",
            "--setenv",
            "LANG",
            "C.UTF-8",
            "--setenv",
            "WINEDEBUG",
            "-all",
        ])
        .arg("--setenv")
        .arg("HOME")
        .arg(&home)
        .arg("--setenv")
        .arg("WINEPREFIX")
        .arg(&live)
        .arg("--setenv")
        .arg("WINELOADER")
        .arg(target_wine)
        .arg("--setenv")
        .arg("WINESERVER")
        .arg(target_server)
        .args(["--", "/bin/sh", "-c", SCRIPT, "cellar-migration"])
        .arg(target_wine)
        .arg(target_server)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    check()?;
    let mappings = external_links(&staged, &live, source_root, target_root)?;
    let mut child = cmd.spawn().map_err(|e| {
        error(
            "migration_sandbox_unavailable",
            format!("Cannot start bubblewrap: {e}"),
        )
    })?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let out = thread::spawn(move || drain(stdout));
    let err = thread::spawn(move || drain(stderr));
    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) => (),
            Err(e) => {
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                break Err(e.into());
            }
        }
        let interrupted = check().err().or_else(|| {
            (Instant::now() >= deadline)
                .then(|| error("migration_timeout", "Wine migration timed out"))
        });
        if let Some(e) = interrupted {
            // Kill only this sandbox's process group. Its private PID
            // namespace and die-with-parent reap descendants, not host Wine.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            break Err(e);
        }
        thread::sleep(Duration::from_millis(100));
    };
    let out = out.join().unwrap_or_default();
    let diagnostics = err.join().unwrap_or_default();
    let status = status?;
    if !status.success()
        || !out
            .lines()
            .any(|l| l.trim() == "WINE_CELLAR_MIGRATION_PASS")
    {
        let details = diagnostics
            .chars()
            .rev()
            .take(1500)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<String>();
        return Err(error(
            "migration_failed",
            format!("Isolated Wine update/32-bit/64-bit probe failed ({status}): {details}"),
        ));
    }
    check()?;
    // Staged Wine may update drive/folder links based on the private home.
    // Keep the user's original external mappings; never discard real data.
    restore_external_links(&staged, &mappings)?;
    check()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restores_mapping_links_without_overwriting_real_data() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("prefix");
        fs::create_dir_all(root.join("dosdevices")).unwrap();
        let live = Path::new("/home/user/data/prefix");
        let old = Path::new("/home/user/runners/old");
        let new = Path::new("/home/user/runners/new");
        symlink("/home/user/Documents", root.join("dosdevices/d:")).unwrap();
        symlink("../drive_c", root.join("dosdevices/c:")).unwrap();
        symlink(old.join("lib/dll"), root.join("old-dll")).unwrap();
        let links = external_links(&root, live, old, new).unwrap();
        assert_eq!(links.len(), 1);
        fs::remove_file(root.join("dosdevices/d:")).unwrap();
        symlink("/tmp/private", root.join("dosdevices/d:")).unwrap();
        restore_external_links(&root, &links).unwrap();
        assert_eq!(
            fs::read_link(root.join("dosdevices/d:")).unwrap(),
            Path::new("/home/user/Documents")
        );
        fs::remove_file(root.join("dosdevices/d:")).unwrap();
        fs::write(root.join("dosdevices/d:"), b"new data").unwrap();
        assert_eq!(
            restore_external_links(&root, &links).unwrap_err().code,
            "migration_link_conflict"
        );
        assert_eq!(fs::read(root.join("dosdevices/d:")).unwrap(), b"new data");
    }
}
