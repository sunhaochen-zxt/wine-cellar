// SPDX-License-Identifier: GPL-3.0-only
//! Exercise the actual JSON-lines IPC and inspect the real launched fixture's
//! environment and working directory. A fixture is not a GPU/Wine sync test.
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
        let mut child = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"))
            .args(["--data-dir", root.to_str().unwrap()])
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("CELLAR_INHERITED", "host")
            .env("WINEESYNC", "99")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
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
        serde_json::from_str(&line).unwrap()
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let reply = self.call(method, params);
        assert_eq!(reply["status"], "ok", "{reply}");
        reply["result"].clone()
    }
    fn logs_for(&mut self, session: &Value) -> String {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let sessions = self.ok("list_sessions", Value::Null);
            let state = sessions
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == session["id"])
                .unwrap();
            if state["state"] == "exited" || state["state"] == "failed" {
                assert_eq!(state["state"], "exited", "{state}");
                assert_eq!(state["exit_code"], 0);
                let logs = self.ok("session_logs", json!({"session_id":session["id"]}));
                return logs["entries"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|e| e["text"].as_str().unwrap())
                    .collect::<String>();
            }
            assert!(Instant::now() < deadline, "{state}");
            std::thread::sleep(Duration::from_millis(40));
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
#[test]
fn launch_defaults_override_and_removal_survive_restart() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin = root.join("bin");
    fs::create_dir(&bin).unwrap();
    let data = root.join("data");
    let work = root.join("environment working dir");
    fs::create_dir(&work).unwrap();
    let exe = root.join("Fixture.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    executable(
        &bin.join("wine"),
        r#"#!/bin/sh
case "$1" in
 wineboot.exe)
  printf 'bootstrap:custom=%s sync=%s\n' "${CELLAR_CUSTOM-unset}" "${WINEESYNC-unset}"
  : > "$WINEPREFIX/system.reg"; : > "$WINEPREFIX/user.reg";;
 *)
  printf 'cwd=%s\n' "$PWD"
  printf 'custom=%s inherited=%s disabled=%s\n' "${CELLAR_CUSTOM-unset}" "${CELLAR_INHERITED-unset}" "${CELLAR_DISABLED-unset}"
  printf 'dlls=%s\n' "${WINEDLLOVERRIDES-unset}"
  printf 'sync=%s/%s gpu=%s/%s\n' "${WINEESYNC-unset}" "${WINEFSYNC-unset}" "${DRI_PRIME-unset}" "${__NV_PRIME_RENDER_OFFLOAD-unset}"
 ;;
esac
"#,
    );
    executable(
        &bin.join("wineserver"),
        r#"#!/bin/sh
printf 'server-sync=%s/%s\n' "${WINEESYNC-unset}" "${WINEFSYNC-unset}"
exit 0
"#,
    );
    let mut c = Client::new(&data, &bin);
    let env = c.ok(
        "create_environment",
        json!({"name":"settings","template":"custom"}),
    );
    let env_id = env["id"].as_str().unwrap();
    // Invalid controls cannot change the saved defaults.
    let denied=c.call("set_launch_settings",json!({"environment_id":env_id,"settings":{"environment":{"WINEPREFIX":"/tmp/foreign"}},"sync":"runner_default"}));
    assert_eq!(denied["error"]["code"], "invalid_launch_settings");
    let env=c.ok("set_launch_settings",json!({"environment_id":env_id,"settings":{
        "working_directory":work,
        "environment":{"CELLAR_CUSTOM":"env ; literal","CELLAR_INHERITED":null,"CELLAR_DISABLED":"yes"},
        "dll_overrides":{"foo":"native","BAR.dll":"builtin"},
        "gpu":"mesa_discrete"
    },"sync":"fsync"}));
    assert_eq!(env["sync"], "fsync");
    let launch = json!({"environment_id":env_id,"runtime_id":"system-wine","executable":exe});
    let first = c.ok("start_session", launch.clone());
    let logs = c.logs_for(&first);
    assert!(logs.contains(&format!("cwd={}", work.display())), "{logs}");
    assert!(
        logs.contains("custom=env ; literal inherited=unset disabled=yes"),
        "{logs}"
    );
    assert!(logs.contains("dlls=bar=b;foo=n"), "{logs}");
    assert!(logs.contains("sync=0/1 gpu=1/unset"), "{logs}");
    assert!(logs.contains("bootstrap:custom=unset sync=0"), "{logs}");
    assert!(logs.contains("server-sync=0/1"), "{logs}");
    let app = c.ok(
        "register_application",
        json!({"name":"fixture","launch":launch}),
    );
    let app_id = app["id"].as_str().unwrap();
    let updated=c.ok("update_application_settings",json!({"application_id":app_id,"settings":{
        "working_directory":"",
        "environment":{"CELLAR_CUSTOM":"app=literal","CELLAR_INHERITED":"restored","CELLAR_DISABLED":null},
        "dll_overrides":{"FOO.dll":"native_builtin","bar":null},
        "gpu":"nvidia_prime"
    }}));
    assert_eq!(
        updated["launch"]["launch_settings"]["working_directory"],
        ""
    );
    drop(c);
    let mut c = Client::new(&data, &bin);
    let saved = c.ok("list_applications", Value::Null);
    assert_eq!(saved[0]["launch"]["launch_settings"]["gpu"], "nvidia_prime");
    let second = c.ok("launch_application", json!({"application_id":app_id}));
    let logs = c.logs_for(&second);
    assert!(logs.contains(&format!("cwd={}", root.display())), "{logs}");
    assert!(
        logs.contains("custom=app=literal inherited=restored disabled=unset"),
        "{logs}"
    );
    assert!(logs.contains("dlls=foo=n,b"), "{logs}");
    assert!(logs.contains("sync=0/1 gpu=unset/1"), "{logs}");
    assert!(logs.contains("server-sync=0/1"), "{logs}");
    let invalid=c.call("update_application_settings",json!({"application_id":app_id,"settings":{"dll_overrides":{"foo.dll":"native","FOO":"builtin"}}}));
    assert_eq!(invalid["error"]["code"], "invalid_launch_settings");
    let mut invalid_launch = launch.clone();
    invalid_launch["launch_settings"] = json!({"working_directory":"/does/not/exist/wine-cellar"});
    let response = c.call("start_session", invalid_launch);
    assert_eq!(response["error"]["code"], "invalid_launch_settings");
}
