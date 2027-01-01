// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in real Wine/VKD3D and direct runner switching test in a disposable initialized prefix.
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
        let end = Instant::now() + Duration::from_secs(180);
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
        let session=self.call("start_session",json!({"environment_id":env,"runtime_id":runtime,"executable":exe,"arguments":[],"display":"x11","wine_debug":"-all,+loaddll"}));
        let id = session["id"].as_str().unwrap();
        let end = Instant::now() + Duration::from_secs(240);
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
                    l.contains("D3D12")
                        || l.contains("vkd3d")
                        || l.to_ascii_lowercase().contains("d3d12")
                }) {
                    println!("{line}");
                }
                assert_eq!(state["state"], "exited", "{state} {logs}");
                assert_eq!(state["exit_code"], 7, "{logs}");
                assert!(logs.contains("D3D12_NATIVE_MODULES_LOADED"), "{logs}");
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
fn targets(prefix: &Path, dlls: &[&str]) -> Vec<PathBuf> {
    ["system32", "syswow64"]
        .iter()
        .flat_map(|arch| {
            dlls.iter()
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
fn check_payload(paths: &[PathBuf], installed: &Value, index_file: &str) {
    let root = Path::new(installed["payload_path"].as_str().unwrap());
    let integrity: Value =
        serde_json::from_slice(&fs::read(root.parent().unwrap().join(index_file)).unwrap())
            .unwrap();
    for (target, index) in paths.iter().zip(integrity["files"].as_array().unwrap()) {
        assert_eq!(
            format!("{:x}", Sha256::digest(fs::read(target).unwrap())),
            index["sha256"]
        );
    }
}

fn launch_saved(c: &mut Client, app: &Value, runner: &str) {
    let session = c.call("launch_application", json!({"application_id":app["id"]}));
    let end = Instant::now() + Duration::from_secs(240);
    loop {
        let sessions = c.call("list_sessions", Value::Null);
        let state = sessions
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == session["id"])
            .unwrap();
        if state["state"] == "exited" || state["state"] == "failed" {
            let logs = c.call(
                "session_logs",
                json!({"session_id":session["id"],"after":0}),
            );
            println!("saved app {state} {logs}");
            assert_eq!(state["state"], "exited");
            assert_eq!(state["exit_code"], 0);
            assert_eq!(state["runtime_id"], runner);
            assert!(logs.to_string().contains("ORIGINAL_VERSION_DATA"));
            break;
        }
        assert!(Instant::now() < end, "{state}");
        std::thread::sleep(Duration::from_millis(200));
    }
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert_eq!(
        args.len(),
        10,
        "usage: linux_vkd3d_smoke CORE EXE DATA DXVK_MANIFEST DXVK_ARCHIVE VKD3D1_MANIFEST ARCHIVE1 VKD3D2_MANIFEST ARCHIVE2"
    );
    let mut c = Client::new(&args[1], &args[3]);
    let env = c
        .call("list_environments", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "Managed migration smoke")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let runners = c.call("list_runtimes", Value::Null);
    let [old, new] = ["Wine 10.0 (WoW64)", "Wine 11.0 (WoW64)"].map(|name| {
        runners
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    let snapshots = c.call("list_snapshots", json!({"environment_id":env}));
    let prefix = Path::new(&args[3])
        .join("environments")
        .join(&env)
        .join("prefix");
    let registry = fs::read(prefix.join("system.reg")).unwrap();
    let changed = c.call(
        "switch_runner",
        json!({"environment_id":env,"runtime_id":new}),
    );
    assert_eq!(changed["managed_runtime_id"], new);
    assert_eq!(fs::read(prefix.join("system.reg")).unwrap(), registry);
    assert_eq!(
        c.call("list_snapshots", json!({"environment_id":env})),
        snapshots
    );
    let app = c
        .call("list_applications", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "Saved app")
        .unwrap()
        .clone();
    launch_saved(&mut c, &app, &new);
    println!("DIRECT_RUNNER_SWITCH_NO_SNAPSHOT_PASS");
    let paths = targets(&prefix, &DLLS);
    let vkpaths = targets(&prefix, &["d3d12.dll", "d3d12core.dll"]);
    let before = paths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>();
    let vkbefore = vkpaths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>();
    let dxmanifest: Value = serde_json::from_slice(&fs::read(&args[4]).unwrap()).unwrap();
    let dx = c.install(dxmanifest.clone(), &args[5]);
    for pair in [(6, 7), (8, 9)] {
        let vk: Value = serde_json::from_slice(&fs::read(&args[pair.0]).unwrap()).unwrap();
        let installed = c.install(vk.clone(), &args[pair.1]);
        c.call(
            "select_graphics",
            json!({"environment_id":env,"dxvk_key":dxmanifest["key"],"vkd3d_key":vk["key"]}),
        );
        let logs = c.run(&env, &new, &args[2]);
        for dll in ["d3d12.dll", "d3d12core.dll"] {
            assert!(
                logs.lines().any(|l| {
                    let l = l.to_ascii_lowercase();
                    l.contains(dll) && l.contains("native")
                }),
                "Native {dll} not observed"
            );
        }
        check_payload(&paths, &dx, "dxvk-integrity.json");
        check_payload(&vkpaths, &installed, "vkd3d-integrity.json");
        println!("VKD3D_NATIVE_VERSION_PASS {}", vk["key"]["version"]);
    }
    c.call("select_vkd3d", json!({"environment_id":env,"key":null}));
    launch_saved(&mut c, &app, &new);
    assert_eq!(
        vkpaths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>(),
        vkbefore
    );
    check_payload(&paths, &dx, "dxvk-integrity.json");
    c.call(
        "select_graphics",
        json!({"environment_id":env,"dxvk_key":null,"vkd3d_key":null}),
    );
    launch_saved(&mut c, &app, &new);
    assert_eq!(
        paths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>(),
        before
    );
    assert_eq!(
        c.call("list_snapshots", json!({"environment_id":env})),
        snapshots
    );
    c.call(
        "switch_runner",
        json!({"environment_id":env,"runtime_id":old}),
    );
    launch_saved(&mut c, &app, &old);
    assert_eq!(
        c.call("list_snapshots", json!({"environment_id":env})),
        snapshots
    );
    c.close();
    println!("REAL_VKD3D_AND_DIRECT_RUNNER_SWITCH_PASS");
}
