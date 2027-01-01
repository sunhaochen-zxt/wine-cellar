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
   fail) exit 42;;
   flood) i=0; while [ "$i" -lt 300 ]; do printf '%4095s\n' "$i"; i=$((i+1)); done;;
  esac
  rm -f "$WINEPREFIX/stop";;
esac
"#,
    );
    executable(
        &bin.join("wineserver"),
        r#"#!/bin/sh
case "$1" in -w) if [ -e "$WINEPREFIX/foreign" ]; then sleep 10; fi; exit 0;; -k) : > "$WINEPREFIX/stop";; *) exit 12;; esac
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
fn exclusive_prefix_and_scoped_stop() {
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
    assert_eq!(
        c.start(&env1, &exe, &[])["error"]["code"],
        "environment_busy"
    );
    let mut second = Client::new(&data, &bin);
    assert_eq!(
        second.start(&env1, &exe, &[])["error"]["code"],
        "environment_busy"
    );
    c.ok("stop_session", json!({"session_id":id1,"mode":"graceful"}));
    let first = c.wait(&id1, &["exited", "failed"]);
    assert_eq!(first["state"], "exited", "{first}");
    assert_eq!(c.wait(&id2, &["running"])["state"], "running");
    c.ok("stop_session", json!({"session_id":id2,"mode":"force"}));
    let second = c.wait(&id2, &["exited", "failed"]);
    assert_eq!(second["state"], "exited", "{second}");
    assert_eq!(second["processes"], json!([]));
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
    assert_eq!(persisted["schema_version"], 3);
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
