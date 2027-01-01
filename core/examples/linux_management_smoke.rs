// SPDX-License-Identifier: GPL-3.0-only
//! Real Wine and shared daemon regression of explicit desktop/CLI/config/copy.
//! Use a disposable data store containing an initialized managed Wine 10 prefix.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};
struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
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
            next: 0,
        }
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        writeln!(
            self.input,
            "{}",
            json!({"api_version":1,"id":self.next,"method":method,"params":params})
        )
        .unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let r: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(r["id"], self.next);
        assert_eq!(r["status"], "ok", "{r}");
        r["result"].clone()
    }
    fn wait_session(&mut self, id: &Value) -> (Value, String) {
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            let all = self.ok("list_sessions", Value::Null);
            let s = all
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == *id)
                .unwrap();
            if ["exited", "failed", "interrupted"].contains(&s["state"].as_str().unwrap()) {
                let logs = self.ok("session_logs", json!({"session_id":id,"after":0}));
                let text: String = logs["entries"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v["text"].as_str().unwrap())
                    .collect();
                return (s.clone(), text);
            }
            assert!(Instant::now() < deadline, "{s}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    fn wait_backup(&mut self, id: &Value) -> Value {
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            let all = self.ok("list_backup_tasks", Value::Null);
            let task = all
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == *id)
                .unwrap();
            if task["status"] == "succeeded" {
                return task.clone();
            }
            assert_ne!(task["status"], "failed", "{task}");
            assert!(Instant::now() < deadline, "{task}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    fn close(self) {
        drop(self.input);
        assert!(self.child.wait_with_output().unwrap().status.success());
    }
}
fn cli(core: &str, data: &str, args: &[&str]) -> Value {
    let result = Command::new(core)
        .args(["--cli", "--data-dir", data, "--json"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "CLI {:?}: {}",
        args,
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert_eq!(
        args.len(),
        6,
        "usage: linux_management_smoke CORE DATA_DIR ENV_NAME PROBE_EXE FONT"
    );
    let (core, data, name, probe, font) = (&args[1], &args[2], &args[3], &args[4], &args[5]);
    let envs = cli(core, data, &["list", "environments"]);
    let env = envs
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == *name)
        .unwrap()
        .clone();
    let id = env["id"].clone();
    let runtime = env["managed_runtime_id"].clone();
    assert!(text(&runtime).starts_with("managed-"));
    let prefix = Path::new(data)
        .join("environments")
        .join(text(&id))
        .join("prefix");
    let program = prefix.join("drive_c/cellar-management-probe.exe");
    fs::copy(probe, &program).unwrap();
    let mut c = Client::new(core, data);
    let app = c.ok("register_application", json!({"name":"Management probe","launch":{"environment_id":id,"runtime_id":runtime,"executable":program,"arguments":["win10"],"display":"x11"}}));
    let appid = text(&app["id"]);
    // Check desktop export through actual daemon, then CLI launch and observe
    // the same session from the already connected manager.
    let entry = cli(core, data, &["desktop", "add", appid]);
    let path = PathBuf::from(text(&entry["path"]));
    let content = fs::read_to_string(&path).unwrap();
    assert!(content.contains(&format!("\"run\" \"{appid}\"")));
    cli(core, data, &["desktop", "remove", appid]);
    assert!(!path.exists());
    let initial = cli(core, data, &["run", appid]);
    let (state, logs) = c.wait_session(&initial["id"]);
    assert_eq!(state["exit_code"], 0, "{state}\n{logs}");
    println!("REAL_CLI_DAEMON_DESKTOP_PASS");
    let run_probe = |c: &mut Client, arg: &str| {
        let s = cli(
            core,
            data,
            &[
                "run-exe",
                text(&id),
                text(&runtime),
                program.to_str().unwrap(),
                "--",
                arg,
            ],
        );
        let (state, logs) = c.wait_session(&s["id"]);
        println!("PROBE {arg} {state} {logs}");
        assert_eq!(state["exit_code"], 0, "{state} {logs}");
    };
    let set_version = |c: &mut Client, version: &str| {
        let s=c.ok("launch_tool",json!({"environment_id":id,"runtime_id":runtime,"display":"x11","tool":{"kind":"windows_version","version":version}}));
        let (state, logs) = c.wait_session(&s["id"]);
        assert_eq!(state["exit_code"], 0, "{state} {logs}");
    };
    set_version(&mut c, "win7");
    run_probe(&mut c, "win7");
    set_version(&mut c, "win10");
    run_probe(&mut c, "win10");
    println!("REAL_WINDOWS_VERSION_CHANGE_PASS");
    let configure = |c: &mut Client, operation: Value| {
        c.ok(
            "configure_prefix",
            json!({"environment_id":id,"runtime_id":runtime,"operation":operation}),
        )
    };
    let mapping = Path::new(data).join("drive-fixture");
    fs::create_dir_all(&mapping).unwrap();
    fs::write(mapping.join("cellar-drive-marker.txt"), b"CELLAR_DRIVE").unwrap();
    configure(
        &mut c,
        json!({"kind":"add_drive","letter":"D","path":mapping}),
    );
    run_probe(&mut c, "drive");
    configure(&mut c, json!({"kind":"remove_drive","letter":"D"}));
    assert_eq!(
        fs::read(mapping.join("cellar-drive-marker.txt")).unwrap(),
        b"CELLAR_DRIVE"
    );
    println!("REAL_DRIVE_MAP_REMOVE_PASS");
    let old = configure(&mut c, json!({"kind":"inspect"}));
    let imported = configure(&mut c, json!({"kind":"install_font","path":font}));
    let new_font = imported["fonts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| !old["fonts"].as_array().unwrap().contains(f))
        .unwrap()
        .clone();
    // Actual GDI enumeration, not only a copied file.
    run_probe(&mut c, "font-present");
    configure(&mut c, json!({"kind":"remove_font","name":new_font}));
    run_probe(&mut c, "font-absent");
    assert!(Path::new(font).is_file());
    println!("REAL_FONT_ENUMERATION_REMOVE_PASS");
    let copy = c.ok(
        "duplicate_environment",
        json!({"environment_id":id,"name":"Management duplicate"}),
    );
    let task = c.wait_backup(&copy["id"]);
    let new_env = task["environment"]["id"].clone();
    let apps = c.ok("list_applications", Value::Null);
    let dup = apps
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["launch"]["environment_id"] == new_env && a["name"] == "Management probe")
        .unwrap();
    assert_ne!(dup["id"], app["id"]);
    assert!(text(&dup["launch"]["executable"]).contains(text(&new_env)));
    let dup_s = cli(core, data, &["run", text(&dup["id"])]);
    let (state, logs) = c.wait_session(&dup_s["id"]);
    assert_eq!(state["exit_code"], 0, "{state} {logs}");
    c.ok(
        "delete_environment",
        json!({"environment_id":new_env,"confirmed_name":"Management duplicate"}),
    );
    assert!(program.exists());
    let config = Path::new(data).join("management-profile.json");
    let task = c.ok("export_config", json!({"environment_id":id,"path":config}));
    c.wait_backup(&task["id"]);
    let task = c.ok(
        "import_config",
        json!({"path":config,"name":"Management config only"}),
    );
    let config_env = c.wait_backup(&task["id"])["environment"].clone();
    assert!(config_env["managed_runtime_id"].is_null());
    assert!(
        !Path::new(data)
            .join("environments")
            .join(text(&config_env["id"]))
            .join("prefix/drive_c")
            .exists()
    );
    c.ok(
        "delete_environment",
        json!({"environment_id":config_env["id"],"confirmed_name":"Management config only"}),
    );
    println!("REAL_DUPLICATE_CONFIG_PASS");
    c.close();
}
