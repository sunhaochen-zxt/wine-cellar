// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end opt-in test against real installed Wine, X11/Wayland display,
//! and the locally built Win32 probe. Run as a normal Linux user.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::fs::MetadataExt,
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
    fn new(core: &str, root: &str) -> Self {
        let mut child = Command::new(core)
            .args(["--manager", "--data-dir", root])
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
    fn call_raw(&mut self, method: &str, params: Value) -> Value {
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
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], self.id);
        response
    }
    fn call(&mut self, method: &str, params: Value) -> Value {
        let response = self.call_raw(method, params);
        assert_eq!(response["status"], "ok", "{response}");
        response["result"].clone()
    }
    fn session(&mut self, id: &str) -> Value {
        self.call("list_sessions", Value::Null)
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id)
            .unwrap()
            .clone()
    }
    fn close(self) {
        let Self {
            mut child,
            input,
            output: _,
            id: _,
        } = self;
        drop(input);
        assert!(child.wait().unwrap().success());
    }
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert!(
        args.len() == 4 || (args.len() == 5 && args[4] == "--reuse"),
        "usage: linux_reconnect_smoke CORE EXE DATA_DIRECTORY [--reuse]"
    );

    let mut c = Client::new(&args[1], &args[3]);
    let hello = c.call("hello", Value::Null);
    assert!(
        hello["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["feature"] == "lifecycle" && f["available"] == true)
    );
    let ipc = Path::new(&args[3]).join(".ipc");
    assert_eq!(std::fs::metadata(&ipc).unwrap().mode() & 0o777, 0o700);
    assert_eq!(
        std::fs::metadata(ipc.join("core.sock")).unwrap().mode() & 0o777,
        0o600
    );
    let runtime = c.call("list_runtimes", Value::Null)[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let env = if args.len() == 5 {
        let environments = c.call("list_environments", Value::Null);
        let environment = environments
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == "Reconnect real fixture")
            .expect("prior test environment");
        environment["id"].as_str().unwrap().to_owned()
    } else {
        c.call(
            "create_environment",
            json!({"name":"Reconnect real fixture","template":"custom"}),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let app=c.call("register_application",json!({"name":"Saved Windows fixture","launch":{"environment_id":env,"runtime_id":runtime,"executable":args[2],"arguments":["hold"],"wine_debug":"-all"}}));
    let app_id = app["id"].as_str().unwrap().to_owned();
    let session = c.call("launch_application", json!({"application_id":app_id}));
    let id = session["id"].as_str().unwrap().to_owned();
    let deadline = Instant::now() + Duration::from_secs(200);
    loop {
        let logs = c.call("session_logs", json!({"session_id":id}));
        if logs.to_string().contains("CELLAR_WINE_WINDOW_OK argv=hold") {
            println!("Saved shortcut opened real Windows window");
            break;
        }
        let session = c.session(&id);
        assert_ne!(session["state"], "failed", "{session} {logs}");
        assert_ne!(session["state"], "exited", "{session} {logs}");
        assert!(Instant::now() < deadline, "Startup timeout: {session}");
        std::thread::sleep(Duration::from_millis(300));
    }
    let previous = c.session(&id);
    assert!(
        previous["processes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["rss_bytes"].is_number() && p["cpu_millis"].is_number()),
        "Host process metrics missing: {previous}"
    );
    println!("Owned host metrics: {}", previous["processes"]);
    c.close();
    // Original UI pipe is gone; reconnect through a new manager bridge.
    let mut c = Client::new(&args[1], &args[3]);
    let reattached = c.session(&id);
    assert_eq!(reattached["state"], "running");
    assert_eq!(c.call("list_applications", Value::Null)[0]["id"], app_id);
    assert!(
        c.call("session_logs", json!({"session_id":id}))
            .to_string()
            .contains("CELLAR_WINE_WINDOW_OK")
    );
    println!("Reattached to original live session");
    let windows = c.call("windows_processes", json!({"session_id":id}));
    println!("Actual Windows process enumeration: {windows}");
    let basename = Path::new(&args[2]).file_name().unwrap().to_str().unwrap();
    let process = windows
        .as_array()
        .unwrap()
        .iter()
        .find(|p| {
            p["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(basename))
        })
        .expect("fixture process absent");
    assert!(process["can_terminate"].as_bool().unwrap());
    assert!(process["cpu_millis"].is_number());
    assert!(process["rss_bytes"].is_number());
    let pid = process["pid"].as_u64().unwrap();
    let creation = process["creation_time"].as_str().unwrap();
    let wrong = c.call_raw(
        "terminate_windows_process",
        json!({"session_id":id,"pid":pid,"creation_time":"1"}),
    );
    assert_eq!(wrong["status"], "error");
    assert_eq!(
        wrong["error"]["code"], "process_identity_mismatch",
        "{wrong}"
    );
    let again = c.call("windows_processes", json!({"session_id":id}));
    assert!(
        again
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["pid"] == pid && p["creation_time"] == creation)
    );
    println!("Incorrect creation identity rejected without terminating target");
    c.call(
        "terminate_windows_process",
        json!({"session_id":id,"pid":pid,"creation_time":creation}),
    );
    println!("Target Windows process terminated through Win32 handle");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = c.session(&id);
        if state["state"] == "exited" {
            assert_eq!(state["processes"], json!([]));
            println!("Final session: {state}");
            break;
        }
        assert_ne!(state["state"], "failed", "{state}");
        assert!(Instant::now() < deadline, "Session did not exit: {state}");
        std::thread::sleep(Duration::from_millis(200));
    }
    c.call("remove_application", json!({"application_id":app_id}));
    assert_eq!(c.call("list_applications", Value::Null), json!([]));
    assert!(Path::new(&args[2]).is_file());
    c.close();
    println!("REAL_RECONNECT_PROCESS_SMOKE_PASS");
}
