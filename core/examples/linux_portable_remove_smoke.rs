// SPDX-License-Identifier: GPL-3.0-only
//! Real Wine prefix portable roundtrip and unused packaged-component removal.
//! Requires a disposable initialized managed Wine prefix and installed DXVK 3.1.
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
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        writeln!(
            self.input,
            "{}",
            json!({"api_version":1,"id":self.id,"method":method,"params":params})
        )
        .unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let r: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(r["id"], self.id);
        r
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let r = self.call(method, params);
        assert_eq!(r["status"], "ok", "{r}");
        r["result"].clone()
    }
    fn state(&mut self, id: &Value) -> Value {
        self.ok("list_sessions", Value::Null)
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == *id)
            .unwrap()
            .clone()
    }
    fn wait(&mut self, id: &Value, states: &[&str]) -> Value {
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            let s = self.state(id);
            if states.iter().any(|state| s["state"] == *state) {
                return s;
            }
            assert!(Instant::now() < end, "{s}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn logs(&mut self, id: &Value) -> String {
        self.ok("session_logs", json!({"session_id":id,"after":0}))["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["text"].as_str().unwrap())
            .collect()
    }
    fn close(self) {
        drop(self.input);
        assert!(self.child.wait_with_output().unwrap().status.success());
    }
}

fn wait_task(c: &mut Client, task: &Value) -> Value {
    let end = Instant::now() + Duration::from_secs(560);
    let mut phase = String::new();
    loop {
        let t = c
            .ok("list_backup_tasks", Value::Null)
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == task["id"])
            .unwrap()
            .clone();
        if phase != t["phase"].as_str().unwrap() {
            phase = t["phase"].as_str().unwrap().to_owned();
            println!("BACKUP_PHASE {phase}");
        }
        if ["succeeded", "cancelled", "failed"]
            .iter()
            .any(|s| t["status"] == *s)
        {
            println!("BACKUP_TASK {t}");
            assert_eq!(t["status"], "succeeded");
            return t;
        }
        assert!(Instant::now() < end, "{t}");
        std::thread::sleep(Duration::from_millis(250));
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        4,
        "usage: linux_portable_remove_smoke CORE DATA_DIR BACKUP_PATH"
    );
    let mut c = Client::new(&args[1], &args[2]);
    let original = c
        .ok("list_environments", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "Multi-session smoke")
        .unwrap()
        .clone();
    let env = original["id"].clone();
    let runner = original["managed_runtime_id"].clone();
    let prefix = Path::new(&args[2])
        .join("environments")
        .join(env.as_str().unwrap())
        .join("prefix");
    let marker = prefix.join("drive_c/cellar-backup-marker.txt");
    fs::write(&marker, b"PORTABLE_WINE_DATA\r\n").unwrap();
    let snapshots = c.ok("list_snapshots", json!({"environment_id":env}));
    c.ok("register_application",json!({"name":"Backup marker shortcut","launch":{"environment_id":env,"runtime_id":runner,"executable":prefix.join("drive_c/windows/system32/cmd.exe"),"arguments":["/c","type","C:\\cellar-backup-marker.txt"],"display":"x11","wine_debug":"-all"}}));
    let task = c.ok(
        "export_backup",
        json!({"environment_id":env,"path":args[3]}),
    );
    wait_task(&mut c, &task);
    assert!(fs::metadata(&args[3]).unwrap().len() > 100_000_000);
    let task = c.ok(
        "import_backup",
        json!({"path":args[3],"name":"Restored portable Wine"}),
    );
    let result = wait_task(&mut c, &task);
    let restored = result["environment"]["id"].clone();
    assert_ne!(restored, env);
    let target = Path::new(&args[2])
        .join("environments")
        .join(restored.as_str().unwrap())
        .join("prefix");
    assert_eq!(
        fs::read(target.join("drive_c/cellar-backup-marker.txt")).unwrap(),
        fs::read(&marker).unwrap()
    );
    assert_eq!(
        c.ok("list_snapshots", json!({"environment_id":env})),
        snapshots
    );
    assert!(
        c.ok("list_snapshots", json!({"environment_id":restored}))
            .as_array()
            .unwrap()
            .is_empty()
    );
    let app = c
        .ok("list_applications", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|a| {
            a["name"] == "Backup marker shortcut" && a["launch"]["environment_id"] == restored
        })
        .unwrap()
        .clone();
    assert!(Path::new(app["launch"]["executable"].as_str().unwrap()).starts_with(&target));
    let session = c.ok("launch_application", json!({"application_id":app["id"]}))["id"].clone();
    let state = c.wait(&session, &["exited", "failed"]);
    assert_eq!(state["state"], "exited", "{state}");
    assert_eq!(state["exit_code"], 0);
    let logs = c.logs(&session);
    println!("RESTORED_WINE_LOG {logs}");
    assert!(logs.contains("PORTABLE_WINE_DATA"));
    println!("REAL_PORTABLE_WINE_ROUNDTRIP_PASS");
    let components = c.ok("list_component_storage", Value::Null);
    let dx = components
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["manifest"]["key"]["id"] == "dxvk")
        .unwrap();
    let wine = components
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["manifest"]["key"]["id"] == "kron4ek-wine")
        .unwrap();
    let blocked = c.call("remove_component", json!({"key":wine["manifest"]["key"]}));
    assert_eq!(blocked["error"]["code"], "component_in_use", "{blocked}");
    let removed = c.ok("remove_component", json!({"key":dx["manifest"]["key"]}));
    assert_eq!(removed["size"], dx["size"]);
    assert!(removed["cleanup_warning"].is_null());
    assert!(removed["size"]["logical_bytes"].as_u64().unwrap() > 0);
    let catalog = c.ok("list_components", Value::Null);
    assert!(
        catalog
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["manifest"]["key"] == dx["manifest"]["key"] && e["installed"] == false)
    );
    assert_eq!(
        fs::read(target.join("drive_c/cellar-backup-marker.txt")).unwrap(),
        fs::read(&marker).unwrap()
    );
    println!("REAL_COMPONENT_REMOVAL_PASS {removed}");
    c.close();
}
