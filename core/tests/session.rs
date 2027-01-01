// SPDX-License-Identifier: GPL-3.0-only
//! Actual stdio protocol and child-process supervisor using a controlled
//! fixture runner. This is not a real Wine execution test.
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
#[test]
fn launch_log_exit_and_reuse_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let exe = dir.path().join("Program with spaces.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::new(&data, &bin);
    let env = c.env("Office");
    let id = result_id(&c.start(&env, &exe, &["literal ; touch injected"]));
    let state = c.wait(&id, &["exited", "failed"]);
    assert_eq!(state["state"], "exited", "{state}");
    assert_eq!(state["exit_code"], 0);
    let logs = c.ok("session_logs", json!({"session_id":id}));
    let logs = logs["entries"].to_string();
    assert!(logs.contains("initialized"), "{logs}");
    assert!(logs.contains("literal ; touch injected"), "{logs}");
    assert!(logs.contains("stderr fixture"), "{logs}");
    assert!(!exe.parent().unwrap().join("injected").exists());
    assert!(
        data.join("environments")
            .join(&env)
            .join("prefix/system.reg")
            .is_file()
    );
    let id = result_id(&c.start(&env, &exe, &["fail"]));
    let state = c.wait(&id, &["exited", "failed"]);
    assert_eq!(state["exit_code"], 42);
    let logs = c.ok("session_logs", json!({"session_id":id}));
    assert!(!logs["entries"].to_string().contains("initialized"));
}
#[test]
fn multiple_launches_share_prefix_but_other_manager_and_mutations_are_excluded() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::new(&data, &bin);
    let env1 = c.env("One");
    let env2 = c.env("Two");
    let id1 = result_id(&c.start(&env1, &exe, &["hold"]));
    let id2 = result_id(&c.start(&env2, &exe, &["hold"]));
    c.wait(&id1, &["running"]);
    c.wait(&id2, &["running"]);
    // A second program can exit independently while the first is still running.
    let quick = result_id(&c.start(&env1, &exe, &["same prefix quick"]));
    let quick_state = c.wait(&quick, &["exited", "failed"]);
    assert_eq!(quick_state["state"], "exited");
    assert_eq!(quick_state["exit_code"], 0);
    let logs = c.ok("session_logs", json!({"session_id":quick}));
    assert!(logs.to_string().contains("same prefix quick"));
    assert!(!logs.to_string().contains("initialized"));
    assert_eq!(c.wait(&id1, &["running"])["state"], "running");
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env1,"name":"While running"}),
    );
    assert_eq!(
        wait_snapshot(&mut c, task["id"].as_str().unwrap())["error"]["code"],
        "environment_busy"
    );
    c.ok(
        "set_launch_settings",
        json!({"environment_id":env1,"settings":{},"sync":"server"}),
    );
    assert_eq!(
        c.start(&env1, &exe, &[])["error"]["code"],
        "environment_busy"
    );
    c.ok(
        "set_launch_settings",
        json!({"environment_id":env1,"settings":{},"sync":"runner_default"}),
    );
    let third = result_id(&c.start(&env1, &exe, &["hold"]));
    c.wait(&third, &["running"]);
    let mut second = Client::new(&data, &bin);
    assert_eq!(
        second.start(&env1, &exe, &[])["error"]["code"],
        "environment_busy"
    );
    c.ok("stop_session", json!({"session_id":id1,"mode":"graceful"}));
    let first = c.wait(&id1, &["exited", "failed"]);
    assert_eq!(first["state"], "exited", "{first}");
    let third_result = c.wait(&third, &["exited", "failed"]);
    assert_eq!(third_result["state"], "exited", "{third_result}");
    assert_eq!(c.wait(&id2, &["running"])["state"], "running");
    c.ok("stop_session", json!({"session_id":id2,"mode":"force"}));
    let second = c.wait(&id2, &["exited", "failed"]);
    assert_eq!(second["state"], "exited", "{second}");
    assert_eq!(second["processes"], json!([]));
}

#[test]
fn concurrent_first_launch_initializes_once_and_drains_detached_activity() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::new(&data, &bin);
    let env = c.env("Queued");
    let detached = result_id(&c.start(&env, &exe, &["detached"]));
    let quick = result_id(&c.start(&env, &exe, &["queued"]));
    let path = data.join("environments").join(&env);
    // Let the launcher return while its Wine server still has activity.
    let deadline = Instant::now() + Duration::from_secs(1);
    while !path.join("prefix/linger").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(path.join("prefix/linger").exists());
    assert!(path.join(".session-active").exists());
    let third = result_id(&c.start(&env, &exe, &["joined while draining"]));
    let third_state = c.wait(&third, &["exited", "failed"]);
    assert_eq!(third_state["state"], "exited", "{third_state}");
    let logs = c
        .ok("session_logs", json!({"session_id":third}))
        .to_string();
    assert!(logs.contains("joined while draining"));
    assert!(!logs.contains("initialized"));
    c.wait(&detached, &["exited", "failed"]);
    c.wait(&quick, &["exited", "failed"]);
    let first_logs = c
        .ok("session_logs", json!({"session_id":detached}))
        .to_string();
    let second_logs = c
        .ok("session_logs", json!({"session_id":quick}))
        .to_string();
    assert!(first_logs.contains("initialized") ^ second_logs.contains("initialized"));
    assert!(!path.join(".session-active").exists());
}
#[test]
fn validates_inputs_and_bounds_log_buffer() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::new(&data, &bin);
    let env = c.env("Test");
    assert_eq!(
        c.start("../bad", &exe, &[])["error"]["code"],
        "invalid_environment"
    );
    assert_eq!(
        c.start(&env, Path::new("not-absolute.exe"), &[])["error"]["code"],
        "invalid_executable"
    );
    let invalid = dir.path().join("Invalid.exe");
    fs::write(&invalid, "bad").unwrap();
    assert_eq!(
        c.start(&env, &invalid, &[])["error"]["code"],
        "invalid_executable"
    );
    let id = result_id(&c.start(&env, &exe, &["flood"]));
    c.wait(&id, &["exited", "failed"]);
    let logs = c.ok("session_logs", json!({"session_id":id}));
    assert!(logs["entries"].as_array().unwrap().len() <= 256);
    assert!(logs["dropped_before"].as_u64().unwrap() > 0);
    let last = logs["entries"].as_array().unwrap().last().unwrap()["sequence"]
        .as_u64()
        .unwrap();
    assert_eq!(
        c.ok("session_logs", json!({"session_id":id,"after":last}))["entries"],
        json!([])
    );
}

#[test]
fn auto_prefers_wayland_and_explicit_x11_is_available() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::with_display(
        &dir.path().join("data"),
        &bin,
        Some("wayland-0"),
        Some(":99"),
    );
    let env = c.env("Display test");
    let id = result_id(&c.start(&env, &exe, &[]));
    c.wait(&id, &["exited", "failed"]);
    let logs = c.ok("session_logs", json!({"session_id":id}));
    assert!(
        logs.to_string().contains("display=unset wayland=wayland-0"),
        "{logs}"
    );
    let id = result_id(&c.call(
        "start_session",
        json!({"environment_id":env,"runtime_id":"system-wine","executable":exe,"display":"x11"}),
    ));
    c.wait(&id, &["exited", "failed"]);
    let logs = c.ok("session_logs", json!({"session_id":id}));
    assert!(
        logs.to_string().contains("display=:99 wayland=unset"),
        "{logs}"
    );
}

#[test]
fn saved_application_migrates_v1_and_runs_without_deleting_exe() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    fs::create_dir(&data).unwrap();
    // A catalog produced by M1 before shortcuts were introduced.
    fs::write(data.join("environments.json"),
        r#"{"schema_version":1,"environments":[{"id":"env-legacy-1","name":"Legacy","template":"custom"}]}"#).unwrap();
    let exe = dir.path().join("Legacy.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::new(&data, &bin);
    assert_eq!(c.ok("list_environments", Value::Null)[0]["name"], "Legacy");
    let payload = json!({"name":"Shortcut","launch":{"environment_id":"env-legacy-1","runtime_id":"system-wine","executable":exe,"arguments":["literal arg"]}});
    let app = c.ok("register_application", payload.clone());
    let app_id = app["id"].as_str().unwrap();
    assert_eq!(
        c.call("register_application", payload)["error"]["code"],
        "duplicate_name"
    );
    let persisted: Value =
        serde_json::from_slice(&fs::read(data.join("environments.json")).unwrap()).unwrap();
    assert_eq!(persisted["schema_version"], 5);
    let mut reopened = Client::new(&data, &bin);
    assert_eq!(
        reopened.ok("list_applications", Value::Null)[0]["id"],
        app_id
    );
    let session = reopened.ok("launch_application", json!({"application_id":app_id}));
    let sid = session["id"].as_str().unwrap();
    assert_eq!(reopened.wait(sid, &["exited", "failed"])["exit_code"], 0);
    assert!(
        reopened
            .ok("session_logs", json!({"session_id":sid}))
            .to_string()
            .contains("literal arg")
    );
    assert_eq!(
        reopened.ok("remove_application", json!({"application_id":app_id})),
        true
    );
    assert_eq!(c.ok("list_applications", Value::Null), json!([]));
    assert!(exe.is_file());
}

#[test]
fn probe_is_scoped_to_running_session_and_host_metrics_have_identity() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::new(&dir.path().join("data"), &bin);
    let env = c.env("Telemetry");
    let id = result_id(&c.start(&env, &exe, &["hold"]));
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let state = c.wait(&id, &["running"]);
        if let Some(process) = state["processes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["role"] == "wine")
        {
            // The Linux /proc provider may report unavailable in restricted
            // hosts. A reported metric must belong to a captured identity.
            if process["cpu_millis"].is_number() || process["rss_bytes"].is_number() {
                assert!(process["start_ticks"].is_number());
            }
            break;
        }
        assert!(Instant::now() < deadline);
    }
    assert_eq!(
        c.call(
            "terminate_windows_process",
            json!({"session_id":id,"pid":0,"creation_time":"1"})
        )["error"]["code"],
        "invalid_process"
    );
    assert_eq!(
        c.call("windows_processes", json!({"session_id":"nonexistent"}))["error"]["code"],
        "session_not_found"
    );
    c.ok("stop_session", json!({"session_id":id,"mode":"graceful"}));
    c.wait(&id, &["exited", "failed"]);
    assert_eq!(
        c.call("windows_processes", json!({"session_id":id}))["error"]["code"],
        "session_not_running"
    );
}

#[test]
fn preexisting_unmanaged_prefix_is_not_stopped_or_adopted() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let root = dir.path().join("data");
    let mut c = Client::new(&root, &bin);
    let env = c.env("Orphan");
    let first = result_id(&c.start(&env, &exe, &[]));
    c.wait(&first, &["exited", "failed"]);
    let prefix = root.join("environments").join(&env).join("prefix");
    fs::write(prefix.join("foreign"), b"simulated foreign Wine server").unwrap();
    let next = result_id(&c.start(&env, &exe, &[]));
    let s = c.wait(&next, &["exited", "failed"]);
    assert_eq!(s["error"]["code"], "environment_busy");
    assert!(
        !prefix.join("stop").exists(),
        "Pre-existing session must not be stopped"
    );
}

fn wait_snapshot(c: &mut Client, id: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let tasks = c.ok("list_snapshot_tasks", Value::Null);
        let t = tasks
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == id)
            .unwrap();
        if ["succeeded", "failed", "cancelled"]
            .iter()
            .any(|s| t["status"] == *s)
        {
            return t.clone();
        }
        assert!(Instant::now() < deadline, "snapshot task timed out: {t}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn init_snapshot_fixture(
    c: &mut Client,
    root: &Path,
    exe: &Path,
    name: &str,
) -> (String, std::path::PathBuf) {
    let env = c.env(name);
    let sid = result_id(&c.start(&env, exe, &[]));
    assert_eq!(c.wait(&sid, &["exited", "failed"])["state"], "exited");
    std::thread::sleep(Duration::from_millis(20));
    let prefix = root.join("environments").join(&env).join("prefix");
    (env, prefix)
}
#[test]
fn snapshot_restore_preserves_links_modes_and_original_as_recovery() {
    use std::os::unix::fs::{MetadataExt, symlink};
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let root = dir.path().join("data");
    let exe = dir.path().join("App.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::new(&root, &bin);
    let (env, prefix) = init_snapshot_fixture(&mut c, &root, &exe, "Snapshot");
    fs::create_dir(prefix.join("drive_c")).unwrap();
    for arch in ["system32", "syswow64"] {
        fs::create_dir_all(prefix.join("drive_c/windows").join(arch)).unwrap();
    }
    let graphics = prefix.parent().unwrap().join(".dxvk");
    fs::create_dir(&graphics).unwrap();
    fs::write(
        graphics.join("state.json"),
        r#"{"serial":"before","active":null}"#,
    )
    .unwrap();
    let file = prefix.join("drive_c/save.txt");
    fs::write(&file, b"before").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    let attr_supported = match xattr::set(&file, "user.DOSATTRIB", b"before-attribute") {
        Ok(()) => true,
        Err(e) if e.raw_os_error() == Some(libc::EOPNOTSUPP) => false,
        Err(e) => panic!("set fixture xattr: {e}"),
    };
    fs::hard_link(&file, prefix.join("drive_c/hard.txt")).unwrap();
    let external = dir.path().join("outside.txt");
    fs::write(&external, b"outside original").unwrap();
    symlink(&external, prefix.join("drive_c/outside")).unwrap();
    symlink("save.txt", prefix.join("drive_c/local-link")).unwrap();
    let snapshot_task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Before change"}),
    );
    let created = wait_snapshot(&mut c, snapshot_task["id"].as_str().unwrap());
    assert_eq!(created["status"], "succeeded", "{created}");
    let snap = created["snapshot"]["id"].as_str().unwrap().to_owned();
    let snapshot_path = root
        .join("snapshots")
        .join(&env)
        .join(&snap)
        .join("data/prefix");
    assert_eq!(
        fs::read_link(snapshot_path.join("drive_c/outside")).unwrap(),
        external
    );
    assert_eq!(
        fs::read(snapshot_path.join("drive_c/save.txt")).unwrap(),
        b"before"
    );
    fs::write(&file, b"after").unwrap();
    fs::write(
        graphics.join("state.json"),
        r#"{"serial":"after","active":null}"#,
    )
    .unwrap();
    if attr_supported {
        xattr::set(&file, "user.DOSATTRIB", b"after-attribute").unwrap();
    }
    fs::write(&external, b"outside changed").unwrap();
    let old_inode = fs::metadata(prefix.parent().unwrap().join(".session.lock"))
        .unwrap()
        .ino();
    let restore = c.ok(
        "restore_snapshot",
        json!({"environment_id":env,"snapshot_id":snap}),
    );
    let recovered = wait_snapshot(&mut c, restore["id"].as_str().unwrap());
    assert_eq!(recovered["status"], "succeeded", "{recovered}");
    assert_eq!(fs::read(&file).unwrap(), b"before");
    assert_eq!(
        fs::read_to_string(graphics.join("state.json")).unwrap(),
        r#"{"serial":"before","active":null}"#
    );
    if attr_supported {
        assert_eq!(
            xattr::get(&file, "user.DOSATTRIB").unwrap().unwrap(),
            b"before-attribute"
        );
    }
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(
        fs::metadata(&file).unwrap().ino(),
        fs::metadata(prefix.join("drive_c/hard.txt")).unwrap().ino()
    );
    assert_eq!(
        fs::read_link(prefix.join("drive_c/local-link")).unwrap(),
        Path::new("save.txt")
    );
    assert_eq!(fs::read(&external).unwrap(), b"outside changed");
    let recovery_id = recovered["snapshot"]["id"].as_str().unwrap();
    let recovery_path = root
        .join("snapshots")
        .join(&env)
        .join(recovery_id)
        .join("data");
    assert_eq!(
        fs::read_to_string(recovery_path.join(".dxvk/state.json")).unwrap(),
        r#"{"serial":"after","active":null}"#
    );
    assert_eq!(
        fs::read(recovery_path.join("prefix/drive_c/save.txt")).unwrap(),
        b"after"
    );
    assert_eq!(
        old_inode,
        fs::metadata(prefix.parent().unwrap().join(".session.lock"))
            .unwrap()
            .ino()
    );
    assert_eq!(
        old_inode,
        fs::metadata(recovery_path.join(".session.lock"))
            .unwrap()
            .ino()
    );
    // Simulated crash after the directory exchange but before clearing the
    // pending marker: the recovery record remains readable and verifiable.
    fs::write(recovery_path.parent().unwrap().join(".pending"), b"").unwrap();
    let mut reopened = Client::new(&root, &bin);
    let list = reopened.ok("list_snapshots", json!({"environment_id":env}));
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == recovery_id && s["pending_recovery"] == true)
    );
    let task = reopened.ok(
        "restore_snapshot",
        json!({"environment_id":env,"snapshot_id":recovery_id}),
    );
    assert_eq!(
        wait_snapshot(&mut reopened, task["id"].as_str().unwrap())["status"],
        "succeeded"
    );
    assert_eq!(fs::read(&file).unwrap(), b"after");
    // Sessions still use the original lock inode and the restored prefix.
    let sid = result_id(&reopened.start(&env, &exe, &[]));
    assert_eq!(reopened.wait(&sid, &["exited", "failed"])["exit_code"], 0);
}
#[test]
fn snapshots_refuse_active_corrupt_and_external_prefixes() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let root = dir.path().join("data");
    let exe = dir.path().join("App.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::new(&root, &bin);
    let (env, prefix) = init_snapshot_fixture(&mut c, &root, &exe, "Safety");
    fs::write(prefix.join("save"), b"original").unwrap();
    let sid = result_id(&c.start(&env, &exe, &["hold"]));
    c.wait(&sid, &["running"]);
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Busy"}),
    );
    assert_eq!(
        wait_snapshot(&mut c, task["id"].as_str().unwrap())["error"]["code"],
        "environment_busy"
    );
    c.ok("stop_session", json!({"session_id":sid,"mode":"graceful"}));
    c.wait(&sid, &["exited", "failed"]);
    std::thread::sleep(Duration::from_millis(20));
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Valid"}),
    );
    let state = wait_snapshot(&mut c, task["id"].as_str().unwrap());
    assert_eq!(state["status"], "succeeded", "{state}");
    let snap = state["snapshot"]["id"].as_str().unwrap();
    fs::write(prefix.join("save"), b"valuable new data").unwrap();
    let data = root
        .join("snapshots")
        .join(&env)
        .join(snap)
        .join("data/prefix");
    let manifest = data
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("snapshot.json");
    let original_manifest = fs::read(&manifest).unwrap();
    let mut record: Value = serde_json::from_slice(&original_manifest).unwrap();
    record["managed_runtime_id"] = json!(format!("managed-{}", "a".repeat(64)));
    fs::write(&manifest, serde_json::to_vec(&record).unwrap()).unwrap();
    let task = c.ok(
        "restore_snapshot",
        json!({"environment_id":env,"snapshot_id":snap}),
    );
    assert_eq!(
        wait_snapshot(&mut c, task["id"].as_str().unwrap())["error"]["code"],
        "runner_mismatch"
    );
    record["managed_runtime_id"] = Value::Null;
    record["dxvk"] = json!({"key":{"id":"dxvk","version":"3.1","os":"linux","arch":"x86_64","abi":"windows-pe"},"artifact_sha256":"a".repeat(64)});
    fs::write(&manifest, serde_json::to_vec(&record).unwrap()).unwrap();
    let task = c.ok(
        "restore_snapshot",
        json!({"environment_id":env,"snapshot_id":snap}),
    );
    assert_eq!(
        wait_snapshot(&mut c, task["id"].as_str().unwrap())["error"]["code"],
        "graphics_mismatch"
    );
    fs::write(&manifest, original_manifest).unwrap();
    fs::write(data.join("save"), b"tampered").unwrap();
    fs::write(
        data.parent().unwrap().parent().unwrap().join(".pending"),
        b"",
    )
    .unwrap();
    let task = c.ok(
        "restore_snapshot",
        json!({"environment_id":env,"snapshot_id":snap}),
    );
    assert_eq!(
        wait_snapshot(&mut c, task["id"].as_str().unwrap())["error"]["code"],
        "snapshot_modified"
    );
    assert_eq!(fs::read(prefix.join("save")).unwrap(), b"valuable new data");
    assert_eq!(
        c.call(
            "restore_snapshot",
            json!({"environment_id":env,"snapshot_id":"../escape"})
        )["error"]["code"],
        "invalid_snapshot"
    );
    // A stale marker blocks a new snapshot without removing user data.
    fs::write(prefix.parent().unwrap().join(".session-active"), b"").unwrap();
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Interrupted"}),
    );
    assert_eq!(
        wait_snapshot(&mut c, task["id"].as_str().unwrap())["error"]["code"],
        "recovery_required"
    );
    fs::remove_file(prefix.parent().unwrap().join(".session-active")).unwrap();
    // An unmanaged existing wineserver cannot be stopped by a snapshot request.
    fs::write(prefix.join("foreign"), b"").unwrap();
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Foreign"}),
    );
    assert_eq!(
        wait_snapshot(&mut c, task["id"].as_str().unwrap())["error"]["code"],
        "environment_busy"
    );
    assert!(!prefix.join("stop").exists());
    assert_eq!(
        c.ok("list_snapshots", json!({"environment_id":env}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn snapshot_cancel_and_special_file_fail_without_publishing() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let root = dir.path().join("data");
    let exe = dir.path().join("App.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::new(&root, &bin);
    let (env, prefix) = init_snapshot_fixture(&mut c, &root, &exe, "Cancel");
    fs::write(prefix.join("snapshot_slow"), b"").unwrap();
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Cancel"}),
    );
    let id = task["id"].as_str().unwrap();
    c.ok("cancel_snapshot", json!({"task_id":id}));
    assert_eq!(wait_snapshot(&mut c, id)["status"], "cancelled");
    assert_eq!(
        c.ok("list_snapshots", json!({"environment_id":env})),
        json!([])
    );
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let path = CString::new(prefix.join("pipe").as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Special file"}),
    );
    assert_eq!(
        wait_snapshot(&mut c, task["id"].as_str().unwrap())["error"]["code"],
        "unsafe_snapshot"
    );
    assert_eq!(
        c.ok("list_snapshots", json!({"environment_id":env})),
        json!([])
    );
}
