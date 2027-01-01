// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in actual Wine test. Supply a built core, the compiled wine_window.c
//! fixture and an empty absolute data directory. Requires a working display.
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
        "usage: linux_wine_smoke CORE EXE EMPTY_DATA_DIRECTORY"
    );
    let mut child = Command::new(&args[1])
        .args(["--data-dir", &args[3]])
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
    let runtime = call("list_runtimes", Value::Null);
    println!("Actual Wine runtimes: {runtime}");
    let runtime = runtime.as_array().unwrap().first().unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let env = call(
        "create_environment",
        json!({"name":"Real Wine window test","template":"custom"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let id=call("start_session",json!({"environment_id":env,"runtime_id":runtime,"executable":args[2],"arguments":["literal argument"],"wine_debug":"-all"}))["id"].as_str().unwrap().to_owned();
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        let sessions = call("list_sessions", Value::Null);
        let s = sessions
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id)
            .unwrap();
        if s["state"] == "exited" || s["state"] == "failed" {
            let logs = call("session_logs", json!({"session_id":id}));
            println!("Real session: {s}\nReal logs: {logs}");
            assert_eq!(s["state"], "exited");
            assert_eq!(s["exit_code"], 7);
            assert!(
                logs.to_string()
                    .contains("CELLAR_WINE_WINDOW_OK argv=literal argument")
            );
            assert!(logs.to_string().contains("CELLAR_WINE_EXIT_OK"));
            break;
        }
        assert!(Instant::now() < deadline, "Real launch timed out: {s}");
        std::thread::sleep(Duration::from_millis(200));
    }
    let id=call("start_session",json!({"environment_id":env,"runtime_id":runtime,"executable":args[2],"arguments":["hold"],"wine_debug":"-all"}))["id"].as_str().unwrap().to_owned();
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let logs = call("session_logs", json!({"session_id":id}));
        if logs.to_string().contains("CELLAR_WINE_WINDOW_OK argv=hold") {
            println!("Real application window initialized; force-stop test");
            if let Ok(window) = Command::new("xwininfo").args(["-root", "-tree"]).output() {
                assert!(window.status.success());
                assert!(
                    String::from_utf8_lossy(&window.stdout).contains("Wine Cellar EXE smoke"),
                    "{:?}",
                    window
                );
                println!("X11 window independently observed");
            }
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Real second launch timed out: {logs}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    call("stop_session", json!({"session_id":id,"mode":"force"}));
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let sessions = call("list_sessions", Value::Null);
        let s = sessions
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id)
            .unwrap();
        if s["state"] == "exited" || s["state"] == "failed" {
            println!("Real stop: {s}");
            assert_eq!(s["state"], "exited");
            assert_eq!(s["processes"], json!([]));
            break;
        }
        assert!(Instant::now() < deadline, "Real stop timed out: {s}");
        std::thread::sleep(Duration::from_millis(200));
    }
    drop(input);
    assert!(child.wait().unwrap().success());
    println!("REAL_WINE_SMOKE_PASS");
}
