// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in migration test using both verified Wine runners, a local Linux
//! guest with working unprivileged bubblewrap, and a fresh data root.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert_eq!(args.len(), 3, "usage: linux_migration_smoke CORE DATA_DIR");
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
        let r: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(r["id"], id);
        assert_eq!(r["status"], "ok", "{r}");
        r["result"].clone()
    };
    let runtimes = call("list_runtimes", Value::Null);
    let chosen = ["Wine 10.0 (WoW64)", "Wine 11.0 (WoW64)"].map(|name| {
        runtimes
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap()
            .clone()
    });
    let first = chosen[0]["id"].as_str().unwrap();
    let second = chosen[1]["id"].as_str().unwrap();
    let env = call(
        "create_environment",
        json!({"name":"Managed migration smoke","template":"custom"}),
    );
    let env_id = env["id"].as_str().unwrap();
    let prefix = Path::new(&args[2])
        .join("environments")
        .join(env_id)
        .join("prefix");
    let wine = PathBuf::from(chosen[0]["executable"].as_str().unwrap());
    let cmd = wine
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib/wine/x86_64-windows/cmd.exe");
    let session = call(
        "start_session",
        json!({"environment_id":env_id,"runtime_id":first,"executable":cmd,"arguments":["/c","echo","INITIAL_WINE_OK"],"wine_debug":"-all"}),
    );
    fn wait_session(
        call: &mut dyn FnMut(&str, Value) -> Value,
        session: &Value,
        runner: &str,
        marker: &str,
    ) {
        let deadline = Instant::now() + Duration::from_secs(240);
        loop {
            let sessions = call("list_sessions", Value::Null);
            let state = sessions
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == session["id"])
                .unwrap();
            if state["state"] == "exited" || state["state"] == "failed" {
                let logs = call(
                    "session_logs",
                    json!({"session_id":session["id"],"after":0}),
                );
                println!("session {state}\nlogs {logs}");
                assert_eq!(state["state"], "exited");
                assert_eq!(state["exit_code"], 0);
                assert_eq!(state["runtime_id"], runner);
                assert!(
                    logs["entries"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|l| l["stream"] == "stdout"
                            && l["text"].as_str().unwrap().contains(marker))
                );
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    fn wait_task(call: &mut dyn FnMut(&str, Value) -> Value, task: &Value) -> Value {
        let deadline = Instant::now() + Duration::from_secs(600);
        let mut phase = String::new();
        loop {
            let tasks = call("list_snapshot_tasks", Value::Null);
            let current = tasks
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == task["id"])
                .unwrap();
            if current["phase"] != phase {
                phase = current["phase"].as_str().unwrap().to_owned();
                println!("migration phase {phase}");
            }
            if ["succeeded", "failed", "cancelled"]
                .iter()
                .any(|s| current["status"] == *s)
            {
                println!("migration task {current}");
                return current.clone();
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    wait_session(&mut call, &session, first, "INITIAL_WINE_OK");
    let marker = prefix.join("drive_c/cellar-migration-proof.txt");
    fs::write(&marker, b"ORIGINAL_VERSION_DATA\r\n").unwrap();
    let external = Path::new(&args[2]).join("outside-migration-marker.txt");
    fs::write(&external, b"EXTERNAL_UNCHANGED").unwrap();
    std::os::unix::fs::symlink(external.parent().unwrap(), prefix.join("dosdevices/q:")).unwrap();
    let registry = fs::read(prefix.join("system.reg")).unwrap();
    let saved = call(
        "register_application",
        json!({"name":"Saved app","launch":{"environment_id":env_id,"runtime_id":first,
        "executable":prefix.join("drive_c/windows/system32/cmd.exe"),"arguments":["/c","type","C:\\cellar-migration-proof.txt"],"wine_debug":"-all"}}),
    );
    let task = call(
        "migrate_runner",
        json!({"environment_id":env_id,"runtime_id":second}),
    );
    let result = wait_task(&mut call, &task);
    if result["status"] != "succeeded" {
        assert_eq!(fs::read(prefix.join("system.reg")).unwrap(), registry);
        assert_eq!(fs::read(&marker).unwrap(), b"ORIGINAL_VERSION_DATA\r\n");
        assert_eq!(fs::read(&external).unwrap(), b"EXTERNAL_UNCHANGED");
        let envs = call("list_environments", Value::Null);
        assert!(
            envs.as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == env_id && e["managed_runtime_id"] == first)
        );
        println!("REAL_MIGRATION_FAILURE_ORIGINAL_INTACT");
        panic!("Migration did not succeed: {result}");
    }
    let before = result["snapshot"].clone();
    assert_eq!(before["managed_runtime_id"], first);
    let old_data = Path::new(&args[2])
        .join("snapshots")
        .join(env_id)
        .join(before["id"].as_str().unwrap())
        .join("data/prefix");
    assert_eq!(fs::read(old_data.join("system.reg")).unwrap(), registry);
    assert_eq!(fs::read(&marker).unwrap(), b"ORIGINAL_VERSION_DATA\r\n");
    assert_eq!(
        fs::read_link(prefix.join("dosdevices/q:")).unwrap(),
        external.parent().unwrap()
    );
    assert_eq!(fs::read(&external).unwrap(), b"EXTERNAL_UNCHANGED");
    let session = call("launch_application", json!({"application_id":saved["id"]}));
    wait_session(&mut call, &session, second, "ORIGINAL_VERSION_DATA");
    fs::write(&marker, b"NEW_VERSION_DATA\r\n").unwrap();
    let task = call(
        "restore_snapshot",
        json!({"environment_id":env_id,"snapshot_id":before["id"]}),
    );
    let result = wait_task(&mut call, &task);
    assert_eq!(result["status"], "succeeded");
    let newer = result["snapshot"].clone();
    assert_eq!(newer["managed_runtime_id"], second);
    assert_eq!(fs::read(prefix.join("system.reg")).unwrap(), registry);
    assert_eq!(fs::read(&marker).unwrap(), b"ORIGINAL_VERSION_DATA\r\n");
    let new_data = Path::new(&args[2])
        .join("snapshots")
        .join(env_id)
        .join(newer["id"].as_str().unwrap())
        .join("data/prefix/drive_c/cellar-migration-proof.txt");
    assert_eq!(fs::read(new_data).unwrap(), b"NEW_VERSION_DATA\r\n");
    let session = call("launch_application", json!({"application_id":saved["id"]}));
    wait_session(&mut call, &session, first, "ORIGINAL_VERSION_DATA");
    drop(input);
    assert!(child.wait().unwrap().success());
    println!("REAL_MANAGED_WINE_MIGRATION_ROLLBACK_PASS");
}
