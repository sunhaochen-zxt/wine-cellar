// SPDX-License-Identifier: GPL-3.0-only
//! Real Windows PE process concurrency, settings, identity-checked termination.
//! Requires a fresh disposable data directory with Wine 10.0 installed, X11 and winprobe.
use serde_json::{Value, json};
use std::{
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
        5,
        "usage: linux_multi_session_smoke CORE DATA_DIR PE_DIR WORKING_DIR"
    );
    let mut c = Client::new(&args[1], &args[2]);
    let runner = c
        .ok("list_runtimes", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Wine 10.0 (WoW64)")
        .unwrap()["id"]
        .clone();
    let env = c.ok(
        "create_environment",
        json!({"name":"Multi-session smoke","template":"custom"}),
    )["id"]
        .clone();
    let settings =
        json!({"environment":{"CELLAR_SMOKE_MARK":"default"},"working_directory":args[4]});
    c.ok(
        "set_launch_settings",
        json!({"environment_id":env,"settings":settings,"sync":"runner_default"}),
    );
    let dir = Path::new(&args[3]);
    let mut launch = |name: &str, argument: &str, marker: &str| {
        c.ok("start_session",json!({"environment_id":env,"runtime_id":runner,"executable":dir.join(name),"arguments":[argument],"display":"x11","wine_debug":"-all","launch_settings":{"environment":{"CELLAR_SMOKE_MARK":marker}}}))["id"].clone()
    };
    let first = launch("cellar-hold-a.exe", "hold", "hold-a");
    let second = launch("cellar-hold-b.exe", "hold", "hold-b");
    let quick = launch("cellar-quick.exe", "short", "quick");
    let done = c.wait(&quick, &["exited", "failed"]);
    assert_eq!(done["state"], "exited", "{done}");
    assert_eq!(done["exit_code"], 0);
    let logs = c.logs(&quick);
    println!("QUICK_LOG {logs}");
    assert!(logs.contains("MARK=quick"));
    assert!(logs.to_ascii_lowercase().contains("run-dir"));
    assert_eq!(c.state(&first)["state"], "running");
    assert_eq!(c.state(&second)["state"], "running");
    // Shared prefix synchronization changes are saved but cannot be applied while Wine is active.
    c.ok(
        "set_launch_settings",
        json!({"environment_id":env,"settings":settings,"sync":"server"}),
    );
    let denied=c.call("start_session",json!({"environment_id":env,"runtime_id":runner,"executable":dir.join("cellar-quick.exe"),"arguments":["short"]}));
    assert_eq!(denied["error"]["code"], "environment_busy", "{denied}");
    c.ok(
        "set_launch_settings",
        json!({"environment_id":env,"settings":settings,"sync":"runner_default"}),
    );
    let end = Instant::now() + Duration::from_secs(60);
    let process = loop {
        let r = c.call("windows_processes", json!({"session_id":first}));
        if let Some(list) = r["result"].as_array()
            && let Some(a) = list.iter().find(|p| {
                p["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case("cellar-hold-a.exe"))
                    && p["can_terminate"] == true
            })
            && list.iter().any(|p| {
                p["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case("cellar-hold-b.exe"))
            })
        {
            break a.clone();
        }
        assert!(Instant::now() < end, "{r}");
        std::thread::sleep(Duration::from_millis(250));
    };
    c.ok(
        "terminate_windows_process",
        json!({"session_id":first,"pid":process["pid"],"creation_time":process["creation_time"]}),
    );
    assert_eq!(c.wait(&first, &["exited", "failed"])["state"], "exited");
    assert_eq!(c.state(&second)["state"], "running");
    let b_log = c.logs(&second);
    assert!(b_log.contains("MARK=hold-b"), "{b_log}");
    c.ok("stop_session", json!({"session_id":second,"mode":"force"}));
    assert_eq!(c.wait(&second, &["exited", "failed"])["state"], "exited");
    println!("REAL_MULTI_SESSION_SETTINGS_TERMINATION_PASS");
    c.close();
}
