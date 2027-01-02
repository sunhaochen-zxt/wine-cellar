// SPDX-License-Identifier: GPL-3.0-only
//! Exercise the actual offline CLI with isolated HOME/XDG and temporary roots.
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

struct Fixture {
    _dir: tempfile::TempDir,
    home: PathBuf,
    data: PathBuf,
    config: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let data = dir.path().join("data");
        let config = dir.path().join("config");
        for p in [&home, &data, &config] {
            fs::create_dir(p).unwrap();
        }
        Self {
            _dir: dir,
            home,
            data,
            config,
        }
    }
    fn library(&self, name: &str) -> PathBuf {
        let p = self._dir.path().join(name);
        fs::create_dir(&p).unwrap();
        fs::write(p.join(".cellar-storage-root"), b"wine-cellar-storage-v1\n").unwrap();
        p
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"));
        c.env("HOME", &self.home)
            .env("XDG_DATA_HOME", &self.data)
            .env("XDG_CONFIG_HOME", &self.config);
        c.args(["--cli", "--json"]).args(args);
        c
    }
    fn run(&self, args: &[&str]) -> Output {
        self.cmd(args).output().unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let o = self.run(args);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn preview(&self, roots: &[&Path]) -> Value {
        let mut args = vec!["storage", "cleanup-preview"];
        args.extend(roots.iter().map(|p| p.to_str().unwrap()));
        self.ok(&args)
    }
    fn confirm(&self, plan: &Value, roots: &[&Path]) -> Output {
        let mut args = vec![
            "storage",
            "cleanup-confirm",
            plan["confirmation"].as_str().unwrap(),
        ];
        args.extend(roots.iter().map(|p| p.to_str().unwrap()));
        self.run(&args)
    }
}
fn component(root: &Path) {
    fs::create_dir(root.join("components")).unwrap();
    fs::write(root.join("components/runner"), b"downloaded fixture").unwrap();
}
#[test]
fn cleanup_requires_exact_preview_and_preserves_external_symlinks_and_other_files() {
    let f = Fixture::new();
    let first = f.library("first disk");
    let second = f.library("other disk");
    component(&first);
    component(&second);
    let external = f._dir.path().join("external");
    fs::create_dir(&external).unwrap();
    fs::write(external.join("keep.txt"), b"do not delete").unwrap();
    symlink(&external, second.join("components/mapped-drive")).unwrap();
    fs::write(
        second.join("personal.txt"),
        b"keep top-level unrelated data",
    )
    .unwrap();
    let plan = f.preview(&[&first, &second]);
    assert_eq!(plan["libraries"].as_array().unwrap().len(), 2);
    assert!(plan["blocked"].as_array().unwrap().is_empty(), "{plan}");
    assert!(first.join("components/runner").exists());
    let bad = f.run(&[
        "storage",
        "cleanup-confirm",
        "wrong",
        first.to_str().unwrap(),
        second.to_str().unwrap(),
    ]);
    assert!(!bad.status.success());
    assert!(first.join("components/runner").exists());
    let done = f.confirm(&plan, &[&first, &second]);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    assert!(!first.join("components").exists());
    assert!(!second.join("components").exists());
    assert_eq!(
        fs::read(external.join("keep.txt")).unwrap(),
        b"do not delete"
    );
    assert!(second.join("personal.txt").is_file());
    assert!(first.join(".cellar-storage-root").is_file());
}
#[test]
fn all_libraries_are_preflighted_and_active_daemon_prevents_every_deletion() {
    let f = Fixture::new();
    let first = f.library("a");
    let second = f.library("z");
    component(&first);
    component(&second);
    fs::create_dir(second.join(".ipc")).unwrap();
    fs::set_permissions(second.join(".ipc"), fs::Permissions::from_mode(0o700)).unwrap();
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(second.join(".ipc/daemon.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    let plan = f.preview(&[&first, &second]);
    let result = f.confirm(&plan, &[&first, &second]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("cleanup_busy"));
    assert!(first.join("components/runner").exists());
    assert!(second.join("components/runner").exists());
}
#[test]
fn refuses_unknown_root_top_level_symlink_and_stale_confirmation() {
    let f = Fixture::new();
    let root = f.library("library");
    let foreign = f._dir.path().join("foreign");
    fs::create_dir(&foreign).unwrap();
    fs::write(foreign.join("file"), b"keep").unwrap();
    symlink(&foreign, root.join("components")).unwrap();
    let plan = f.preview(&[&root, &foreign]);
    assert_eq!(plan["blocked"].as_array().unwrap().len(), 2);
    assert!(!f.confirm(&plan, &[&root, &foreign]).status.success());
    assert!(foreign.join("file").exists());
    fs::remove_file(root.join("components")).unwrap();
    component(&root);
    let plan = f.preview(&[&root]);
    fs::write(root.join("components/new"), b"new item").unwrap();
    assert!(!f.confirm(&plan, &[&root]).status.success());
    assert!(root.join("components/new").exists());
}
#[test]
fn own_pocketnt_lease_prevents_reset_and_embedded_backup_is_not_deleted() {
    let f = Fixture::new();
    let root = f.library("test");
    component(&root);
    let pnt = root.join("pocketnt/bottles/pnt-fixture");
    fs::create_dir_all(&pnt).unwrap();
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(pnt.join(".launch.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    let plan = f.preview(&[&root]);
    assert!(!f.confirm(&plan, &[&root]).status.success());
    assert!(root.join("components/runner").exists());
    drop(lock);
    // A real portable-backup magic header, even an incomplete archive, must
    // be moved out rather than silently destroyed during reset.
    let magic = b"WINECELLAR-BACKUP-V1\0";
    fs::write(root.join("components/export.cellar"), magic).unwrap();
    let plan = f.preview(&[&root]);
    assert!(!f.confirm(&plan, &[&root]).status.success());
    assert!(root.join("components/export.cellar").exists());
}
#[test]
fn alternate_roots_are_recorded_and_unmounted_libraries_are_reported() {
    let f = Fixture::new();
    let current = f.library("current");
    let alternate = f._dir.path().join("external library");
    f.ok(&[
        "--data-dir",
        current.to_str().unwrap(),
        "storage",
        "prepare",
        alternate.to_str().unwrap(),
    ]);
    component(&alternate);
    let plan = f.ok(&[
        "--data-dir",
        current.to_str().unwrap(),
        "storage",
        "cleanup-preview",
    ]);
    assert!(
        plan["libraries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["root"] == alternate.to_str().unwrap())
    );
    let renamed = f._dir.path().join("unmounted");
    fs::rename(&alternate, &renamed).unwrap();
    let p = f.ok(&[
        "--data-dir",
        current.to_str().unwrap(),
        "storage",
        "cleanup-preview",
    ]);
    assert!(
        p["unavailable"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == alternate.to_str().unwrap())
    );
}
#[test]
fn interactive_cancel_does_not_delete() {
    let f = Fixture::new();
    let root = f.library("test");
    component(&root);
    let mut p = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"))
        .env("HOME", &f.home)
        .env("XDG_DATA_HOME", &f.data)
        .env("XDG_CONFIG_HOME", &f.config)
        .args(["--cli", "storage", "cleanup", root.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(b"cancel\n").unwrap();
    assert!(p.wait().unwrap().success());
    assert!(root.join("components/runner").exists());
}

#[test]
fn stopped_wine_prefix_and_catalog_reset_only_after_lease_is_released() {
    let f = Fixture::new();
    let root = f.library("wine library");
    let bin = f._dir.path().join("runners");
    fs::create_dir(&bin).unwrap();
    for (name, body) in [
        ("wine", "#!/bin/sh\nexit 0\n"),
        (
            "wineserver",
            "#!/bin/sh\n[ \"$1\" = -w ] && exit 0\nexit 1\n",
        ),
    ] {
        let path = bin.join(name);
        fs::write(&path, body).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut p = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"))
        .args(["--data-dir", root.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(b"{\"api_version\":1,\"id\":1,\"method\":\"create_environment\",\"params\":{\"name\":\"Fixture\",\"template\":\"custom\"}}\n").unwrap();
    let out = p.wait_with_output().unwrap();
    assert!(out.status.success());
    let response: Value = serde_json::from_slice(&out.stdout).unwrap();
    let id = response["result"]["id"].as_str().unwrap();
    let prefix = root.join("environments").join(id).join("prefix");
    fs::create_dir_all(&prefix).unwrap();
    fs::write(prefix.join("system.reg"), b"fixture").unwrap();
    fs::write(prefix.join("user.reg"), b"fixture").unwrap();
    let lease = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(prefix.parent().unwrap().join(".session.lock"))
        .unwrap();
    lease.try_lock().unwrap();
    let plan = f.preview(&[&root]);
    assert!(!f.confirm(&plan, &[&root]).status.success());
    assert!(prefix.join("system.reg").exists());
    drop(lease);
    let plan = f.preview(&[&root]);
    let result = f
        .cmd(&[
            "storage",
            "cleanup-confirm",
            plan["confirmation"].as_str().unwrap(),
            root.to_str().unwrap(),
        ])
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!root.join("environments").exists());
    assert!(!root.join("environments.json").exists());
}
