// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in official-runner staging smoke. Installs pinned local release
//! archives through the JSON-line IPC, lists selected versions without executing
//! them, then calls the production bounded runner resolver/version probes.
//! It deliberately does not initialize or run a Wine prefix.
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
    assert!(
        args.len() >= 4,
        "usage: linux_generic_runner_stage_smoke CORE DATA_DIR ARCHIVES_DIR [COMPONENT_ID@VERSION ...]"
    );
    // Preserve the original two-release smoke by default. Explicit catalog
    // identities let this same tool validate more release families unchanged.
    let selected: Vec<&str> = if args.len() == 4 {
        vec!["bottles-caffe@10.0", "bottles-soda@11.0-10"]
    } else {
        args[4..].iter().map(String::as_str).collect()
    };
    assert_eq!(
        selected
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        selected.len(),
        "Duplicate runner selectors"
    );
    let data = PathBuf::from(&args[2]);
    let archives = PathBuf::from(&args[3]);
    assert!(data.is_absolute() && archives.is_absolute());
    let mut child = Command::new(&args[1])
        .args(["--data-dir", &args[2]])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut request_id = 0;
    let mut call = |method: &str, params: Value| {
        request_id += 1;
        writeln!(
            input,
            "{}",
            json!({"api_version":1,"id":request_id,"method":method,"params":params})
        )
        .unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], request_id);
        assert_eq!(response["status"], "ok", "{response}");
        response["result"].clone()
    };
    let initial = call("list_components", Value::Null);
    let mut ids = Vec::new();
    for raw in selected {
        let (id, version) = raw.split_once('@').expect("Use COMPONENT_ID@VERSION");
        assert!(!id.is_empty() && !version.is_empty());
        let item = initial
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| {
                entry["manifest"]["key"]["id"] == id
                    && entry["manifest"]["key"]["version"] == version
            })
            .unwrap();
        assert_eq!(item["host_compatible"], true);
        assert_eq!(
            item["installed"], false,
            "Use a fresh smoke test data directory"
        );
        let manifest: ComponentManifest = serde_json::from_value(item["manifest"].clone()).unwrap();
        assert!(
            runner_integrity::supported(&manifest),
            "Selected manifest is not a supported runner"
        );
        let url = url::Url::parse(
            manifest
                .artifact
                .url
                .as_deref()
                .expect("Pinned HTTPS release"),
        )
        .unwrap();
        let filename = url
            .path_segments()
            .and_then(|mut p| p.next_back())
            .expect("Artifact filename");
        assert!(
            !filename.is_empty() && !filename.contains('%'),
            "Use an exact ASCII artifact filename"
        );
        let runtime_id = runner_integrity::runtime_id(&manifest).unwrap();
        let task = call(
            "install_component",
            json!({"key":manifest.key,"local_archive":archives.join(filename)}),
        );
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            let tasks = call("list_install_tasks", Value::Null);
            let state = tasks
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["id"] == task["id"])
                .unwrap();
            if state["status"] == "succeeded" {
                let installed = &state["installed"];
                assert_eq!(
                    installed["manifest"]["artifact"]["sha256"],
                    manifest.artifact.sha256
                );
                println!("VERIFIED_RUNNER_STAGING_PASS {id} {version} {runtime_id}");
                break;
            }
            assert_ne!(state["status"], "failed", "{state}");
            assert_ne!(state["status"], "cancelled", "{state}");
            assert!(Instant::now() < end, "{state}");
            std::thread::sleep(Duration::from_millis(200));
        }
        ids.push((id, runtime_id));
    }
    let runtimes = call("list_runtimes", Value::Null);
    for (id, runtime_id) in &ids {
        let item = runtimes
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == *runtime_id)
            .expect("Installed runner listed");
        println!("RUNNER_DISCOVERY_PASS {id} {}", item["executable"]);
    }
    drop(input);
    assert!(child.wait().unwrap().success());
    // Same resolver / complete tree verification and bounded loader/server
    // --version checks as a managed launch; no wineserver socket is opened.
    let services = platform_linux::services(data);
    for (id, runtime_id) in ids {
        services
            .wine
            .runtime
            .validate_managed(&runtime_id)
            .unwrap_or_else(|err| panic!("{id} version probe failed: {err:?}"));
        println!("RUNNER_VERSION_PROBE_PASS {id}");
    }
    println!("GENERIC_RUNNER_STAGE_SMOKE_PASS");
}
