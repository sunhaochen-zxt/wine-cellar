// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in real Wine test, without Python. Copy the compiled
//! create_start_menu_link.c fixture into an initialized disposable prefix's
//! drive_c before running. The fixture creates a link through real Wine COM;
//! this driver never adds or launches the discovered shortcut.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert_eq!(
        args.len(),
        6,
        "usage: linux_program_discovery_smoke CORE DATA_DIR ENV_ID RUNTIME_ID FIXTURE_EXE"
    );
    let core = Path::new(&args[1]).canonicalize().unwrap();
    let data = Path::new(&args[2]).canonicalize().unwrap();
    let env = &args[3];
    let runtime = &args[4];
    assert!(
        env.starts_with("env-")
            && env.len() <= 120
            && env.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "Supply a valid disposable environment ID"
    );
    let drive = data
        .join("environments")
        .join(env)
        .join("prefix/drive_c")
        .canonicalize()
        .unwrap();
    let fixture = Path::new(&args[5]).canonicalize().unwrap();
    assert!(
        fixture.starts_with(&drive) && fixture.is_file(),
        "Copy the compiled fixture into the disposable managed drive_c first"
    );
    let mut child = Command::new(core)
        .arg("--data-dir")
        .arg(&data)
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
        let response: Value = serde_json::from_str(&line).expect("Valid core response");
        assert_eq!(response["id"], id);
        response
    };
    fn result(response: Value) -> Value {
        assert_eq!(response["status"], "ok", "{response}");
        response["result"].clone()
    }
    let original_apps = result(call("list_applications", Value::Null));
    let session = result(call(
        "start_session",
        json!({"environment_id":env,"runtime_id":runtime,"executable":fixture,
               "arguments":[],"wine_debug":"-all","display":"x11"}),
    ));
    let session_id = session["id"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        let sessions = result(call("list_sessions", Value::Null));
        let state = sessions
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == session_id)
            .unwrap();
        if matches!(
            state["state"].as_str(),
            Some("exited" | "failed" | "interrupted")
        ) {
            let logs = result(call("session_logs", json!({"session_id":session_id})));
            println!("Link fixture: {state}\nLogs: {logs}");
            assert_eq!(state["state"], "exited");
            assert_eq!(state["exit_code"], 0);
            assert!(logs.to_string().contains("CELLAR_LINK_CREATED"));
            break;
        }
        assert!(Instant::now() < deadline, "Link fixture timed out: {state}");
        std::thread::sleep(Duration::from_millis(200));
    }

    // The supervisor may keep the original prefix lease for a short time
    // after the fixture exits. Retry only the explicit busy result.
    let deadline = Instant::now() + Duration::from_secs(60);
    let report = loop {
        let response = call("discover_programs", json!({"environment_id":env}));
        if response["status"] == "ok" {
            break response["result"].clone();
        }
        assert_eq!(response["error"]["code"], "environment_busy", "{response}");
        assert!(Instant::now() < deadline, "Prefix lease did not drain");
        std::thread::sleep(Duration::from_millis(200));
    };
    println!("Actual Wine discovery: {report}");
    let candidate = report["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["name"] == "Cellar Discovery Fixture")
        .expect("Wine-generated local Start Menu shortcut discovered");
    assert_eq!(candidate["executable"], json!(fixture), "{candidate}");
    assert_eq!(
        candidate["arguments"],
        json!(["--fixture", "two words", "", "literal;$(not executed)"]),
        "{candidate}"
    );
    assert_eq!(
        candidate["working_directory"],
        json!(fixture.parent().unwrap()),
        "{candidate}"
    );
    assert_eq!(candidate["icon_path"], json!(fixture), "{candidate}");
    assert_eq!(candidate["icon_index"], 0, "{candidate}");
    assert_eq!(
        result(call("list_applications", Value::Null)),
        original_apps,
        "Discovery must not add, launch or delete any saved shortcuts"
    );
    drop(input);
    assert!(child.wait().unwrap().success());
    println!("REAL_WINE_PROGRAM_DISCOVERY_PASS");
}
