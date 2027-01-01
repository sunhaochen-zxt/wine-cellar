// SPDX-License-Identifier: GPL-3.0-only
//! Portable archive roundtrip through the actual stdio IPC with fixture Wine.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    id: u64,
}
impl Client {
    fn new(root: &Path, bin: &Path) -> Self {
        Self::with_display(root, bin, None, None)
    }
    fn with_display(root: &Path, bin: &Path, wayland: Option<&str>, x11: Option<&str>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"));
        command
            .args(["--data-dir", root.to_str().unwrap()])
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if let Some(value) = wayland {
            command.env("WAYLAND_DISPLAY", value);
        }
        if let Some(value) = x11 {
            command.env("DISPLAY", value);
        }
        let mut child = command.spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            id: 0,
        }
    }
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        writeln!(
            self.input,
            "{}",
            json!({"api_version":1,"id":self.id,"method":method,"params":params})
        )
        .unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], self.id);
        value
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let response = self.call(method, params);
        assert_eq!(response["status"], "ok", "{response}");
        response["result"].clone()
    }
    fn env(&mut self, name: &str) -> String {
        self.ok(
            "create_environment",
            json!({"name":name,"template":"custom"}),
        )["id"]
            .as_str()
            .unwrap()
            .into()
    }
    fn start(&mut self, env: &str, exe: &Path, args: &[&str]) -> Value {
        self.call("start_session", json!({"environment_id":env,"runtime_id":"system-wine","executable":exe,"arguments":args,"wine_debug":"-all"}))
    }
    fn wait(&mut self, id: &str, states: &[&str]) -> Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let list = self.ok("list_sessions", Value::Null);
            let state = list
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == id)
                .unwrap()
                .clone();
            if states.iter().any(|s| state["state"] == *s) {
                return state;
            }
            assert!(Instant::now() < deadline, "Timed out: {state}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn executable(path: &Path, contents: &str) {
    fs::write(path, contents).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}
fn fixture(root: &Path) -> std::path::PathBuf {
    let bin = root.join("bin");
    fs::create_dir(&bin).unwrap();
    executable(
        &bin.join("wine"),
        r#"#!/bin/sh
case "${1:-}" in
 wineboot.exe)
  case "${2:-}" in
   --init) printf 'initialized\n'; : > "$WINEPREFIX/system.reg"; : > "$WINEPREFIX/user.reg";;
   --end-session) : > "$WINEPREFIX/stop";;
   *) exit 21;;
  esac;;
 *)
  shift
  printf 'argv=%s\n' "${1:-}"
  printf 'stderr fixture\n' >&2
  printf 'display=%s wayland=%s\n' "${DISPLAY:-unset}" "${WAYLAND_DISPLAY:-unset}"
  case "${1:-}" in
   hold) i=0; while [ "$i" -lt 70 ] && [ ! -e "$WINEPREFIX/stop" ]; do i=$((i+1)); sleep 0.1; done;;
   detached) : > "$WINEPREFIX/linger"; (sleep 2; rm -f "$WINEPREFIX/linger") </dev/null >/dev/null 2>&1 & ;;
   fail) exit 42;;
   flood) i=0; while [ "$i" -lt 300 ]; do printf '%4095s\n' "$i"; i=$((i+1)); done;;
  esac
  ;;
esac
"#,
    );
    executable(
        &bin.join("wineserver"),
        r#"#!/bin/sh
case "$1" in -w) if [ -e "$WINEPREFIX/foreign" ]; then sleep 10; fi; if [ -e "$WINEPREFIX/snapshot_slow" ]; then sleep 0.3; fi; while [ -e "$WINEPREFIX/linger" ] && [ ! -e "$WINEPREFIX/stop" ]; do sleep 0.05; done; rm -f "$WINEPREFIX/stop"; exit 0;; -k) : > "$WINEPREFIX/stop";; *) exit 12;; esac
"#,
    );
    bin
}
fn result_id(response: &Value) -> String {
    assert_eq!(response["status"], "ok", "{response}");
    response["result"]["id"].as_str().unwrap().into()
}
fn wait_backup(client: &mut Client, task: &Value) -> Value {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let tasks = client.ok("list_backup_tasks", Value::Null);
        let state = tasks
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == task["id"])
            .unwrap();
        if ["succeeded", "failed", "cancelled"]
            .iter()
            .any(|s| state["status"] == *s)
        {
            return state.clone();
        }
        assert!(Instant::now() < deadline, "backup timed out: {state}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
#[test]
fn portable_roundtrip_rebases_shortcuts_and_preserves_mapping_text() {
    use std::os::unix::fs::MetadataExt;
    let tmp = tempfile::tempdir().unwrap();
    let bin = fixture(tmp.path());
    let root = tmp.path().join("data");
    let mut c = Client::new(&root, &bin);
    let env = c.env("Original");
    let bootstrap = tmp.path().join("bootstrap.exe");
    fs::write(&bootstrap, b"MZ").unwrap();
    let session = result_id(&c.start(&env, &bootstrap, &[]));
    assert_eq!(c.wait(&session, &["exited", "failed"])["state"], "exited");
    // Group may still hold its lease while draining; wait for existing marker.
    let parent = root.join("environments").join(&env);
    let prefix = parent.join("prefix");
    let deadline = Instant::now() + Duration::from_secs(10);
    while parent.join(".session-active").exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(30));
    }
    fs::create_dir(prefix.join("drive_c")).unwrap();
    let exe = prefix.join("drive_c/program.exe");
    fs::write(&exe, b"MZ portable contents").unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o751)).unwrap();
    xattr::set(&exe, "user.cellar-test", b"attribute").unwrap();
    fs::hard_link(&exe, prefix.join("copy.exe")).unwrap();
    let external = tmp.path().join("outside");
    fs::create_dir(&external).unwrap();
    fs::write(external.join("secret"), b"external-not-included").unwrap();
    std::os::unix::fs::symlink(&external, prefix.join("external-map")).unwrap();
    std::os::unix::fs::symlink(&exe, prefix.join("absolute-internal")).unwrap();
    c.ok("set_launch_settings",json!({"environment_id":env,"sync":"runner_default","settings":{"working_directory":prefix.join("drive_c"),"environment":{"CELLAR_TEST":"portable"}}}));
    c.ok("register_application",json!({"name":"Program","launch":{"environment_id":env,"runtime_id":"system-wine","executable":exe,"launch_settings":{"working_directory":prefix.join("drive_c")},"arguments":["literal test"]}}));
    c.ok("register_application",json!({"name":"Host EXE","launch":{"environment_id":env,"runtime_id":"system-wine","executable":bootstrap}}));
    let backup = tmp.path().join("backup.cellar");
    let exported = c.ok("export_backup", json!({"environment_id":env,"path":backup}));
    let exported = wait_backup(&mut c, &exported);
    assert_eq!(exported["status"], "succeeded", "{exported}");
    let original = fs::read(&backup).unwrap();
    assert!(
        !original
            .windows(b"external-not-included".len())
            .any(|w| w == b"external-not-included")
    );
    let task = c.ok("export_backup", json!({"environment_id":env,"path":backup}));
    assert_ne!(wait_backup(&mut c, &task)["status"], "succeeded");
    assert_eq!(fs::read(&backup).unwrap(), original);
    // Import into a separate data root to exercise portability rather than
    // a same-directory restore.
    let other_root = tmp.path().join("other-data");
    let mut other = Client::new(&other_root, &bin);
    let imported = other.ok("import_backup", json!({"path":backup,"name":"Restored"}));
    let imported = wait_backup(&mut other, &imported);
    assert_eq!(imported["status"], "succeeded", "{imported}");
    let new = imported["environment_id"].as_str().unwrap();
    assert_ne!(new, &env);
    let new_prefix = other_root.join("environments").join(new).join("prefix");
    let restored = new_prefix.join("drive_c/program.exe");
    assert_eq!(fs::read(&restored).unwrap(), b"MZ portable contents");
    assert_eq!(fs::metadata(&restored).unwrap().mode() & 0o777, 0o751);
    assert_eq!(
        xattr::get(&restored, "user.cellar-test").unwrap(),
        Some(b"attribute".to_vec())
    );
    assert_eq!(
        fs::metadata(&restored).unwrap().ino(),
        fs::metadata(new_prefix.join("copy.exe")).unwrap().ino()
    );
    assert_eq!(
        fs::read_link(new_prefix.join("external-map")).unwrap(),
        external
    );
    assert_eq!(
        fs::read_link(new_prefix.join("absolute-internal")).unwrap(),
        restored
    );
    assert_eq!(
        fs::read(external.join("secret")).unwrap(),
        b"external-not-included"
    );
    let applications = other.ok("list_applications", Value::Null);
    assert_eq!(applications.as_array().unwrap().len(), 1);
    assert_eq!(applications[0]["launch"]["executable"], json!(restored));
    assert_eq!(
        applications[0]["launch"]["launch_settings"]["working_directory"],
        json!(new_prefix.join("drive_c"))
    );
    let environments = other.ok("list_environments", Value::Null);
    assert_eq!(
        environments[0]["launch_settings"]["working_directory"],
        json!(new_prefix.join("drive_c"))
    );
    assert_eq!(
        environments[0]["launch_settings"]["environment"]["CELLAR_TEST"],
        "portable"
    );
    let duplicate = other.ok("import_backup", json!({"path":backup,"name":"Restored"}));
    assert_eq!(
        wait_backup(&mut other, &duplicate)["error"]["code"],
        "duplicate_name"
    );
    assert_eq!(
        other
            .ok("list_environments", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Corrupt a file payload and ensure no catalog entry gets published.
    let mut damaged = original.clone();
    let at = damaged
        .windows(b"MZ portable contents".len())
        .position(|w| w == b"MZ portable contents")
        .unwrap();
    damaged[at] ^= 1;
    let corrupt = tmp.path().join("damaged.cellar");
    fs::write(&corrupt, damaged).unwrap();
    let corrupt = other.ok("import_backup", json!({"path":corrupt,"name":"Damaged"}));
    assert_eq!(
        wait_backup(&mut other, &corrupt)["error"]["code"],
        "backup_checksum_mismatch"
    );
    // A forged traversal entry is rejected before any extraction outside stage.
    let magic = b"WINECELLAR-BACKUP-V1\0".len();
    let header_len = u32::from_le_bytes(original[magic..magic + 4].try_into().unwrap()) as usize;
    let ptr = magic + 4 + header_len;
    let len = u32::from_le_bytes(original[ptr..ptr + 4].try_into().unwrap()) as usize;
    let mut entry: Value = serde_json::from_slice(&original[ptr + 4..ptr + 4 + len]).unwrap();
    entry["path"] = json!(b"../escape".to_vec());
    let entry = serde_json::to_vec(&entry).unwrap();
    let mut malicious = original[..ptr].to_vec();
    malicious.extend_from_slice(&(entry.len() as u32).to_le_bytes());
    malicious.extend_from_slice(&entry);
    malicious.extend_from_slice(&original[ptr + 4 + len..]);
    let bad = tmp.path().join("bad.cellar");
    fs::write(&bad, malicious).unwrap();
    let bad = other.ok("import_backup", json!({"path":bad,"name":"Traversal"}));
    assert_eq!(
        wait_backup(&mut other, &bad)["error"]["code"],
        "invalid_backup"
    );
    assert!(!other_root.join("escape").exists());
    assert_eq!(
        other
            .ok("list_environments", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
