// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in real artifact test. Register a user-selected manifest and download
//! its pinned HTTPS archive, or use an explicitly supplied offline archive.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert!(
        args.len() == 4 || args.len() == 5,
        "usage: component_install_smoke CORE MANIFEST_JSON DATA_DIR [LOCAL_ARCHIVE]"
    );
    let manifest: Value = serde_json::from_slice(&fs::read(&args[2]).unwrap()).unwrap();
    let mut child = Command::new(&args[1])
        .args(["--data-dir", &args[3]])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut id = 0;
    let mut call = |method: &str, params: Value| {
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
        assert_eq!(response["status"], "ok", "{response}");
        response["result"].clone()
    };
    call("register_component", manifest.clone());
    let task = call(
        "install_component",
        json!({"key":manifest["key"],"local_archive":args.get(4)}),
    );
    let task_id = task["id"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(330);
    loop {
        let tasks = call("list_install_tasks", Value::Null);
        let current = tasks
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == task_id)
            .unwrap();
        if current["status"] == "succeeded" {
            let installed = &current["installed"];
            let path = std::path::Path::new(installed["payload_path"].as_str().unwrap());
            assert_eq!(
                installed["manifest"]["artifact"]["sha256"],
                manifest["artifact"]["sha256"]
            );
            if manifest["key"]["id"] == "dxvk" {
                for arch in ["x32", "x64"] {
                    let p = path
                        .join(format!(
                            "dxvk-{}/{}",
                            manifest["key"]["version"].as_str().unwrap(),
                            arch
                        ))
                        .join("d3d11.dll");
                    assert_eq!(&fs::read(p).unwrap()[..2], b"MZ");
                }
            }
            println!("Verified component installed: {installed}");
            break;
        }
        assert_ne!(current["status"], "failed", "{current}");
        assert_ne!(current["status"], "cancelled", "{current}");
        assert!(Instant::now() < deadline, "{current}");
        std::thread::sleep(Duration::from_millis(250));
    }
    let entries = call("list_components", Value::Null);
    assert!(
        entries
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["manifest"]["key"] == manifest["key"] && entry["installed"] == true)
    );
    drop(input);
    assert!(child.wait().unwrap().success());
    println!("COMPONENT_INSTALL_SMOKE_PASS");
}
