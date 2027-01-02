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
        Self::with_path(
            root,
            &format!("{}:/usr/bin:/bin", bin.display()),
            wayland,
            x11,
        )
    }
    fn with_path(root: &Path, path: &str, wayland: Option<&str>, x11: Option<&str>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"));
        command
            .args(["--data-dir", root.to_str().unwrap()])
            .env("PATH", path)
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
   crash_hold) : > "$WINEPREFIX/foreign"; i=0; while [ "$i" -lt 150 ] && [ ! -e "$WINEPREFIX/manual-close" ]; do i=$((i+1)); sleep 0.1; done; rm -f "$WINEPREFIX/foreign";;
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
fn durable_history_and_recovery_after_supervisor_sigkill() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let root = dir.path().join("data");
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut manager = Client::new(&root, &bin);
    let env = manager.env("Recoverable");
    let prefix = root.join("environments").join(&env).join("prefix");
    let marker = prefix.parent().unwrap().join(".session-active");

    let completed = result_id(&manager.start(&env, &exe, &["finished normally"]));
    assert_eq!(
        manager.wait(&completed, &["exited", "failed"])["exit_code"],
        0
    );
    let interrupted = result_id(&manager.start(&env, &exe, &["crash_hold"]));
    manager.wait(&interrupted, &["running"]);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !prefix.join("foreign").exists()
        || !manager.ok("session_logs", json!({"session_id":interrupted}))["entries"]
            .to_string()
            .contains("crash_hold")
    {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(marker.is_file());

    // A second core is not a crash; it cannot adopt the first core's handles.
    let mut other = Client::new(&root, &bin);
    let visible = other.ok("list_sessions", Value::Null);
    assert!(
        !visible
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == interrupted)
    );
    assert_eq!(
        other.ok("prefix_diagnostics", json!({"environment_id":env}))["status"],
        "leased"
    );
    assert_eq!(
        other.call("verify_prefix_recovery", json!({"environment_id":env}))["error"]["code"],
        "environment_busy"
    );
    // Real process crash: the original manager is SIGKILLed, its pipes close,
    // and the kernel releases its manager-owned locks. Fixture app survives.
    drop(manager);
    let records = other.ok("list_sessions", Value::Null);
    let historical = records.as_array().unwrap();
    let exited = historical.iter().find(|s| s["id"] == completed).unwrap();
    assert_eq!(exited["state"], "exited");
    assert_eq!(exited["exit_code"], 0);
    assert!(
        other.ok("session_logs", json!({"session_id":completed}))["entries"]
            .to_string()
            .contains("finished normally")
    );
    let lost = historical.iter().find(|s| s["id"] == interrupted).unwrap();
    assert_eq!(lost["state"], "interrupted");
    assert!(lost["exit_code"].is_null());
    assert_eq!(lost["processes"], json!([]));
    assert!(
        other.ok("session_logs", json!({"session_id":interrupted}))["entries"]
            .to_string()
            .contains("crash_hold")
    );
    assert_eq!(
        other.call(
            "stop_session",
            json!({"session_id":interrupted,"mode":"force"})
        )["status"],
        "error"
    );
    let diagnostic = other.ok("prefix_diagnostics", json!({"environment_id":env}));
    assert_eq!(diagnostic["status"], "recovery_required");
    assert_eq!(diagnostic["recorded_runtime_id"], "system-wine");
    assert_eq!(diagnostic["can_verify_recovery"], true);

    // Verification only runs a bounded -w; no -k or end-session is sent.
    assert_eq!(
        other.call("verify_prefix_recovery", json!({"environment_id":env}))["error"]["code"],
        "environment_busy"
    );
    assert!(prefix.join("foreign").exists());
    assert!(marker.exists());
    assert!(!prefix.join("stop").exists());
    fs::write(prefix.join("manual-close"), b"").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while prefix.join("foreign").exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        other.ok("verify_prefix_recovery", json!({"environment_id":env}))["status"],
        "untracked"
    );
    assert!(!marker.exists());
    assert!(!prefix.join("stop").exists());
    let again = result_id(&other.start(&env, &exe, &["after recovery"]));
    assert_ne!(again, interrupted);
    assert_eq!(other.wait(&again, &["exited", "failed"])["exit_code"], 0);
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
fn active_prefix_has_one_display_context_but_idle_switch_and_other_bottles_work() {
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
    let one = c.env("Wayland active");
    let other = c.env("Independent X11");
    let active = result_id(&c.start(&one, &exe, &["hold"]));
    c.wait(&active, &["running"]);
    let same = result_id(&c.call("start_session", json!({"environment_id":one,"runtime_id":"system-wine","executable":exe,"display":"wayland"})));
    assert_eq!(c.wait(&same, &["exited", "failed"])["exit_code"], 0);
    let conflicting = c.call(
        "start_session",
        json!({"environment_id":one,"runtime_id":"system-wine","executable":exe,"display":"x11"}),
    );
    assert_eq!(conflicting["error"]["code"], "display_in_use");
    let separate = result_id(&c.call(
        "start_session",
        json!({"environment_id":other,"runtime_id":"system-wine","executable":exe,"display":"x11"}),
    ));
    assert_eq!(c.wait(&separate, &["exited", "failed"])["exit_code"], 0);
    assert_eq!(c.wait(&active, &["running"])["state"], "running");
    c.ok(
        "stop_session",
        json!({"session_id":active,"mode":"graceful"}),
    );
    c.wait(&active, &["exited", "failed"]);
    let switched = result_id(&c.call(
        "start_session",
        json!({"environment_id":one,"runtime_id":"system-wine","executable":exe,"display":"x11"}),
    ));
    assert_eq!(c.wait(&switched, &["exited", "failed"])["exit_code"], 0);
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
    assert_eq!(
        persisted["schema_version"],
        wine_cellar_core::domain::SCHEMA_VERSION
    );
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
    // Schema-v1 manifests written before the additional DXVK-NVAPI field
    // must remain readable/restorable without that optional field.
    assert_eq!(created["snapshot"]["schema_version"], 1);
    assert!(created["snapshot"].get("nvapi").is_none());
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

#[test]
fn optional_game_wrappers_preserve_literal_arguments_and_per_app_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    executable(
        &bin.join("gamemoderun"),
        r#"#!/bin/sh
printf 'gamemode-prefix=%s\n' "${GAMEMODERUNEXEC-unset}"
printf 'gamemode-command=%s\n' "$1"
exec "$@"
"#,
    );
    executable(
        &bin.join("mangohud"),
        r#"#!/bin/sh
printf 'mangohud-value=%s\n' "$MANGOHUD"
printf 'mangohud-command=%s\n' "$1"
exec "$@"
"#,
    );
    let exe = dir.path().join("Game with spaces.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut client = Client::new(&dir.path().join("data"), &bin);
    let host = client.ok("hello", Value::Null);
    for feature in ["mangohud", "gamemode"] {
        assert!(
            host["capabilities"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| { c["feature"] == feature && c["available"] == true })
        );
    }
    let env = client.env("Wrapper test");
    client.ok("set_launch_settings", json!({
        "environment_id":env,
        "settings":{"mangohud":true,"gamemode":true,"environment":{"GAMEMODERUNEXEC":"touch injected"}},
        "sync":"runner_default"
    }));
    let first = result_id(&client.start(&env, &exe, &["hold"]));
    client.wait(&first, &["running"]);
    let saved = client.ok(
        "register_application",
        json!({
            "name":"No wrapper shortcut",
            "launch":{
                "environment_id":env,"runtime_id":"system-wine",
                "executable":exe,"arguments":["literal ; touch injected"],
                "launch_settings":{"mangohud":false,"gamemode":false}
            }
        }),
    );
    let second = client.ok("launch_application", json!({"application_id":saved["id"]}));
    let second_id = second["id"].as_str().unwrap();
    let state = client.wait(second_id, &["exited", "failed"]);
    assert_eq!(state["state"], "exited");
    let logs = client.ok("session_logs", json!({"session_id":second_id}));
    let logs = logs["entries"].to_string();
    assert!(logs.contains("literal ; touch injected"), "{logs}");
    assert!(!logs.contains("gamemode-command="), "{logs}");
    assert!(!logs.contains("mangohud-command="), "{logs}");
    let native = client.ok(
        "launch_tool",
        json!({
            "environment_id":env,"runtime_id":"system-wine","tool":{"kind":"winecfg"}
        }),
    );
    let native_id = native["id"].as_str().unwrap();
    assert_eq!(
        client.wait(native_id, &["exited", "failed"])["exit_code"],
        0
    );
    let native_logs =
        client.ok("session_logs", json!({"session_id":native_id}))["entries"].to_string();
    assert!(!native_logs.contains("gamemode-command="), "{native_logs}");
    assert!(!native_logs.contains("mangohud-command="), "{native_logs}");
    let first_logs = client.ok("session_logs", json!({"session_id":first}));
    let first_logs = first_logs["entries"].to_string();
    assert!(first_logs.contains("gamemode-prefix=unset"), "{first_logs}");
    assert!(first_logs.contains("mangohud-value=1"), "{first_logs}");
    assert!(first_logs.contains("initialized"), "{first_logs}");
    assert_eq!(
        first_logs.matches("gamemode-command=").count(),
        1,
        "{first_logs}"
    );
    assert_eq!(
        first_logs.matches("mangohud-command=").count(),
        1,
        "{first_logs}"
    );
    client.ok("stop_session", json!({"session_id":first,"mode":"force"}));
    assert_eq!(
        client.wait(&first, &["exited", "failed"])["state"],
        "exited"
    );
    assert!(!dir.path().join("injected").exists());
}

#[test]
fn edit_metadata_preserves_identity_prefix_and_future_launch_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let script = fs::read_to_string(bin.join("wine")).unwrap();
    executable(
        &bin.join("wine"),
        &script.replace(
            "printf 'argv=%s\\n' \"${1:-}\"",
            "printf 'arg=<%s>\\n' \"$@\"; printf 'debug=%s\\n' \"$WINEDEBUG\"",
        ),
    );

    let data = dir.path().join("data");
    let one = dir.path().join("Old.exe");
    let two = dir.path().join("New.exe");
    fs::write(&one, b"MZ fixture").unwrap();
    fs::write(&two, b"MZ fixture").unwrap();
    let mut c = Client::with_display(&data, &bin, Some("wayland-0"), Some(":99"));
    let env = c.env("Original");
    let other = c.env("Other");
    let other_prefix = data.join("environments").join(&other).join("prefix");
    fs::create_dir_all(&other_prefix).unwrap();
    let binding = format!("managed-{}", "a".repeat(64));
    wine_cellar_core::runner_binding::bind(&other_prefix, &binding).unwrap();
    let file = other_prefix.parent().unwrap().join(".runner-binding.json");
    let bound_before = fs::read(&file).unwrap();

    let app = c.ok(
        "register_application",
        json!({"name":"Old shortcut","launch":{
            "environment_id":env,"runtime_id":"system-wine","executable":one,
            "arguments":["old"],"launch_settings":{"mangohud":false}
        }}),
    );
    let id = app["id"].as_str().unwrap();
    c.ok(
        "register_application",
        json!({"name":"Duplicate","launch":{
            "environment_id":env,"runtime_id":"system-wine","executable":one
        }}),
    );
    let first = result_id(&c.start(&env, &one, &[]));
    c.wait(&first, &["exited", "failed"]);
    let prefix = data.join("environments").join(&env).join("prefix");
    fs::write(prefix.join("existing-user-file"), b"keep me").unwrap();
    assert_eq!(
        c.call(
            "rename_environment",
            json!({"environment_id":env,"name":"  OTHER  "})
        )["error"]["code"],
        "duplicate_name"
    );
    let renamed = c.ok(
        "rename_environment",
        json!({"environment_id":env,"name":"  Renamed  "}),
    );
    assert_eq!(renamed["id"], env);
    assert_eq!(renamed["name"], "Renamed");
    assert_ne!(other, env);
    let renamed_other = c.ok(
        "rename_environment",
        json!({"environment_id":other, "name":"Renamed managed"}),
    );
    assert_eq!(renamed_other["managed_runtime_id"], binding);
    assert_eq!(fs::read(&file).unwrap(), bound_before);

    let mut edit = json!({"name":"Duplicate","executable":two,"arguments":["literal arg", "", "quoted ; $HOME", "line\nbreak"],"display":"x11","wine_debug":"+seh"});
    assert_eq!(
        c.call(
            "update_application",
            json!({"application_id":id,"edit":edit})
        )["error"]["code"],
        "duplicate_name"
    );
    edit["name"] = json!("New shortcut");
    let mut bad = edit.clone();
    bad["executable"] = json!("/missing.exe");
    assert_eq!(
        c.call(
            "update_application",
            json!({"application_id":id,"edit":bad})
        )["error"]["code"],
        "invalid_executable"
    );
    let mut forbidden = edit.clone();
    forbidden["runtime_id"] = json!("another");
    assert!(
        c.call(
            "update_application",
            json!({"application_id":id,"edit":forbidden})
        )["error"]
            .is_object()
    );
    let updated = c.ok(
        "update_application",
        json!({"application_id":id,"edit":edit}),
    );
    assert_eq!(updated["id"], app["id"]);
    assert_eq!(updated["launch"]["runtime_id"], app["launch"]["runtime_id"]);
    assert_eq!(
        updated["launch"]["environment_id"],
        app["launch"]["environment_id"]
    );
    assert_eq!(
        updated["launch"]["launch_settings"],
        app["launch"]["launch_settings"]
    );
    assert_eq!(updated["launch"]["arguments"], edit["arguments"]);
    assert_eq!(updated["launch"]["display"], "x11");
    assert_eq!(updated["launch"]["wine_debug"], "+seh");
    assert_eq!(
        fs::read(prefix.join("existing-user-file")).unwrap(),
        b"keep me"
    );
    assert!(one.is_file() && two.is_file());
    assert_eq!(
        c.ok("list_snapshots", json!({"environment_id":env})),
        json!([])
    );
    let mut reopened = Client::with_display(&data, &bin, Some("wayland-0"), Some(":99"));
    let saved = reopened.ok("list_applications", Value::Null);
    assert!(saved.as_array().unwrap().contains(&updated));
    let sid = result_id(
        &json!({"status":"ok","result":reopened.ok("launch_application",json!({"application_id":id}))}),
    );
    assert_eq!(reopened.wait(&sid, &["exited", "failed"])["exit_code"], 0);
    let logs = reopened
        .ok("session_logs", json!({"session_id":sid}))
        .to_string();
    assert!(
        logs.contains("literal arg")
            && logs.contains("arg=<>")
            && logs.contains("quoted ; $HOME")
            && logs.contains("line\\nbreak")
            && logs.contains("debug=+seh")
            && logs.contains("display=:99"),
        "{logs}"
    );
}

#[test]
fn metadata_edits_respect_exclusive_component_and_deletion_gate() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::new(&data, &bin);
    let env = c.env("Original");
    let app = c.ok(
        "register_application",
        json!({"name":"Original","launch":{
            "environment_id":env,"runtime_id":"system-wine","executable":exe
        }}),
    );
    let id = app["id"].as_str().unwrap();
    let gate = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(data.join(".component-usage.lock"))
        .unwrap();
    gate.try_lock().unwrap();
    let edits = [
        (
            "rename_environment",
            json!({"environment_id":env,"name":"Edited"}),
        ),
        (
            "set_launch_settings",
            json!({"environment_id":env,"settings":{},"sync":"runner_default"}),
        ),
        (
            "update_application_settings",
            json!({"application_id":id,"settings":{}}),
        ),
        (
            "update_application",
            json!({"application_id":id,"edit":{"name":"Edited","executable":exe,
            "arguments":[],"display":"auto","wine_debug":null}}),
        ),
    ];
    for (method, params) in &edits {
        assert_eq!(
            c.call(method, params.clone())["error"]["code"],
            "component_busy"
        );
    }
    drop(gate);
    for (method, params) in edits {
        c.ok(method, params);
    }
    assert_eq!(c.ok("list_environments", Value::Null)[0]["name"], "Edited");
    assert_eq!(c.ok("list_applications", Value::Null)[0]["name"], "Edited");
}

#[test]
fn advanced_launcher_hooks_gamescope_literal_args_caps_and_failure() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let wine = bin.join("wine");
    let script = fs::read_to_string(&wine).unwrap().replace(
        "printf 'argv=%s\\n' \"${1:-}\"",
        "printf 'argv=%s\\n' \"${1:-}\"; printf 'dxvk-rate=%s\\n' \"${DXVK_CONFIG-unset}\"",
    );
    executable(&wine, &script);
    let scope = bin.join("gamescope");
    executable(
        &scope,
        r#"#!/bin/sh
printf 'gamescope-host=%s/%s\n' "$DISPLAY" "$WAYLAND_DISPLAY"
printf 'gamescope-rate=%s/%s\n' "$1" "$2"
[ "$1" = -r ] && shift 2
[ "$1" = -- ] || exit 9
shift
export DISPLAY=:77
exec "$@"
"#,
    );
    let wrapper = dir.path().join("my wrapper");
    executable(
        &wrapper,
        r#"#!/bin/sh
printf 'wrapper=%s\n' "$1"
shift
exec "$@"
"#,
    );
    let pre = dir.path().join("pre hook");
    let post = dir.path().join("post hook");
    executable(
        &pre,
        r#"#!/bin/sh
printf 'pre=%s prefix=%s wineprefix=%s\n' "$1" "$CELLAR_PREFIX" "${WINEPREFIX-unset}"
[ "$1" != fail ]
"#,
    );
    executable(
        &post,
        r#"#!/bin/sh
printf 'post=%s\n' "$1"
[ "$1" != fail ]
"#,
    );
    let exe = dir.path().join("Game.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let mut c = Client::with_display(
        &dir.path().join("data"),
        &bin,
        Some("wayland-host"),
        Some(":5"),
    );
    let env = c.env("Advanced");
    let mk = |p: &Path, arg: &str| json!({"kind":"command","executable":p,"arguments":[arg]});
    let settings = json!({
        "gamescope":true,"gamescope_fps":75,"dxvk_frame_rate":60,"environment":{"DXVK_CONFIG":"dxgi.hideAmdGpu = True; dxgi.maxFrameRate = 12","DXVK_FRAME_RATE":"12"},
        "wrapper":mk(&wrapper,"wrapper literal ; touch INJECTED"),
        "pre_launch":mk(&pre,"prep ; literal"),"post_launch":mk(&post,"cleanup")
    });
    c.ok(
        "set_launch_settings",
        json!({"environment_id":env,"settings":settings,"sync":"runner_default"}),
    );
    let first = result_id(&c.start(&env, &exe, &["literal ; touch INJECTED"]));
    assert_eq!(c.wait(&first, &["exited", "failed"])["exit_code"], 0);
    let logs = c.ok("session_logs", json!({"session_id":first}))["entries"].to_string();
    for expected in [
        "pre=prep ; literal",
        "wineprefix=unset",
        "wrapper=wrapper literal ; touch INJECTED",
        "gamescope-host=:5/wayland-host",
        "gamescope-rate=-r/75",
        "argv=literal ; touch INJECTED",
        "display=:77 wayland=unset",
        "dxvk-rate=dxgi.maxFrameRate = 60;d3d9.maxFrameRate = 60;dxvk.maxFrameRate = 60",
        "dxgi.hideAmdGpu = True",
        "post=cleanup",
    ] {
        assert!(logs.contains(expected), "{expected}: {logs}");
    }
    assert!(logs.find("pre=prep").unwrap() < logs.find("argv=literal").unwrap());
    assert!(logs.find("argv=literal").unwrap() < logs.find("post=cleanup").unwrap());
    assert!(!dir.path().join("INJECTED").exists());
    assert!(!logs.contains("maxFrameRate = 12"), "{logs}");
    // Explicit per-program off overrides all inherited host commands and caps.
    let req = |settings: Value, arg: &str| json!({"environment_id":env,"runtime_id":"system-wine","executable":exe,"arguments":[arg],"launch_settings":settings});
    let disabled = json!({"gamescope":false,"dxvk_frame_rate":0,"wrapper":{"kind":"disabled"},"pre_launch":{"kind":"disabled"},"post_launch":{"kind":"disabled"}});
    let second = c.ok("start_session", req(disabled, "clean"));
    let id = second["id"].as_str().unwrap();
    assert_eq!(c.wait(id, &["exited", "failed"])["exit_code"], 0);
    let logs = c.ok("session_logs", json!({"session_id":id}))["entries"].to_string();
    assert!(
        logs.contains(
            "dxvk-rate=dxgi.maxFrameRate = -1;d3d9.maxFrameRate = -1;dxvk.maxFrameRate = -1"
        ) && !logs.contains("pre=prep")
            && !logs.contains("gamescope-rate")
            && !logs.contains("post=cleanup"),
        "{logs}"
    );
    let failure = c.ok(
        "start_session",
        req(json!({"pre_launch":mk(&pre,"fail")}), "never-executed"),
    );
    let id = failure["id"].as_str().unwrap();
    assert_eq!(
        c.wait(id, &["exited", "failed"])["error"]["code"],
        "host_hook_failed"
    );
    let logs = c.ok("session_logs", json!({"session_id":id}))["entries"].to_string();
    assert!(
        !logs.contains("argv=never-executed") && !logs.contains("post=cleanup"),
        "{logs}"
    );
    let failure = c.ok(
        "start_session",
        req(json!({"post_launch":mk(&post,"fail")}), "run"),
    );
    assert_eq!(
        c.wait(failure["id"].as_str().unwrap(), &["exited", "failed"])["error"]["code"],
        "host_hook_failed"
    );
    // Native tools intentionally ignore trusted host command defaults.
    let native = c.ok(
        "launch_tool",
        json!({"environment_id":env,"runtime_id":"system-wine","tool":{"kind":"winecfg"}}),
    );
    let id = native["id"].as_str().unwrap();
    c.wait(id, &["exited", "failed"]);
    let logs = c.ok("session_logs", json!({"session_id":id}))["entries"].to_string();
    assert!(
        !logs.contains("pre=prep")
            && !logs.contains("gamescope-rate")
            && !logs.contains("post=cleanup"),
        "{logs}"
    );
    assert_eq!(
        c.call(
            "start_session",
            req(
                json!({"wrapper":{"kind":"command","executable":"relative","arguments":[]}}),
                "bad"
            )
        )["error"]["code"],
        "invalid_launch_settings"
    );
}

#[test]
fn per_application_graphics_bypass_keeps_shared_prefix_payload_and_next_program_native() {
    use sha2::{Digest, Sha256};
    use wine_cellar_core::components::{DXVK_DLLS, NVAPI_32_DLLS, NVAPI_64_DLLS, VKD3D_DLLS};
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let wine = bin.join("wine");
    let script=fs::read_to_string(&wine).unwrap()
        .replace("printf 'initialized\\n';","mkdir -p \"$WINEPREFIX/drive_c/windows/system32\" \"$WINEPREFIX/drive_c/windows/syswow64\"; printf 'initialized\\n';")
        .replace("printf 'argv=%s\\n' \"${1:-}\"","printf 'argv=%s\\n' \"${1:-}\"; printf 'dlls=%s nvapi=%s\\n' \"${WINEDLLOVERRIDES-unset}\" \"${DXVK_ENABLE_NVAPI-unset}\"");
    executable(&wine, &script);
    let data = dir.path().join("data");
    let mut c = Client::new(&data, &bin);
    let env = c.env("Graphics bypass");
    let mut install = |kind: &str, version: &str, dir32: &str, n64: &[&str], n32: &[&str]| {
        let archive = dir.path().join(format!("{kind}.tar"));
        let mut tar = tar::Builder::new(fs::File::create(&archive).unwrap());
        for (arch, machine, names) in [("x64", 0x8664u16, n64), (dir32, 0x14cu16, n32)] {
            for name in names {
                let mut pe = vec![0u8; 128];
                pe[..2].copy_from_slice(b"MZ");
                pe[60..64].copy_from_slice(&64u32.to_le_bytes());
                pe[64..68].copy_from_slice(b"PE\0\0");
                pe[68..70].copy_from_slice(&machine.to_le_bytes());
                let mut header = tar::Header::new_gnu();
                header.set_mode(0o644);
                header.set_size(pe.len() as u64);
                tar.append_data(
                    &mut header,
                    format!("{arch}/{name}"),
                    std::io::Cursor::new(pe),
                )
                .unwrap();
            }
        }
        tar.finish().unwrap();
        drop(tar);
        let bytes = fs::read(&archive).unwrap();
        let key = json!({"id":format!("{kind}-fixture"),"version":version,"os":"linux","arch":"x86_64","abi":"windows-pe"});
        c.ok("register_component",json!({"schema_version":1,"key":key,"name":kind,"kind":kind,"provider":"Test","license":"GPL-3.0-only","source_url":"https://example.com/source","dependencies":[],"conflicts":[],"capabilities":[],"artifact":{"url":"https://example.com/component.tar","sha256":format!("{:x}",Sha256::digest(&bytes)),"size_bytes":bytes.len(),"format":"tar"}}));
        let task = c.ok(
            "install_component",
            json!({"key":key,"local_archive":archive}),
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let all = c.ok("list_install_tasks", Value::Null);
            let state = all
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == task["id"])
                .unwrap();
            if state["status"] == "succeeded" {
                break;
            }
            assert_ne!(state["status"], "failed", "{state}");
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(20));
        }
        key
    };
    let dx = install("dxvk", "2.7.1", "x32", &DXVK_DLLS, &DXVK_DLLS);
    let vk = install("vkd3d", "3.2", "x86", &VKD3D_DLLS, &VKD3D_DLLS);
    let nv = install("nvapi", "0.9.3", "x32", &NVAPI_64_DLLS, &NVAPI_32_DLLS);
    c.ok(
        "select_graphics_stack",
        json!({"environment_id":env,"dxvk_key":dx,"vkd3d_key":vk,"nvapi_key":nv}),
    );
    let exe = dir.path().join("Game.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let first = result_id(&c.start(&env, &exe, &["hold"]));
    c.wait(&first, &["running"]);
    let prefix = data.join("environments").join(&env).join("prefix");
    let dxfile = prefix.join("drive_c/windows/system32/d3d11.dll");
    let before = fs::read(&dxfile).unwrap();
    let disabled=c.ok("start_session",json!({"environment_id":env,"runtime_id":"system-wine","executable":exe,"arguments":["bypass"],"launch_settings":{"disable_dxvk":true}}));
    let id = disabled["id"].as_str().unwrap();
    assert_eq!(c.wait(id, &["exited", "failed"])["exit_code"], 0);
    let logs = c.ok("session_logs", json!({"session_id":id}))["entries"].to_string();
    assert!(
        logs.contains(
            "d3d8,d3d9,d3d10core,d3d11,dxgi=b;d3d12,d3d12core=b;nvapi,nvapi64,nvofapi64= nvapi=0"
        ),
        "{logs}"
    );
    assert_eq!(fs::read(&dxfile).unwrap(), before);
    let first_logs = c.ok("session_logs", json!({"session_id":first}))["entries"].to_string();
    assert!(
        first_logs.contains(
            "d3d8,d3d9,d3d10core,d3d11,dxgi=n;d3d12,d3d12core=n;nvapi,nvapi64,nvofapi64=n nvapi=1"
        ),
        "{first_logs}"
    );
    let next = result_id(&c.start(&env, &exe, &["native"]));
    assert_eq!(c.wait(&next, &["exited", "failed"])["exit_code"], 0);
    let logs = c.ok("session_logs", json!({"session_id":next}))["entries"].to_string();
    assert!(
        logs.contains(
            "d3d8,d3d9,d3d10core,d3d11,dxgi=n;d3d12,d3d12core=n;nvapi,nvapi64,nvofapi64=n nvapi=1"
        ),
        "{logs}"
    );
    assert_eq!(fs::read(&dxfile).unwrap(), before);
    c.ok("stop_session", json!({"session_id":first,"mode":"force"}));
    c.wait(&first, &["exited", "failed"]);
}

#[test]
fn configuration_import_does_not_activate_external_host_commands() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let mut c = Client::new(&dir.path().join("data"), &bin);
    let env = c.env("Export");
    let command = json!({"kind":"command","executable":"/bin/true","arguments":[]});
    c.ok("set_launch_settings",json!({"environment_id":env,"settings":{"wrapper":command,"pre_launch":command,"post_launch":command},"sync":"runner_default"}));
    let path = dir.path().join("portable.json");
    let wait = |c: &mut Client, task: &Value| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let all = c.ok("list_backup_tasks", Value::Null);
            let state = all
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == task["id"])
                .unwrap();
            if state["status"] == "succeeded" {
                return state.clone();
            }
            assert_ne!(state["status"], "failed", "{state}");
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let exported = c.ok("export_config", json!({"environment_id":env,"path":path}));
    wait(&mut c, &exported);
    let mut contents: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for key in ["wrapper", "pre_launch", "post_launch"] {
        assert_eq!(contents["launch_settings"][key], Value::Null);
        contents["launch_settings"][key] = command.clone();
    }
    fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
    let task = c.ok("import_config", json!({"path":path,"name":"Imported"}));
    let result = wait(&mut c, &task);
    let settings = &result["environment"]["launch_settings"];
    assert_eq!(settings["wrapper"], Value::Null);
    assert_eq!(settings["pre_launch"], Value::Null);
    assert_eq!(settings["post_launch"], Value::Null);
}

#[test]
fn incremental_snapshot_reuses_only_immutable_unchanged_files_and_survives_base_deletion() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let root = dir.path().join("data");
    let exe = dir.path().join("App.exe");
    fs::write(&exe, b"MZ").unwrap();
    let mut c = Client::new(&root, &bin);
    let (env, prefix) = init_snapshot_fixture(&mut c, &root, &exe, "Incremental");
    let big = prefix.join("unchanged.dat");
    let bytes = vec![0x53; 1024 * 1024];
    fs::write(&big, &bytes).unwrap();
    fs::set_permissions(&big, fs::Permissions::from_mode(0o640)).unwrap();
    xattr::set(&big, "user.fixture", b"preserved").unwrap();
    let changed = prefix.join("changed.dat");
    fs::write(&changed, b"before").unwrap();
    let linked = prefix.join("linked-a");
    fs::write(&linked, b"linked").unwrap();
    fs::hard_link(&linked, prefix.join("linked-b")).unwrap();
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Base"}),
    );
    let base = wait_snapshot(&mut c, task["id"].as_str().unwrap());
    assert_eq!(base["status"], "succeeded", "{base}");
    let bid = base["snapshot"]["id"].as_str().unwrap();
    let base_prefix = root
        .join("snapshots")
        .join(&env)
        .join(bid)
        .join("data/prefix");
    // Cancellation while the explicit incremental operation waits for the
    // prefix to be stopped must not publish or modify either tree.
    fs::write(prefix.join("snapshot_slow"), b"fixture").unwrap();
    let cancel_task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Cancel incremental","incremental_base":bid}),
    );
    c.ok("cancel_snapshot", json!({"task_id":cancel_task["id"]}));
    let cancelled = wait_snapshot(&mut c, cancel_task["id"].as_str().unwrap());
    assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
    assert_eq!(
        c.ok("list_snapshots", json!({"environment_id":env}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(fs::read(base_prefix.join("unchanged.dat")).unwrap(), bytes);
    assert_eq!(fs::read(&big).unwrap(), bytes);
    fs::remove_file(prefix.join("snapshot_slow")).unwrap();
    // Same-length change preserving mtime verifies content comparison, not just stat.
    let previous = fs::metadata(&changed).unwrap();
    fs::write(&changed, b"after!").unwrap();
    fs::File::open(&changed)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(previous.modified().unwrap()))
        .unwrap();
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Incremental","incremental_base":bid}),
    );
    let incremental = wait_snapshot(&mut c, task["id"].as_str().unwrap());
    assert_eq!(incremental["status"], "succeeded", "{incremental}");
    assert!(incremental["deduplicated_bytes"].as_u64().unwrap() >= bytes.len() as u64);
    let iid = incremental["snapshot"]["id"].as_str().unwrap();
    let inc_prefix = root
        .join("snapshots")
        .join(&env)
        .join(iid)
        .join("data/prefix");
    let bm = fs::metadata(base_prefix.join("unchanged.dat")).unwrap();
    let im = fs::metadata(inc_prefix.join("unchanged.dat")).unwrap();
    assert_eq!((bm.dev(), bm.ino()), (im.dev(), im.ino()));
    assert!(bm.blocks() > 0 && bm.nlink() >= 2); // independent paths reuse allocated inode/data
    assert_ne!(im.ino(), fs::metadata(&big).unwrap().ino());
    assert_ne!(
        fs::metadata(base_prefix.join("changed.dat")).unwrap().ino(),
        fs::metadata(inc_prefix.join("changed.dat")).unwrap().ino()
    );
    assert_eq!(fs::read(inc_prefix.join("changed.dat")).unwrap(), b"after!");
    assert_eq!(
        fs::metadata(inc_prefix.join("linked-a")).unwrap().ino(),
        fs::metadata(inc_prefix.join("linked-b")).unwrap().ino()
    );
    assert_ne!(
        fs::metadata(base_prefix.join("linked-a")).unwrap().ino(),
        fs::metadata(inc_prefix.join("linked-a")).unwrap().ino()
    );
    assert_eq!(
        xattr::get(inc_prefix.join("unchanged.dat"), "user.fixture")
            .unwrap()
            .unwrap(),
        b"preserved"
    );
    fs::write(&big, b"live mutation").unwrap();
    assert_eq!(fs::read(inc_prefix.join("unchanged.dat")).unwrap(), bytes);
    // Corrupt a non-shared base file. It must not be an incremental source.
    fs::write(base_prefix.join("changed.dat"), b"corrupt").unwrap();
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Reject damaged base","incremental_base":bid}),
    );
    let rejected = wait_snapshot(&mut c, task["id"].as_str().unwrap());
    assert_eq!(rejected["error"]["code"], "snapshot_modified", "{rejected}");
    // Deleting base unlinks only its reference. Descendant restores normally.
    c.ok(
        "delete_snapshot",
        json!({"environment_id":env,"snapshot_id":bid}),
    );
    assert!(!base_prefix.exists());
    assert_eq!(fs::read(inc_prefix.join("unchanged.dat")).unwrap(), bytes);
    let task = c.ok(
        "restore_snapshot",
        json!({"environment_id":env,"snapshot_id":iid}),
    );
    let restored = wait_snapshot(&mut c, task["id"].as_str().unwrap());
    assert_eq!(restored["status"], "succeeded", "{restored}");
    assert_eq!(fs::read(&big).unwrap(), bytes);
    assert_ne!(
        fs::metadata(&big).unwrap().ino(),
        fs::metadata(inc_prefix.join("unchanged.dat"))
            .unwrap()
            .ino()
    );
    fs::write(&big, b"new live mutation").unwrap();
    assert_eq!(fs::read(inc_prefix.join("unchanged.dat")).unwrap(), bytes);
}

#[test]
fn strict_reflink_snapshot_is_truthful_on_current_filesystem_and_normal_copy_works() {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let probe = dir.path().join("probe");
    fs::write(&probe, b"probe").unwrap();
    let source = fs::File::open(&probe).unwrap();
    let dest = fs::File::create(dir.path().join("probe-clone")).unwrap();
    let supports = unsafe { libc::ioctl(dest.as_raw_fd(), libc::FICLONE, source.as_raw_fd()) } == 0;
    let bin = fixture(dir.path());
    let root = dir.path().join("data");
    let exe = dir.path().join("App.exe");
    fs::write(&exe, b"MZ").unwrap();
    let mut c = Client::new(&root, &bin);
    let (env, prefix) = init_snapshot_fixture(&mut c, &root, &exe, "COW");
    let file = prefix.join("data.txt");
    fs::write(&file, b"original data").unwrap();
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Require COW","require_reflink":true}),
    );
    let done = wait_snapshot(&mut c, task["id"].as_str().unwrap());
    if supports {
        assert_eq!(done["status"], "succeeded", "{done}");
        let snap = root
            .join("snapshots")
            .join(&env)
            .join(done["snapshot"]["id"].as_str().unwrap())
            .join("data/prefix/data.txt");
        assert_ne!(
            fs::metadata(&file).unwrap().ino(),
            fs::metadata(&snap).unwrap().ino()
        );
        fs::write(&file, b"updated").unwrap();
        assert_eq!(fs::read(&snap).unwrap(), b"original data");
    } else {
        assert_eq!(done["error"]["code"], "reflink_unavailable", "{done}");
        assert_eq!(
            c.ok("list_snapshots", json!({"environment_id":env})),
            json!([])
        );
        assert_eq!(fs::read(&file).unwrap(), b"original data");
    }
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":env,"name":"Best effort"}),
    );
    let done = wait_snapshot(&mut c, task["id"].as_str().unwrap());
    assert_eq!(done["status"], "succeeded", "{done}");
}

#[test]
fn discovery_does_not_offer_unpaired_system_wine_or_hide_complete_pair() {
    let dir = tempfile::tempdir().unwrap();
    let broken = dir.path().join("broken");
    fs::create_dir(&broken).unwrap();
    executable(&broken.join("wine"), "#!/bin/sh\nexit 99\n");
    executable(&broken.join("wine64"), "#!/bin/sh\nexit 99\n");
    let good = fixture(dir.path());
    let root = dir.path().join("data");
    // First PATH entry has loaders without a wineserver, second has a complete pair.
    let path = format!("{}:{}:/usr/bin:/bin", broken.display(), good.display());
    let mut c = Client::with_path(&root, &path, None, None);
    let runtimes = c.ok("list_runtimes", Value::Null);
    let wine = runtimes
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "system-wine")
        .unwrap();
    assert_eq!(wine["executable"], json!(good.join("wine")), "{runtimes}");
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let env = c.env("Complete pair");
    let id = result_id(&c.start(&env, &exe, &["fixture"]));
    assert_eq!(c.wait(&id, &["exited", "failed"])["exit_code"], 0);
    // No paired runner at all, no phantom runtime presented.
    let mut c = Client::with_path(
        &dir.path().join("isolated"),
        broken.to_str().unwrap(),
        None,
        None,
    );
    assert_eq!(c.ok("list_runtimes", Value::Null), json!([]));
}

#[test]
fn saved_system_shortcut_follows_later_explicit_managed_binding() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let mut c = Client::new(&data, &bin);
    let env = c.env("Future managed");
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    // Register a shortcut while the prefix is still fresh/unbound.
    let app=c.ok("register_application",json!({"name":"Saved prior to binding","launch":{"environment_id":env,"runtime_id":"system-wine","executable":exe}}));
    let src = dir.path().join("runner");
    fs::create_dir_all(src.join("bin")).unwrap();
    for n in ["wine", "wineserver"] {
        fs::copy("/bin/true", src.join("bin").join(n)).unwrap();
        fs::set_permissions(src.join("bin").join(n), fs::Permissions::from_mode(0o755)).unwrap();
    }
    for n in ["x86_64-unix", "x86_64-windows", "i386-windows"] {
        fs::create_dir_all(src.join("lib/wine").join(n)).unwrap();
        fs::write(src.join("lib/wine").join(n).join("fixture"), b"layout").unwrap();
    }
    let archive = dir.path().join("fixture.tar");
    let mut tar = tar::Builder::new(fs::File::create(&archive).unwrap());
    tar.append_dir_all("fixture", &src).unwrap();
    tar.finish().unwrap();
    drop(tar);
    let task = c.ok(
        "import_local_runner",
        json!({"path":archive,"id":"audit-runner","version":"1","name":"Audit fixture"}),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let tasks = c.ok("list_install_tasks", Value::Null);
        let state = tasks
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == task["id"])
            .unwrap();
        if state["status"] == "succeeded" {
            break;
        }
        assert_ne!(state["status"], "failed", "{state}");
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    let runtimes = c.ok("list_runtimes", Value::Null);
    let id = runtimes
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Audit fixture")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // The archive intentionally contains ELF /bin/true, not Wine; produce
    // the registry fixture after taking the real binding path under lease.
    let prefix = data.join("environments").join(&env).join("prefix");
    fs::create_dir_all(&prefix).unwrap();
    let lease = wine_cellar_core::prefix_lock::acquire(&prefix).unwrap();
    wine_cellar_core::runner_binding::bind(&prefix, &id).unwrap();
    fs::write(prefix.join("system.reg"), b"fixture").unwrap();
    fs::write(prefix.join("user.reg"), b"fixture").unwrap();
    drop(lease);
    let session = c.ok("launch_application", json!({"application_id":app["id"]}));
    assert_eq!(session["runtime_id"], id);
    assert_eq!(
        c.wait(session["id"].as_str().unwrap(), &["exited", "failed"])["exit_code"],
        0
    );
    // Direct user selection still cannot bypass the binding.
    assert_eq!(c.start(&env, &exe, &[])["error"]["code"], "runner_locked");
}

// Wine 11 can return from wineboot while the private server is still
// persisting system.reg/user.reg. Require wait completion before checking,
// but never let an actually uninitialized prefix proceed to the application.
#[test]
fn first_launch_checks_registry_after_private_wineserver_wait() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let exe = dir.path().join("Test.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    executable(
        &bin.join("wine"),
        r#"#!/bin/sh
case "$1" in
 wineboot.exe)
  case "$2" in
   --init) : > "$WINEPREFIX/boot-returned"; printf 'boot returned before registry flush\n'; exit 0;;
   --end-session) exit 0;;
  esac;;
 *)
  [ -f "$WINEPREFIX/system.reg" ] && [ -f "$WINEPREFIX/user.reg" ] || exit 98
  printf 'application launched after flush\n'; exit 0;;
esac
"#,
    );
    executable(
        &bin.join("wineserver"),
        r#"#!/bin/sh
case "$1" in
 -w)
  if [ -f "$WINEPREFIX/boot-returned" ]; then
   sleep 0.1
   if [ ! -f "$(dirname "$0")/never-flush" ]; then
    : > "$WINEPREFIX/system.reg"
    : > "$WINEPREFIX/user.reg"
   fi
   rm -f "$WINEPREFIX/boot-returned"
  fi
  exit 0;;
 -k) exit 0;;
esac
"#,
    );
    let mut c = Client::new(&data, &bin);
    let good = c.env("Delayed registry");
    let id = result_id(&c.start(&good, &exe, &[]));
    let state = c.wait(&id, &["exited", "failed"]);
    assert_eq!(state["state"], "exited", "{state}");
    assert_eq!(state["exit_code"], 0);
    let logs = c.ok("session_logs", json!({"session_id":id}));
    assert!(
        logs.to_string()
            .contains("application launched after flush")
    );

    let bad = c.env("Missing registry");
    fs::write(bin.join("never-flush"), "").unwrap();
    let id = result_id(&c.start(&bad, &exe, &[]));
    let state = c.wait(&id, &["exited", "failed"]);
    assert_eq!(state["state"], "failed", "{state}");
    assert_eq!(state["error"]["code"], "prefix_init_failed");
    assert!(
        state["error"]["message"]
            .as_str()
            .unwrap()
            .contains("after wineserver wait")
    );
    let logs = c.ok("session_logs", json!({"session_id":id}));
    assert!(
        !logs
            .to_string()
            .contains("application launched after flush")
    );
}
