// SPDX-License-Identifier: GPL-3.0-only
//! Native Wayland fixture test, no DISPLAY or XWayland fallback allowed.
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
        4,
        "usage: linux_wayland_smoke CORE EXE EMPTY_DATA_DIRECTORY"
    );
    assert!(
        std::env::var_os("DISPLAY").is_none(),
        "X11 must not be available for this test"
    );
    assert!(
        std::env::var_os("WAYLAND_DISPLAY").is_some(),
        "Wayland compositor required"
    );
    let mut child = Command::new(&args[1])
        .args(["--manager", "--data-dir", &args[3]])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut next = 0;
    let mut call = |method: &str, params: Value| {
        next += 1;
        writeln!(
            input,
            "{}",
            json!({"api_version":1,"id":next,"method":method,"params":params})
        )
        .unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["status"], "ok", "{response}");
        response["result"].clone()
    };
    let capabilities = call("hello", Value::Null);
    let caps = capabilities["capabilities"].as_array().unwrap();
    assert!(
        caps.iter()
            .any(|c| c["feature"] == "wayland" && c["available"] == true)
    );
    assert!(
        caps.iter()
            .any(|c| c["feature"] == "x11" && c["available"] == false)
    );
    println!("Wayland available, X11 unavailable");
    let runtime = call("list_runtimes", Value::Null)[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let env = call(
        "create_environment",
        json!({"name":"Wayland fixture","template":"custom"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let id=call("start_session",json!({"environment_id":env,"runtime_id":runtime,"executable":args[2],"arguments":["hold"],"display":"wayland","wine_debug":"-all"}))["id"].as_str().unwrap().to_owned();
    let deadline = Instant::now() + Duration::from_secs(210);
    loop {
        let logs = call("session_logs", json!({"session_id":id}));
        let entries = logs["entries"].as_array().unwrap();
        let text = entries
            .iter()
            .filter_map(|e| e["text"].as_str())
            .collect::<String>();
        if text.contains("CELLAR_WINE_WINDOW_OK argv=hold") {
            println!("Real Windows window created without DISPLAY");
            if text.contains("xdg_toplevel") {
                println!("Native Wayland xdg-toplevel protocol observed in client logs");
            }
            break;
        }
        let sessions = call("list_sessions", Value::Null);
        let state = sessions
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id)
            .unwrap();
        assert_ne!(state["state"], "failed", "{state} {logs}");
        assert_ne!(state["state"], "exited", "{state} {logs}");
        assert!(
            Instant::now() < deadline,
            "Wayland startup timeout: {state} {logs}"
        );
        std::thread::sleep(Duration::from_millis(300));
    }
    call("stop_session", json!({"session_id":id,"mode":"force"}));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let sessions = call("list_sessions", Value::Null);
        let state = sessions
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id)
            .unwrap();
        if state["state"] == "exited" {
            assert_eq!(state["processes"], json!([]));
            println!("Wayland session stopped: {state}");
            break;
        }
        assert_ne!(state["state"], "failed", "{state}");
        assert!(Instant::now() < deadline, "Wayland stop timeout: {state}");
        std::thread::sleep(Duration::from_millis(300));
    }
    drop(input);
    assert!(child.wait().unwrap().success());
    println!("REAL_WAYLAND_CLIENT_PASS");
}
