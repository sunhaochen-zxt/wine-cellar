// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in real Wine GUI smoke. Requires a display and the optional winprobe
//! next to the core (or WINE_CELLAR_WINPROBE). Use a disposable environment;
//! force-stop is prefix-wide and intentionally terminates its test programs.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert_eq!(
        args.len(),
        5,
        "usage: linux_native_tools_smoke CORE DATA_DIR ENV_NAME RUNTIME_ID"
    );
    let mut child = Command::new(&args[1])
        .args(["--data-dir", &args[2]])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut id = 0;
    let mut call = |method: &str, params: Value| -> Value {
        id += 1;
        writeln!(
            input,
            "{}",
            json!({"api_version":1,"id":id,"method":method,"params":params})
        )
        .unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], id);
        response
    };
    fn result(response: Value) -> Value {
        assert_eq!(response["status"], "ok", "{response}");
        response["result"].clone()
    }
    let envs = result(call("list_environments", Value::Null));
    let env = envs
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == args[3])
        .cloned()
        .unwrap_or_else(|| {
            result(call(
                "create_environment",
                json!({"name":args[3],"template":"custom"}),
            ))
        });
    let env_id = env["id"].as_str().unwrap();
    assert!(
        env["managed_runtime_id"]
            .as_str()
            .is_none_or(|id| id == args[4]),
        "Selected runtime must match the test environment's bound Wine"
    );

    for (kind, expected) in [("winecfg", "winecfg.exe"), ("console", "cmd.exe")] {
        let session = result(call(
            "launch_tool",
            json!({"environment_id":env_id,"runtime_id":args[4],"display":"x11","wine_debug":"-all",
                   "tool":{"kind":kind}}),
        ));
        let session_id = session["id"].as_str().unwrap();
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            let sessions = result(call("list_sessions", Value::Null));
            let state = sessions
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == session_id)
                .unwrap();
            assert!(
                state["state"] != "failed" && state["state"] != "exited",
                "Native tool {kind} exited before process verification: {state}\n{}",
                result(call("session_logs", json!({"session_id":session_id})))
            );
            if state["state"] == "running" {
                let processes = call("windows_processes", json!({"session_id":session_id}));
                if let Some(processes) = processes["result"].as_array()
                    && processes.iter().any(|process| {
                        process["name"]
                            .as_str()
                            .is_some_and(|name| name.eq_ignore_ascii_case(expected))
                    })
                {
                    println!("NATIVE_TOOL_PROCESS_PASS {kind} {expected}");
                    break;
                }
            }
            assert!(Instant::now() < deadline, "Timed out waiting for {kind}");
            std::thread::sleep(Duration::from_millis(300));
        }
        result(call(
            "stop_session",
            json!({"session_id":session_id,"mode":"force"}),
        ));
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let sessions = result(call("list_sessions", Value::Null));
            let state = sessions
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == session_id)
                .unwrap();
            if state["state"] == "exited" || state["state"] == "failed" {
                println!(
                    "NATIVE_TOOL_STOP {kind} {state}\n{}",
                    result(call("session_logs", json!({"session_id":session_id})))
                );
                assert_eq!(state["state"], "exited");
                break;
            }
            assert!(Instant::now() < deadline, "Timed out stopping {kind}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    drop(input);
    assert!(child.wait().unwrap().success());
    println!("REAL_NATIVE_TOOLS_PASS");
}
