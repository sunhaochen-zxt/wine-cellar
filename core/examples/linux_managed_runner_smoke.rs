// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in real Wine execution smoke. Install two selected official catalog
//! runners first. Uses separate fresh prefixes and the actual PE32/PE32+ cmd.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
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
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], self.id);
        response
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let response = self.call(method, params);
        assert_eq!(response["status"], "ok", "{response}");
        response["result"].clone()
    }
    fn run(&mut self, env: &Value, runtime: &Value, path: &Path, marker: &str) {
        let session = self.ok(
            "start_session",
            json!({"environment_id": env, "runtime_id": runtime["id"], "executable": path,
            "arguments":["/c","echo",marker], "wine_debug":"-all"}),
        );
        let id = &session["id"];
        let deadline = Instant::now() + Duration::from_secs(240);
        loop {
            let sessions = self.ok("list_sessions", Value::Null);
            let state = sessions
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == *id)
                .unwrap();
            if state["state"] == "exited" || state["state"] == "failed" {
                let logs = self.ok("session_logs", json!({"session_id":id,"after":0}));
                println!("session {state}\nlogs {logs}");
                assert_eq!(state["state"], "exited");
                assert_eq!(state["exit_code"], 0);
                assert!(
                    logs["entries"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|l| l["source"] == "wine"
                            && l["stream"] == "stdout"
                            && l["text"].as_str().is_some_and(|t| t.contains(marker))),
                    "missing {marker}"
                );
                break;
            }
            assert!(Instant::now() < deadline, "timed out: {state}");
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    fn finish(mut self) {
        drop(self.input);
        assert!(self.child.wait().unwrap().success());
    }
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert!(
        (3..=5).contains(&args.len()),
        "usage: linux_managed_runner_smoke CORE DATA_DIR [RUNNER_ID_OR_NAME_1 [RUNNER_ID_OR_NAME_2]]"
    );
    let mut client = Client::new(&args[1], &args[2]);
    let available = client.ok("list_runtimes", Value::Null);
    let selected: Vec<&str> = if args.len() >= 4 {
        args[3..].iter().map(String::as_str).collect()
    } else {
        vec!["Wine 10.0 (WoW64)", "Wine 11.0 (WoW64)"]
    };
    let runtimes: Vec<_> = selected
        .into_iter()
        .map(|selector| {
            available
                .as_array()
                .unwrap()
                .iter()
                .find(|r| {
                    (r["name"] == selector || r["id"] == selector)
                        && r["id"].as_str().unwrap().starts_with("managed-")
                })
                .unwrap()
                .clone()
        })
        .collect();
    if runtimes.len() == 2 {
        assert_ne!(
            runtimes[0]["id"], runtimes[1]["id"],
            "Select two different managed runners"
        );
    }
    let mut bindings = Vec::new();
    for (index, runtime) in runtimes.iter().enumerate() {
        let executable = PathBuf::from(runtime["executable"].as_str().unwrap());
        let loader = Command::new(&executable).arg("--version").output().unwrap();
        let server = Command::new(executable.parent().unwrap().join("wineserver"))
            .arg("--version")
            .output()
            .unwrap();
        assert!(loader.status.success() && server.status.success());
        println!(
            "actual loader {} server {}",
            String::from_utf8_lossy(&loader.stdout),
            String::from_utf8_lossy(&server.stderr)
        );
        let env = client.ok(
            "create_environment",
            json!({"name":format!("Managed runner smoke {}",runtime["name"].as_str().unwrap()),"template":"custom"}),
        );
        let id = &env["id"];
        let base = executable
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("lib/wine");
        for arch in ["x86_64-windows", "i386-windows"] {
            let fixture = base.join(arch).join("cmd.exe");
            client.run(
                id,
                runtime,
                &fixture,
                &format!("MANAGED_WINE_{index}_{arch}_PASS"),
            );
        }
        let prefix = Path::new(&args[2])
            .join("environments")
            .join(id.as_str().unwrap())
            .join("prefix");
        let before = std::fs::read(prefix.join("system.reg")).unwrap();
        if runtimes.len() == 2 {
            let rejected = client.call("start_session", json!({"environment_id":id,"runtime_id":runtimes[1-index]["id"],
                "executable":base.join("x86_64-windows/cmd.exe"),"arguments":["/c","echo","WRONG_RUNNER"]}));
            assert_eq!(rejected["error"]["code"], "runner_locked", "{rejected}");
            assert_eq!(before, std::fs::read(prefix.join("system.reg")).unwrap());
        }
        bindings.push((id.clone(), runtime["id"].clone()));
    }
    client.finish();
    let mut restarted = Client::new(&args[1], &args[2]);
    let environments = restarted.ok("list_environments", Value::Null);
    for (id, runner) in bindings {
        assert!(
            environments
                .as_array()
                .unwrap()
                .iter()
                .any(|env| env["id"] == id && env["managed_runtime_id"] == runner)
        );
    }
    restarted.finish();
    println!("REAL_MANAGED_WINE_RUNNERS_PASS");
}
