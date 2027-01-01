// SPDX-License-Identifier: GPL-3.0-only
//! Explicit incremental snapshot of a disposable, already initialized
//! managed Wine prefix; delete base and restore before running actual Wine.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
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
    fn ok(&mut self, m: &str, p: Value) -> Value {
        self.id += 1;
        writeln!(
            self.input,
            "{}",
            json!({"api_version":1,"id":self.id,"method":m,"params":p})
        )
        .unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let r: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(r["id"], self.id);
        assert_eq!(r["status"], "ok", "{r}");
        r["result"].clone()
    }
    fn wait(&mut self, id: &Value) -> Value {
        let end = Instant::now() + Duration::from_secs(600);
        loop {
            let a = self.ok("list_snapshot_tasks", Value::Null);
            let t = a
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == *id)
                .unwrap();
            if t["status"] == "succeeded" {
                return t.clone();
            }
            assert_ne!(t["status"], "failed", "{t}");
            assert!(Instant::now() < end, "{t}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    fn close(self) {
        drop(self.input);
        assert!(self.child.wait_with_output().unwrap().status.success());
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    assert_eq!(
        a.len(),
        4,
        "usage: linux_incremental_real_smoke CORE DATA ENV_NAME"
    );
    let mut c = Client::new(&a[1], &a[2]);
    let e = c
        .ok("list_environments", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == a[3])
        .unwrap()
        .clone();
    let id = e["id"].clone();
    assert!(
        c.ok("list_snapshots", json!({"environment_id":id}))
            .as_array()
            .unwrap()
            .is_empty(),
        "Use disposable fixture without other snapshots"
    );
    let root = Path::new(&a[2])
        .join("environments")
        .join(id.as_str().unwrap())
        .join("prefix/drive_c");
    let marker = root.join("cellar-incremental-marker.txt");
    fs::write(&marker, b"BEFORE").unwrap();
    let base = c.ok(
        "create_snapshot",
        json!({"environment_id":id,"name":"Manual real base"}),
    );
    let baseline = c.wait(&base["id"]);
    let baseid = baseline["snapshot"]["id"].clone();
    println!("REAL_BASE_SNAPSHOT_CREATED {baseline}");
    fs::write(&marker, b"INCREMENTAL").unwrap();
    let task = c.ok(
        "create_snapshot",
        json!({"environment_id":id,"name":"Manual real increment","incremental_base":baseid}),
    );
    let increment = c.wait(&task["id"]);
    let incrementalid = increment["snapshot"]["id"].clone();
    let deduplicated = increment["deduplicated_bytes"].as_u64().unwrap();
    assert!(deduplicated > 1024 * 1024, "{increment}");
    println!("REAL_INCREMENTAL_REUSED_LOGICAL_BYTES={deduplicated}");
    c.ok(
        "delete_snapshot",
        json!({"environment_id":id,"snapshot_id":baseid}),
    );
    fs::write(&marker, b"CHANGED AFTER SNAPSHOT").unwrap();
    let restore = c.ok(
        "restore_snapshot",
        json!({"environment_id":id,"snapshot_id":incrementalid}),
    );
    let result = c.wait(&restore["id"]);
    println!("REAL_INCREMENTAL_RESTORED {result}");
    assert_eq!(fs::read(&marker).unwrap(), b"INCREMENTAL");
    let runner = e["managed_runtime_id"].as_str().unwrap().to_owned();
    let sessions = c.ok("list_runtimes", Value::Null);
    let executable = sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == runner)
        .unwrap()["executable"]
        .as_str()
        .unwrap()
        .to_owned();
    let cmd = Path::new(&executable)
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib/wine/x86_64-windows/cmd.exe");
    let sid=c.ok("start_session",json!({"environment_id":id,"runtime_id":runner,"executable":cmd,"arguments":["/c","type","C:\\cellar-incremental-marker.txt"],"display":"x11","wine_debug":"-all"}))["id"].clone();
    let end = Instant::now() + Duration::from_secs(300);
    loop {
        let list = c.ok("list_sessions", Value::Null);
        let s = list
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == sid)
            .unwrap();
        if ["exited", "failed", "interrupted"].contains(&s["state"].as_str().unwrap()) {
            assert_eq!(s["state"], "exited", "{s}");
            assert_eq!(s["exit_code"], 0, "{s}");
            let logs = c.ok("session_logs", json!({"session_id":sid}));
            assert!(logs.to_string().contains("INCREMENTAL"), "{logs}");
            break;
        }
        assert!(Instant::now() < end, "{s}");
        std::thread::sleep(Duration::from_millis(200));
    }
    for snapshot in c
        .ok("list_snapshots", json!({"environment_id":id}))
        .as_array()
        .unwrap()
    {
        c.ok(
            "delete_snapshot",
            json!({"environment_id":id,"snapshot_id":snapshot["id"]}),
        );
    }
    fs::remove_file(&marker).unwrap();
    println!("REAL_WINE_INCREMENTAL_RESTORE_PASS");
    c.close();
}
