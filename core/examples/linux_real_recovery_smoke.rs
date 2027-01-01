// SPDX-License-Identifier: GPL-3.0-only
//! Actual Wine supervisor crash and non-killing stale-prefix recovery.
//! Requires an explicitly disposable Wine 10.0 environment and X11.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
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
    fn new(core: &str, data: &str) -> Self {
        let mut child = Command::new(core)
            .args(["--data-dir", data])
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
        let r: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(r["id"], self.id);
        r
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let r = self.call(method, params);
        assert_eq!(r["status"], "ok", "{r}");
        r["result"].clone()
    }
    fn state(&mut self, id: &Value) -> Value {
        self.ok("list_sessions", Value::Null)
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == *id)
            .unwrap()
            .clone()
    }
    fn wait(&mut self, id: &Value, states: &[&str]) -> Value {
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            let s = self.state(id);
            if states.iter().any(|state| s["state"] == *state) {
                return s;
            }
            assert!(Instant::now() < end, "{s}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn logs(&mut self, id: &Value) -> String {
        self.ok("session_logs", json!({"session_id":id,"after":0}))["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["text"].as_str().unwrap())
            .collect()
    }
    fn close(self) {
        drop(self.input);
        assert!(self.child.wait_with_output().unwrap().status.success());
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        4,
        "usage: linux_real_recovery_smoke CORE DATA_DIR RECOVERY_HOLD_EXE"
    );
    let mut manager = Client::new(&args[1], &args[2]);
    let runner = manager
        .ok("list_runtimes", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Wine 10.0 (WoW64)")
        .unwrap()
        .clone();
    let env = manager.ok(
        "create_environment",
        json!({"name":"Actual recovery smoke","template":"custom"}),
    )["id"]
        .clone();
    let prefix = Path::new(&args[2])
        .join("environments")
        .join(env.as_str().unwrap())
        .join("prefix");
    let marker = prefix.parent().unwrap().join(".session-active");
    let sid=manager.ok("start_session",json!({"environment_id":env,"runtime_id":runner["id"],"executable":args[3],"arguments":[],"display":"x11","wine_debug":"-all"}))["id"].clone();
    manager.wait(&sid, &["running", "failed"]);
    let deadline = Instant::now() + Duration::from_secs(60);
    while !manager.logs(&sid).contains("RECOVERY_HOLDER_READY") {
        assert!(Instant::now() < deadline, "{}", manager.state(&sid));
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(marker.is_file());
    // Kill only the disposable test supervisor, not the Wine app.
    manager.child.kill().unwrap();
    manager.child.wait().unwrap();
    drop(manager);
    let mut other = Client::new(&args[1], &args[2]);
    let before = other.state(&sid);
    println!("RECOVERED_HISTORY {before}");
    assert_eq!(before["state"], "interrupted");
    assert!(before["exit_code"].is_null());
    assert_eq!(before["processes"], json!([]));
    assert!(other.logs(&sid).contains("RECOVERY_HOLDER_READY"));
    let diagnostic = other.ok("prefix_diagnostics", json!({"environment_id":env}));
    assert_eq!(diagnostic["status"], "recovery_required");
    assert_eq!(diagnostic["recorded_runtime_id"], runner["id"]);
    let blocked = other.call("verify_prefix_recovery", json!({"environment_id":env}));
    assert_eq!(blocked["error"]["code"], "environment_busy", "{blocked}");
    assert!(marker.exists());
    // The Windows holder receives this file, exits voluntarily and proves
    // that recovery did not terminate or adopt it.
    fs::write(prefix.join("drive_c/cellar-release-hold"), b"release").unwrap();
    let done = prefix.join("drive_c/cellar-holder-done");
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done.exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(fs::read(done).unwrap(), b"EXITED_NATURALLY");
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        let r = other.call("verify_prefix_recovery", json!({"environment_id":env}));
        if r["status"] == "ok" {
            assert_eq!(r["result"]["status"], "untracked");
            break;
        }
        assert_eq!(r["error"]["code"], "environment_busy", "{r}");
        assert!(Instant::now() < deadline, "{r}");
        std::thread::sleep(Duration::from_secs(1));
    }
    assert!(!marker.exists());
    let cmd = Path::new(runner["executable"].as_str().unwrap())
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib/wine/x86_64-windows/cmd.exe");
    let sid2=other.ok("start_session",json!({"environment_id":env,"runtime_id":runner["id"],"executable":cmd,"arguments":["/c","echo","RECOVERY_RELAUNCH_OK"],"display":"x11","wine_debug":"-all"}))["id"].clone();
    let state = other.wait(&sid2, &["exited", "failed"]);
    assert_eq!(state["state"], "exited", "{state}");
    assert_eq!(state["exit_code"], 0);
    assert!(other.logs(&sid2).contains("RECOVERY_RELAUNCH_OK"));
    assert_eq!(other.state(&sid)["state"], "interrupted");
    println!("REAL_WINE_CRASH_RECOVERY_PASS");
    other.close();
}
