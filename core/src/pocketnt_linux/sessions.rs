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
    os::unix::fs::OpenOptionsExt,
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
        let lease = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(dir.join(".launch.lock"))?;
        if lease.try_lock().is_err() {
            return Err(error(
                "already_running",
                "Another manager owns this PocketNT Bottle",
            ));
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
