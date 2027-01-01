// SPDX-License-Identifier: GPL-3.0-only
//! Real snapshot and recovery smoke using a previously initialized managed
//! Wine prefix from linux_managed_runner_smoke. Run in an isolated test guest.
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
    let resume = args.get(4).is_some_and(|s| s == "--resume");
    assert!(
        args.len() == 4 || (args.len() == 5 && resume),
        "usage: linux_snapshot_smoke CORE DATA_DIR ENVIRONMENT_NAME [--resume]"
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
        let r: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(r["id"], id);
        assert_eq!(r["status"], "ok", "{r}");
        r["result"].clone()
    };
    let env = call("list_environments", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == args[3])
        .unwrap()
        .clone();
    let env_id = env["id"].as_str().unwrap();
    let runtime = env["managed_runtime_id"].as_str().unwrap();
    let runtimes = call("list_runtimes", Value::Null);
    let wine = PathBuf::from(
        runtimes
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == runtime)
            .unwrap()["executable"]
            .as_str()
            .unwrap(),
    );
    let exe = wine
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib/wine/x86_64-windows/cmd.exe");
    let prefix = Path::new(&args[2])
        .join("environments")
        .join(env_id)
        .join("prefix");
    let marker = prefix.join("drive_c/cellar-snapshot-proof.txt");
    let extra = prefix.join("drive_c/cellar-snapshot-after.txt");
    let wait_task = |call: &mut dyn FnMut(&str, Value) -> Value, task: &Value| -> Value {
        let deadline = Instant::now() + Duration::from_secs(420);
        let mut last = String::new();
        loop {
            let tasks = call("list_snapshot_tasks", Value::Null);
            let current = tasks
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == task["id"])
                .unwrap();
            let phase = current["phase"].as_str().unwrap();
            if phase != last {
                println!("snapshot phase {phase}");
                last = phase.into();
            }
            if ["succeeded", "failed", "cancelled"]
                .iter()
                .any(|s| current["status"] == *s)
            {
                println!("snapshot task {current}");
                assert_eq!(current["status"], "succeeded", "{current}");
                return current["snapshot"].clone();
            }
            assert!(Instant::now() < deadline, "snapshot timed out: {current}");
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    let (saved, registry) = if resume {
        let snapshots = call("list_snapshots", json!({"environment_id":env_id}));
        let saved = snapshots
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "Real managed Wine snapshot" && s["pending_recovery"] == false)
            .expect("resume only after a verified snapshot has been created")
            .clone();
        let saved_prefix = Path::new(&args[2])
            .join("snapshots")
            .join(env_id)
            .join(saved["id"].as_str().unwrap())
            .join("data/prefix");
        let registry = fs::read(saved_prefix.join("system.reg")).unwrap();
        assert_eq!(registry, fs::read(prefix.join("system.reg")).unwrap());
        assert_eq!(fs::read(&marker).unwrap(), b"AFTER_SNAPSHOT\r\n");
        assert_eq!(
            xattr::get(&marker, "user.cellar-proof").unwrap().unwrap(),
            b"AFTER_ATTRIBUTE"
        );
        assert_eq!(fs::read(&extra).unwrap(), b"VALUABLE_NEW_DATA");
        println!("FAILED_RESTORE_ORIGINAL_DATA_INTACT");
        (saved, registry)
    } else {
        assert!(
            !marker.exists() && !extra.exists(),
            "use a clean smoke fixture"
        );
        fs::write(&marker, b"BEFORE_SNAPSHOT\r\n").unwrap();
        xattr::set(&marker, "user.cellar-proof", b"BEFORE_ATTRIBUTE").unwrap();
        let registry = fs::read(prefix.join("system.reg")).unwrap();
        let created = call(
            "create_snapshot",
            json!({"environment_id":env_id,"name":"Real managed Wine snapshot"}),
        );
        let saved = wait_task(&mut call, &created);
        fs::write(&marker, b"AFTER_SNAPSHOT\r\n").unwrap();
        xattr::set(&marker, "user.cellar-proof", b"AFTER_ATTRIBUTE").unwrap();
        fs::write(&extra, b"VALUABLE_NEW_DATA").unwrap();
        (saved, registry)
    };
    assert_eq!(saved["managed_runtime_id"], runtime);
    let restored = call(
        "restore_snapshot",
        json!({"environment_id":env_id,"snapshot_id":saved["id"]}),
    );
    let recovery = wait_task(&mut call, &restored);
    assert_ne!(saved["id"], recovery["id"]);
    assert_eq!(recovery["managed_runtime_id"], runtime);
    assert_eq!(fs::read(&marker).unwrap(), b"BEFORE_SNAPSHOT\r\n");
    assert_eq!(
        xattr::get(&marker, "user.cellar-proof").unwrap().unwrap(),
        b"BEFORE_ATTRIBUTE"
    );
    assert!(!extra.exists());
    assert_eq!(registry, fs::read(prefix.join("system.reg")).unwrap());
    let recovery_prefix = Path::new(&args[2])
        .join("snapshots")
        .join(env_id)
        .join(recovery["id"].as_str().unwrap())
        .join("data/prefix");
    assert_eq!(
        fs::read(recovery_prefix.join("drive_c/cellar-snapshot-proof.txt")).unwrap(),
        b"AFTER_SNAPSHOT\r\n"
    );
    assert_eq!(
        fs::read(recovery_prefix.join("drive_c/cellar-snapshot-after.txt")).unwrap(),
        b"VALUABLE_NEW_DATA"
    );
    assert_eq!(
        xattr::get(
            recovery_prefix.join("drive_c/cellar-snapshot-proof.txt"),
            "user.cellar-proof"
        )
        .unwrap()
        .unwrap(),
        b"AFTER_ATTRIBUTE"
    );
    let launched = call(
        "start_session",
        json!({"environment_id":env_id,"runtime_id":runtime,"executable":exe,"arguments":["/c","type","C:\\cellar-snapshot-proof.txt"],"wine_debug":"-all"}),
    );
    let sid = &launched["id"];
    let deadline = Instant::now() + Duration::from_secs(240);
    loop {
        let sessions = call("list_sessions", Value::Null);
        let current = sessions
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == *sid)
            .unwrap();
        if current["state"] == "exited" || current["state"] == "failed" {
            let logs = call("session_logs", json!({"session_id":sid}));
            println!("restored session {current}\n{logs}");
            assert_eq!(current["state"], "exited");
            assert_eq!(current["exit_code"], 0);
            assert!(
                logs["entries"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|l| l["stream"] == "stdout"
                        && l["text"].as_str().unwrap().contains("BEFORE_SNAPSHOT"))
            );
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(250));
    }
    drop(input);
    assert!(child.wait().unwrap().success());
    println!("REAL_MANAGED_WINE_SNAPSHOT_RESTORE_PASS");
}
