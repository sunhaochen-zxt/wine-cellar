// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in import of one genuine trusted local archive; verifies staging,
//! rediscovery and actual production bounded Wine/wineserver version probes.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use wine_cellar_core::{components::ComponentManifest, platform_linux, runner_integrity};

fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    assert_eq!(
        args.len(),
        7,
        "usage: linux_local_runner_import_smoke CORE DATA_DIR ARCHIVE ID VERSION NAME"
    );
    let root = PathBuf::from(&args[2]);
    assert!(root.is_absolute() && PathBuf::from(&args[3]).is_absolute());
    let mut child = Command::new(&args[1])
        .args(["--data-dir", &args[2]])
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
        let res: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(res["id"], id);
        assert_eq!(res["status"], "ok", "{res}");
        res["result"].clone()
    };
    let task = call(
        "import_local_runner",
        json!({"path":args[3],"id":args[4],"version":args[5],"name":args[6]}),
    );
    let end = Instant::now() + Duration::from_secs(360);
    let manifest = loop {
        let tasks = call("list_install_tasks", Value::Null);
        let state = tasks
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == task["id"])
            .unwrap();
        if state["status"] == "succeeded" {
            let m = &state["installed"]["manifest"];
            assert_eq!(m["artifact"]["source"], "local");
            assert!(m.get("source_url").is_none() && m["artifact"].get("url").is_none());
            println!("LOCAL_RUNNER_STAGING_PASS {m}");
            break serde_json::from_value::<ComponentManifest>(m.clone()).unwrap();
        }
        assert_ne!(state["status"], "failed", "{state}");
        assert_ne!(state["status"], "cancelled", "{state}");
        assert!(Instant::now() < end, "{state}");
        std::thread::sleep(Duration::from_millis(200));
    };
    let runtime_id = runner_integrity::runtime_id(&manifest).unwrap();
    let runtimes = call("list_runtimes", Value::Null);
    assert!(
        runtimes
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == runtime_id)
    );
    drop(input);
    assert!(child.wait().unwrap().success());
    let services = platform_linux::services(root);
    services.wine.runtime.validate_managed(&runtime_id).unwrap();
    println!("LOCAL_RUNNER_DISCOVERY_AND_VERSION_PROBE_PASS {runtime_id}");
}
