// SPDX-License-Identifier: GPL-3.0-only
//! Native process lifecycle and argv construction, not Wine/wineserver logic.
use super::{
    bottles::BottleLocation,
    fs::{directory, error, mkdir, regular},
};
use crate::{domain::Result, engines::pocketnt::LaunchMode};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
            process::CommandExt,
        },
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::Mutex,
};

struct Running {
    child: Child,
    _lease: File,
}
#[derive(Default)]
struct State {
    running: HashMap<String, Running>,
    exited: HashMap<String, Option<i32>>,
}
#[derive(Default)]
pub(super) struct Sessions {
    state: Mutex<State>,
}
pub(super) struct LauncherStatus {
    pub running: bool,
    pub exit_code: Option<i32>,
}

fn plan(
    runner: &Path,
    bottle: &BottleLocation,
    mode: LaunchMode,
    exe: Option<&str>,
    args: &[String],
) -> Result<Command> {
    let root = bottle.rootfs();
    if fs::symlink_metadata(&root).is_ok() && !directory(&root) {
        return Err(error("unsafe_path", "Invalid Windows root directory"));
    }
    let mut c = Command::new(runner.join(match mode {
        LaunchMode::Desktop => "pocketnt-desktop",
        LaunchMode::Console => "pocketnt",
    }));
    c.arg("--root").arg(&root);
    match mode {
        LaunchMode::Console => {
            if !bottle.initialized() {
                return Err(error(
                    "not_initialized",
                    "Open the desktop and complete upstream Windows setup first",
                ));
            }
            let ex = exe.ok_or_else(|| error("invalid_program", "Enter a console EXE"))?;
            if ex.is_empty() || ex.starts_with('-') || ex.contains('\0') {
                return Err(error("invalid_program", "Invalid program name"));
            }
            c.arg(ex).args(args);
        }
        LaunchMode::Desktop => {
            if !args.is_empty() {
                return Err(error(
                    "invalid_arguments",
                    "Desktop launcher does not accept program arguments",
                ));
            }
            if let Some(ex) = exe {
                let ex = Path::new(ex);
                if !ex.is_absolute() || !regular(ex) {
                    return Err(error(
                        "invalid_program",
                        "Select an absolute local EXE path",
                    ));
                }
                c.arg(ex.canonicalize()?);
            }
        }
    }
    Ok(c)
}

// The manager and the child share an exclusive launch lease. Keeping an
// inherited descriptor in the child protects against a manager crash even
// before its exit has been reaped. PocketNT descendants can also inherit it.
fn launch_lease(dir: &Path) -> Result<File> {
    let lease = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .mode(0o600)
        .open(dir.join(".launch.lock"))?;
    let m = lease.metadata()?;
    if !m.is_file() || m.uid() != unsafe { libc::geteuid() } || m.nlink() != 1 {
        return Err(error("unsafe_path", "Invalid PocketNT launch lease"));
    }
    if lease.try_lock().is_err() {
        return Err(error(
            "already_running",
            "Another session owns this PocketNT Bottle",
        ));
    }
    Ok(lease)
}

// Legacy versions did not inherit the lease into the child. A surviving
// direct launcher can therefore outlive its manager. Check its exact --root
// argv (no broad process matching or process termination).
fn verify_lease(dir: &Path, lease: &File) -> Result<()> {
    let m = fs::symlink_metadata(dir.join(".launch.lock"))?;
    let fm = lease.metadata()?;
    if !m.is_file() || (m.dev(), m.ino()) != (fm.dev(), fm.ino()) {
        return Err(error("unsafe_path", "PocketNT launch lease changed"));
    }
    Ok(())
}
fn ensure_no_live_root(bottle: &BottleLocation) -> Result<()> {
    let root = bottle.rootfs();
    let expected = root.canonicalize().unwrap_or(root.clone());
    for entry in fs::read_dir("/proc")? {
        let entry = entry?;
        let name = entry.file_name();
        if !name.as_bytes().iter().all(u8::is_ascii_digit) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.uid() != unsafe { libc::geteuid() } {
            continue;
        }
        let recognizable = fs::read(path.join("comm")).is_ok_and(|n| n.starts_with(b"pocketnt"));
        let unreadable = || {
            error(
                "already_running",
                "Could not verify whether an existing PocketNT process uses this Bottle",
            )
        };
        let file = match File::open(path.join("cmdline")) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) if recognizable => return Err(unreadable()),
            Err(_) => continue,
        };
        let mut args = Vec::new();
        if file.take(1024 * 1024).read_to_end(&mut args).is_err() {
            if recognizable {
                return Err(unreadable());
            }
            continue;
        }
        let mut previous = false;
        for arg in args.split(|b| *b == 0) {
            let value = if previous {
                Some(arg)
            } else {
                arg.strip_prefix(b"--root=")
            };
            previous = arg == b"--root";
            if let Some(value) = value
                && !value.is_empty()
            {
                let candidate = Path::new(std::ffi::OsStr::from_bytes(value));
                let candidate = if candidate.is_absolute() {
                    candidate.to_path_buf()
                } else {
                    path.join("cwd").join(candidate)
                };
                if candidate == root
                    || candidate == expected
                    || candidate.canonicalize().is_ok_and(|p| p == expected)
                {
                    return Err(error(
                        "already_running",
                        "A process is still using this PocketNT Windows root; close it before deleting",
                    ));
                }
            }
        }
        if recognizable && args.len() >= 1024 * 1024 {
            return Err(unreadable());
        }
    }
    Ok(())
}

impl Sessions {
    fn reap(s: &mut State) {
        let mut done = Vec::new();
        for (id, r) in &mut s.running {
            if let Ok(Some(x)) = r.child.try_wait() {
                done.push((id.clone(), x.code()));
            }
        }
        for (id, code) in done {
            s.running.remove(&id);
            s.exited.insert(id, code);
        }
    }
    pub fn active(&self) -> bool {
        self.state.lock().is_ok_and(|mut s| {
            Self::reap(&mut s);
            !s.running.is_empty()
        })
    }
    pub fn statuses(&self, ids: &[&str]) -> Result<HashMap<String, LauncherStatus>> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| error("internal", "PocketNT session lock unavailable"))?;
        Self::reap(&mut s);
        Ok(ids
            .iter()
            .map(|id| {
                (
                    id.to_string(),
                    LauncherStatus {
                        running: s.running.contains_key(*id),
                        exit_code: s.exited.get(*id).copied().flatten(),
                    },
                )
            })
            .collect())
    }
    pub fn start(
        &self,
        runner: &Path,
        bottle: &BottleLocation,
        mode: LaunchMode,
        exe: Option<&str>,
        args: &[String],
    ) -> Result<()> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| error("internal", "PocketNT session lock unavailable"))?;
        Self::reap(&mut s);
        let id = &bottle.bottle.id;
        if s.running.contains_key(id) {
            return Err(error(
                "already_running",
                "Close the existing PocketNT window/session first",
            ));
        }
        let mut c = plan(runner, bottle, mode, exe, args)?;
        let dir = &bottle.directory;
        // An independent core cannot launch another managed desktop/console while
        // this manager owns the same Bottle. This is not a sandbox or a guard
        // against manually started upstream processes.
        bottle.verify_identity()?;
        let lease = launch_lease(dir)?;
        bottle.verify_identity()?;
        verify_lease(dir, &lease)?;
        // Clear CLOEXEC only in the child between fork and exec, not in the
        // manager (which could otherwise leak this lock into an unrelated
        // concurrent process). The upstream process may also keep it after
        // the manager disappears.
        let fd = lease.as_raw_fd();
        unsafe {
            c.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let out = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(dir.join("launch.log"))?;
        let state = dir.join("state");
        mkdir(&state)?;
        c.current_dir(dir)
            .env("XDG_STATE_HOME", &state)
            .env_remove("POCKETNT_APP_TEST")
            .env_remove("POCKETNT_ROOT")
            .stdin(Stdio::null())
            .stdout(Stdio::from(out.try_clone()?))
            .stderr(Stdio::from(out));
        let child = c.spawn()?;
        s.exited.remove(id);
        s.running.insert(
            id.clone(),
            Running {
                child,
                _lease: lease,
            },
        );
        Ok(())
    }
    pub fn delete_idle(
        &self,
        bottle: &BottleLocation,
        delete: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| error("internal", "PocketNT session lock unavailable"))?;
        Self::reap(&mut s);
        if s.running.contains_key(&bottle.bottle.id) {
            return Err(error(
                "already_running",
                "Close the existing PocketNT window/session first",
            ));
        }
        // Match the same lease used by an independent manager. Hold it
        // across publication and removal of the detached Bottle directory.
        bottle.verify_identity()?;
        let _lease = launch_lease(&bottle.directory)?;
        bottle.verify_identity()?;
        verify_lease(&bottle.directory, &_lease)?;
        ensure_no_live_root(bottle)?;
        delete()?;
        s.exited.remove(&bottle.bottle.id);
        Ok(())
    }
    pub fn logs(&self, bottle: &BottleLocation) -> Result<String> {
        let mut out = String::new();
        for n in ["launch.log", "state/pocketnt/kernel.log"] {
            let path = bottle.directory.join(n);
            if !regular(&path) {
                continue;
            }
            let mut f = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)?;
            let length = f.metadata()?.len();
            f.seek(SeekFrom::Start(length.saturating_sub(48 * 1024)))?;
            let mut b = Vec::new();
            f.take(48 * 1024).read_to_end(&mut b)?;
            out.push_str(&format!("--- {n} ---\n{}\n", String::from_utf8_lossy(&b)));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::{EngineKind, pocketnt::PocketBottle};
    use std::{os::unix::fs::PermissionsExt, thread, time::Duration};
    fn bottle(dir: &Path) -> BottleLocation {
        BottleLocation {
            bottle: PocketBottle {
                id: "pnt-fixture".into(),
                name: "Fixture".into(),
                engine: EngineKind::PocketNt,
            },
            directory: dir.to_path_buf(),
            identity: {
                let m = fs::symlink_metadata(dir).unwrap();
                (m.dev(), m.ino())
            },
        }
    }
    #[test]
    fn console_requires_root_and_keeps_literal_args() {
        let d = tempfile::tempdir().unwrap();
        let b = bottle(d.path());
        assert_eq!(
            plan(d.path(), &b, LaunchMode::Console, Some("cmd.exe"), &[])
                .unwrap_err()
                .code,
            "not_initialized"
        );
        let sys = b.rootfs().join("Windows/System32");
        fs::create_dir_all(&sys).unwrap();
        fs::write(sys.join("ntdll.dll"), b"fixture").unwrap();
        let args = vec![
            "two words".into(),
            "".into(),
            "$(not shell)".into(),
            "测试".into(),
        ];
        let c = plan(d.path(), &b, LaunchMode::Console, Some("test.exe"), &args).unwrap();
        let actual = c
            .get_args()
            .map(|a| a.to_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            [
                "--root",
                b.rootfs().to_str().unwrap(),
                "test.exe",
                "two words",
                "",
                "$(not shell)",
                "测试"
            ]
        );
        assert_eq!(
            plan(d.path(), &b, LaunchMode::Console, Some("--help"), &[])
                .unwrap_err()
                .code,
            "invalid_program"
        );
        assert_eq!(
            plan(d.path(), &b, LaunchMode::Desktop, None, &args)
                .unwrap_err()
                .code,
            "invalid_arguments"
        );
    }
    #[test]
    fn inherited_lease_outlives_manager() {
        let d = tempfile::tempdir().unwrap();
        let runner = d.path().join("runner");
        fs::create_dir(&runner).unwrap();
        let exe = runner.join("pocketnt-desktop");
        fs::write(&exe, b"#!/bin/sh\nsleep 0.3\n").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        let folder = d.path().join("bottle");
        fs::create_dir(&folder).unwrap();
        let b = bottle(&folder);
        let first = Sessions::default();
        first
            .start(&runner, &b, LaunchMode::Desktop, None, &[])
            .unwrap();
        // Emulate manager termination: its Child handle and lease are lost.
        // The process itself must still retain the lock.
        drop(first);
        assert_eq!(launch_lease(&folder).unwrap_err().code, "already_running");
        let mut released = false;
        for _ in 0..100 {
            if launch_lease(&folder).is_ok() {
                released = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(released);
    }

    #[test]
    fn launch_lease_is_independent_and_released_after_exit() {
        let d = tempfile::tempdir().unwrap();
        let runner = d.path().join("runner");
        fs::create_dir(&runner).unwrap();
        let exe = runner.join("pocketnt-desktop");
        fs::write(&exe, b"#!/bin/sh\necho running\nsleep 0.25\nexit 7\n").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        let folder = d.path().join("bottle");
        fs::create_dir(&folder).unwrap();
        let b = bottle(&folder);
        let first = Sessions::default();
        let second = Sessions::default();
        first
            .start(&runner, &b, LaunchMode::Desktop, None, &[])
            .unwrap();
        assert_eq!(
            second
                .start(&runner, &b, LaunchMode::Desktop, None, &[])
                .unwrap_err()
                .code,
            "already_running"
        );
        for _ in 0..50 {
            if !first.active() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!first.active());
        assert_eq!(
            first.statuses(&[&b.bottle.id]).unwrap()[&b.bottle.id].exit_code,
            Some(7)
        );
        assert!(first.logs(&b).unwrap().contains("running"));
        second
            .start(&runner, &b, LaunchMode::Desktop, None, &[])
            .unwrap();
        for _ in 0..50 {
            if !second.active() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!second.active());
    }
}
