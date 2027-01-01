// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in real Wine/DXVK activation test in a disposable initialized prefix.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};
const DLLS: [&str; 5] = [
    "d3d8.dll",
    "d3d9.dll",
    "d3d10core.dll",
    "d3d11.dll",
    "dxgi.dll",
];
struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    id: u64,
}
impl Client {
    fn new(core: &str, root: &str) -> Self {
        let mut child = Command::new(core)
            .args(["--manager", "--data-dir", root])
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
        assert_eq!(r["status"], "ok", "{r}");
        r["result"].clone()
    }
    fn install(&mut self, manifest: Value, archive: &str) -> Value {
        self.call("register_component", manifest.clone());
        let task = self.call(
            "install_component",
            json!({"key":manifest["key"],"local_archive":archive}),
        );
        let id = task["id"].as_str().unwrap();
        let end = Instant::now() + Duration::from_secs(45);
        loop {
            let tasks = self.call("list_install_tasks", Value::Null);
            let t = tasks
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == id)
                .unwrap();
            if t["status"] == "succeeded" {
                return t["installed"].clone();
            }
            assert_ne!(t["status"], "failed", "{t}");
            assert!(Instant::now() < end, "{t}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn run(&mut self, env: &str, runtime: &str, exe: &str) -> String {
        let session=self.call("start_session",json!({"environment_id":env,"runtime_id":runtime,"executable":exe,"arguments":[],"display":"wayland","wine_debug":"-all,+loaddll"}));
        let id = session["id"].as_str().unwrap();
        let end = Instant::now() + Duration::from_secs(60);
        let mut after = 0;
        let mut logs = String::new();
        loop {
            let log = self.call("session_logs", json!({"session_id":id,"after":after}));
            for entry in log["entries"].as_array().unwrap() {
                after = entry["sequence"].as_u64().unwrap();
                logs.push_str(entry["text"].as_str().unwrap());
            }
            let sessions = self.call("list_sessions", Value::Null);
            let state = sessions
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == id)
                .unwrap();
            if state["state"] == "exited" || state["state"] == "failed" {
                let log = self.call("session_logs", json!({"session_id":id,"after":after}));
                for entry in log["entries"].as_array().unwrap() {
                    logs.push_str(entry["text"].as_str().unwrap());
                }
                println!("Session result: {state}");
                for line in logs.lines().filter(|l| {
                    l.contains("CELLAR_D3D9")
                        || l.contains("DXVK")
                        || l.to_ascii_lowercase().contains("d3d9.dll")
                }) {
                    println!("{line}");
                }
                assert_eq!(state["state"], "exited", "{state} {logs}");
                assert_eq!(state["exit_code"], 7, "{logs}");
                assert!(logs.contains("CELLAR_D3D9_LOADED"), "{logs}");
                return logs;
            }
            assert!(Instant::now() < end, "session timeout {state} {logs}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn close(self) {
        let Self {
            mut child,
            input,
            output: _,
            id: _,
        } = self;
        drop(input);
        assert!(child.wait().unwrap().success());
    }
}
fn targets(prefix: &Path) -> Vec<PathBuf> {
    ["system32", "syswow64"]
        .iter()
        .flat_map(|arch| {
            DLLS.iter()
                .map(move |name| prefix.join("drive_c/windows").join(arch).join(name))
        })
        .collect()
}
fn fingerprint(path: &Path) -> String {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return "missing".into(),
        Err(e) => panic!("{e}"),
    };
    if meta.file_type().is_symlink() {
        return format!("link:{:?}", fs::read_link(path).unwrap());
    }
    format!(
        "file:{}:{:x}",
        meta.permissions().mode() & 0o777,
        Sha256::digest(fs::read(path).unwrap())
    )
}
fn check_payload(paths: &[PathBuf], installed: &Value) {
    let root = Path::new(installed["payload_path"].as_str().unwrap());
    let integrity: Value = serde_json::from_slice(
        &fs::read(root.parent().unwrap().join("dxvk-integrity.json")).unwrap(),
    )
    .unwrap();
    for (target, index) in paths.iter().zip(integrity["files"].as_array().unwrap()) {
        assert_eq!(
            format!("{:x}", Sha256::digest(fs::read(target).unwrap())),
            index["sha256"]
        );
    }
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert_eq!(
        args.len(),
        9,
        "usage: linux_dxvk_switch_smoke CORE EXE DATA ENV_NAME MANIFEST1 ARCHIVE1 MANIFEST2 ARCHIVE2"
    );
    let mut c = Client::new(&args[1], &args[3]);
    let envs = c.call("list_environments", Value::Null);
    let env = envs
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == args[4])
        .expect("initialized disposable environment")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let runtime = c.call("list_runtimes", Value::Null)[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let paths = targets(
        &Path::new(&args[3])
            .join("environments")
            .join(&env)
            .join("prefix"),
    );
    let baseline = paths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>();
    let mut previous = None;
    for pair in [(5, 6), (7, 8)] {
        let manifest: Value = serde_json::from_slice(&fs::read(&args[pair.0]).unwrap()).unwrap();
        let installed = c.install(manifest.clone(), &args[pair.1]);
        let selected = c.call(
            "select_dxvk",
            json!({"environment_id":env,"key":manifest["key"]}),
        );
        assert_eq!(
            selected["dxvk"]["artifact_sha256"],
            manifest["artifact"]["sha256"]
        );
        let logs = c.run(&env, &runtime, &args[2]);
        let native = logs.lines().any(|l| {
            let l = l.to_ascii_lowercase();
            l.contains("d3d9.dll") && l.contains("native")
        });
        assert!(native, "DXVK native D3D9 loader not observed");
        check_payload(&paths, &installed);
        let fingerprint = paths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>();
        if let Some(first) = previous.take() {
            assert_ne!(fingerprint, first, "Versions should differ");
        }
        previous = Some(fingerprint);
        println!(
            "DXVK {} selected and native DLL loaded",
            manifest["key"]["version"]
        );
    }
    let selected = c.call("select_dxvk", json!({"environment_id":env,"key":null}));
    assert!(selected["dxvk"].is_null());
    let logs = c.run(&env, &runtime, &args[2]);
    assert!(
        logs.lines().any(|l| {
            let l = l.to_ascii_lowercase();
            l.contains("d3d9.dll") && l.contains("builtin")
        }),
        "builtin not observed"
    );
    assert_eq!(
        paths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>(),
        baseline,
        "rollback must restore exact original bytes, modes and link targets"
    );
    c.close();
    println!("REAL_DXVK_SWITCH_ROLLBACK_PASS");
}
