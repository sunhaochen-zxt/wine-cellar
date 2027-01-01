// SPDX-License-Identifier: GPL-3.0-only
//! Post-audit real Wine portable roundtrip with host-command sanitization.
//! Requires an explicitly designated disposable initialized managed prefix.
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
            .args(["--manager", "--data-dir", data])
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
        std::env::var("WINE_CELLAR_DISPOSABLE_TEST").as_deref(),
        Ok("1"),
        "Explicitly designate a disposable library"
    );
    assert_eq!(
        args.len(),
        5,
        "usage: linux_audit_portable_smoke CORE DISPOSABLE_DATA ENV_NAME NEW_BACKUP"
    );
    let data = Path::new(&args[2]);
    let backup = Path::new(&args[4]);
    assert!(data.is_absolute() && backup.is_absolute() && !backup.exists());
    let mut c = Client::new(&args[1], &args[2]);
    let original = c
        .ok("list_environments", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == args[3])
        .expect("named disposable test prefix")
        .clone();
    let env = original["id"].clone();
    let runner = original["managed_runtime_id"].clone();
    assert!(runner.is_string(), "Use an initialized managed test prefix");
    let prefix = data
        .join("environments")
        .join(env.as_str().unwrap())
        .join("prefix");
    let marker = prefix.join("drive_c/cellar-audit-backup-marker.txt");
    assert!(!marker.exists());
    assert!(
        original["dxvk"].is_null() && original["vkd3d"].is_null() && original["nvapi"].is_null(),
        "Run the graphics restoration smoke first"
    );
    let snapshots = c.ok("list_snapshots", json!({"environment_id":env}));
    assert!(snapshots.as_array().unwrap().is_empty());
    let diag = c.ok("prefix_diagnostics", json!({"environment_id":env}));
    if diag["status"] == "recovery_required" {
        c.ok("verify_prefix_recovery", json!({"environment_id":env}));
    }
    fs::write(&marker, b"POST_AUDIT_WINE_BACKUP\r\n").unwrap();
    // This host command is metadata for the export; it must never execute.
    // /bin/false deliberately fails if a portable import incorrectly retains it.
    let mut settings = original["launch_settings"].clone();
    settings["pre_launch"] = json!({"kind":"command","executable":"/bin/false","arguments":[]});
    settings["post_launch"] = json!({"kind":"disabled"});
    c.ok(
        "set_launch_settings",
        json!({"environment_id":env,"settings":settings,"sync":original["sync"]}),
    );
    let shortcut = c.ok(
        "register_application",
        json!({"name":"Post-audit portable marker",
        "launch":{"environment_id":env,"runtime_id":runner,
        "executable":prefix.join("drive_c/windows/system32/cmd.exe"),
        "arguments":["/c","type","C:\\cellar-audit-backup-marker.txt"],
        "display":"x11","wine_debug":"-all",
        "launch_settings":{"wrapper":{"kind":"disabled"}}}}),
    );
    let live_envs = c.ok("list_environments", Value::Null);
    let live_apps = c.ok("list_applications", Value::Null);
    let task = c.ok("export_backup", json!({"environment_id":env,"path":backup}));
    let exported = wait_task(&mut c, &task);
    assert_eq!(c.ok("list_environments", Value::Null), live_envs);
    assert_eq!(c.ok("list_applications", Value::Null), live_apps);
    let bytes = fs::metadata(backup).unwrap().len();
    assert!(bytes > 100_000_000);
    println!(
        "AUDIT_REAL_HOOK_ARCHIVE_EXPORTED bytes={bytes} task={}",
        exported["id"]
    );
    let restore_name = format!("Post-audit restored {}", std::process::id());
    let import = c.ok("import_backup", json!({"path":backup,"name":restore_name}));
    let result = wait_task(&mut c, &import);
    let restored = result["environment"]["id"].clone();
    assert_ne!(restored, env);
    let restored_path = data
        .join("environments")
        .join(restored.as_str().unwrap())
        .join("prefix");
    assert_eq!(
        fs::read(restored_path.join("drive_c/cellar-audit-backup-marker.txt")).unwrap(),
        fs::read(&marker).unwrap()
    );
    for key in ["pre_launch", "post_launch", "wrapper"] {
        assert!(result["environment"]["launch_settings"][key].is_null());
    }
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
    let copied = c
        .ok("list_applications", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|a| {
            a["name"] == "Post-audit portable marker" && a["launch"]["environment_id"] == restored
        })
        .unwrap()
        .clone();
    assert!(copied["launch"]["launch_settings"]["wrapper"].is_null());
    assert!(
        Path::new(copied["launch"]["executable"].as_str().unwrap()).starts_with(&restored_path)
    );
    let session = c.ok("launch_application", json!({"application_id":copied["id"]}))["id"].clone();
    let state = c.wait(&session, &["exited", "failed", "interrupted"]);
    assert_eq!(state["state"], "exited", "{state}");
    assert_eq!(state["exit_code"], 0);
    let logs = c.logs(&session);
    assert!(logs.contains("POST_AUDIT_WINE_BACKUP"), "{logs}");
    println!("AUDIT_REAL_RESTORED_WINE_PASS");
    // Restore only the fixture metadata we explicitly changed, and remove
    // only the known test artifacts. No pre-existing prefix is deleted.
    c.ok(
        "delete_environment",
        json!({"environment_id":restored,"confirmed_name":restore_name}),
    );
    c.ok(
        "remove_application",
        json!({"application_id":shortcut["id"]}),
    );
    c.ok("set_launch_settings",json!({"environment_id":env,"settings":original["launch_settings"],"sync":original["sync"]}));
    fs::remove_file(marker).unwrap();
    fs::remove_file(backup).unwrap();
    let final_env = c
        .ok("list_environments", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == env)
        .unwrap()
        .clone();
    assert_eq!(final_env, original);
    println!("AUDIT_REAL_PORTABLE_CLEANUP_PASS");
    c.close();
}
