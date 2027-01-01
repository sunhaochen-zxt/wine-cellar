// SPDX-License-Identifier: GPL-3.0-only
//! Actual NVAPI DLL load and independent graphics restoration smoke.
//! Requires a disposable data directory with verified Wine 10.0 installed and X11.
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

fn fingerprint(path: &Path) -> String {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "missing".into(),
        Err(e) => panic!("{e}"),
        Ok(m) if m.file_type().is_symlink() => format!("link:{:?}", fs::read_link(path).unwrap()),
        Ok(m) => format!(
            "{:o}:{:x}",
            m.permissions().mode() & 0o777,
            Sha256::digest(fs::read(path).unwrap())
        ),
    }
}
fn install(c: &mut Client, key: &Value, archive: &str) -> Value {
    let task = c.ok(
        "install_component",
        json!({"key":key,"local_archive":archive}),
    );
    let end = Instant::now() + Duration::from_secs(300);
    loop {
        let t = c
            .ok("list_install_tasks", Value::Null)
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == task["id"])
            .unwrap()
            .clone();
        if t["status"] == "succeeded" {
            return t["installed"].clone();
        }
        assert_ne!(t["status"], "failed", "{t}");
        assert!(Instant::now() < end, "{t}");
        std::thread::sleep(Duration::from_millis(200));
    }
}
fn check_payload(paths: &[PathBuf], installed: &Value, index_name: &str) {
    let payload = Path::new(installed["payload_path"].as_str().unwrap());
    let index: Value =
        serde_json::from_slice(&fs::read(payload.parent().unwrap().join(index_name)).unwrap())
            .unwrap();
    assert_eq!(index["files"].as_array().unwrap().len(), paths.len());
    for (path, entry) in paths.iter().zip(index["files"].as_array().unwrap()) {
        assert_eq!(
            format!("{:x}", Sha256::digest(fs::read(path).unwrap())),
            entry["sha256"]
        );
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        6,
        "usage: linux_nvapi_smoke CORE DATA_DIR PROBE_EXE DXVK_ARCHIVE NVAPI_ARCHIVE"
    );
    let mut c = Client::new(&args[1], &args[2]);
    let runtime = c
        .ok("list_runtimes", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Wine 10.0 (WoW64)")
        .unwrap()
        .clone();
    let env = c.ok(
        "create_environment",
        json!({"name":"NVAPI smoke","template":"custom"}),
    )["id"]
        .clone();
    let cmd = Path::new(runtime["executable"].as_str().unwrap())
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib/wine/x86_64-windows/cmd.exe");
    let run_cmd = |c: &mut Client| {
        let id=c.ok("start_session",json!({"environment_id":env,"runtime_id":runtime["id"],"executable":cmd,"arguments":["/c","echo","RESTORE_OK"],"display":"x11","wine_debug":"-all"}))["id"].clone();
        let state = c.wait(&id, &["exited", "failed"]);
        assert_eq!(state["state"], "exited", "{state}");
        assert_eq!(state["exit_code"], 0);
        assert!(c.logs(&id).contains("RESTORE_OK"));
    };
    run_cmd(&mut c);
    let prefix = Path::new(&args[2])
        .join("environments")
        .join(env.as_str().unwrap())
        .join("prefix/drive_c/windows");
    let nvpaths = [
        prefix.join("system32/nvapi64.dll"),
        prefix.join("system32/nvofapi64.dll"),
        prefix.join("syswow64/nvapi.dll"),
    ];
    let before = nvpaths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>();
    let dxpaths = ["system32", "syswow64"]
        .iter()
        .flat_map(|arch| {
            [
                "d3d8.dll",
                "d3d9.dll",
                "d3d10core.dll",
                "d3d11.dll",
                "dxgi.dll",
            ]
            .map(|name| prefix.join(arch).join(name))
        })
        .collect::<Vec<_>>();
    let dxbefore = dxpaths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>();
    let catalog = c.ok("list_components", Value::Null);
    let key = |name: &str, version: &str| {
        catalog
            .as_array()
            .unwrap()
            .iter()
            .find(|e| {
                e["manifest"]["key"]["id"] == name && e["manifest"]["key"]["version"] == version
            })
            .unwrap()["manifest"]["key"]
            .clone()
    };
    let dx = key("dxvk", "3.1");
    let nv = key("dxvk-nvapi", "0.9.3");
    let dxinstalled = install(&mut c, &dx, &args[4]);
    let nvinstalled = install(&mut c, &nv, &args[5]);
    c.ok(
        "select_graphics_stack",
        json!({"environment_id":env,"dxvk_key":dx,"vkd3d_key":null,"nvapi_key":nv}),
    );
    let id=c.ok("start_session",json!({"environment_id":env,"runtime_id":runtime["id"],"executable":args[3],"arguments":[],"display":"x11","wine_debug":"-all,+loaddll"}))["id"].clone();
    let state = c.wait(&id, &["exited", "failed"]);
    let logs = c.logs(&id);
    println!("NVAPI_PROBE_STATE {state}\n{logs}");
    assert_eq!(state["state"], "exited");
    assert_eq!(state["exit_code"], 0);
    assert!(logs.contains("NVAPI_NATIVE_DLL_AND_QUERY_ENTRY_OK"));
    assert!(
        logs.lines()
            .any(|l| l.to_ascii_lowercase().contains("nvapi64.dll") && l.contains("native"))
    );
    check_payload(&nvpaths, &nvinstalled, "nvapi-integrity.json");
    check_payload(&dxpaths, &dxinstalled, "dxvk-integrity.json");
    c.ok("select_nvapi", json!({"environment_id":env,"key":null}));
    run_cmd(&mut c);
    assert_eq!(
        nvpaths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>(),
        before
    );
    check_payload(&dxpaths, &dxinstalled, "dxvk-integrity.json");
    c.ok(
        "select_graphics_stack",
        json!({"environment_id":env,"dxvk_key":null,"vkd3d_key":null,"nvapi_key":null}),
    );
    run_cmd(&mut c);
    assert_eq!(
        dxpaths.iter().map(|p| fingerprint(p)).collect::<Vec<_>>(),
        dxbefore
    );
    assert!(
        c.ok("list_snapshots", json!({"environment_id":env}))
            .as_array()
            .unwrap()
            .is_empty()
    );
    println!("REAL_NVAPI_NATIVE_LOAD_RESTORE_PASS");
    c.close();
}
