// SPDX-License-Identifier: GPL-3.0-only
//! Test real official DXVK/VKD3D versions on one disposable initialized
//! Wine prefix; never use a personal environment.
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
    fn new(core: &str, root: &str) -> Self {
        let mut child = Command::new(core)
            .args(["--data-dir", root])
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
    fn install(&mut self, key: &Value, archive: &Path) -> Value {
        let task = self.call(
            "install_component",
            json!({"key":key,"local_archive":archive}),
        );
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            let a = self.call("list_install_tasks", Value::Null);
            let t = a
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == task["id"])
                .unwrap();
            if t["status"] == "succeeded" {
                return t["installed"].clone();
            }
            assert_ne!(t["status"], "failed", "{t}");
            assert!(Instant::now() < deadline, "{t}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    fn launch(&mut self, env: &Value, runtime: &Value, exe: &str) -> String {
        let sid=self.call("start_session",json!({"environment_id":env,"runtime_id":runtime,"executable":exe,"arguments":[],"display":"x11","wine_debug":"-all,+loaddll"}))["id"].clone();
        let deadline = Instant::now() + Duration::from_secs(300);
        let mut logs = String::new();
        let mut after = 0;
        loop {
            let a = self.call("session_logs", json!({"session_id":sid,"after":after}));
            for e in a["entries"].as_array().unwrap() {
                after = e["sequence"].as_u64().unwrap();
                logs.push_str(e["text"].as_str().unwrap());
            }
            let states = self.call("list_sessions", Value::Null);
            let s = states
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == sid)
                .unwrap();
            if ["exited", "failed", "interrupted"].contains(&s["state"].as_str().unwrap()) {
                let a = self.call("session_logs", json!({"session_id":sid,"after":after}));
                for e in a["entries"].as_array().unwrap() {
                    logs.push_str(e["text"].as_str().unwrap());
                }
                assert_eq!(s["state"], "exited", "{s} {logs}");
                assert_eq!(s["exit_code"], 7, "{s} {logs}");
                return logs;
            }
            assert!(Instant::now() < deadline, "{s}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    fn close(self) {
        drop(self.input);
        assert!(self.child.wait_with_output().unwrap().status.success());
    }
}
fn fingerprint(p: &Path) -> String {
    match fs::symlink_metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "missing".into(),
        Err(e) => panic!("{e}"),
        Ok(m) if m.is_symlink() => format!("symlink:{:?}", fs::read_link(p).unwrap()),
        Ok(m) => format!(
            "{:o}:{:x}",
            m.permissions().mode() & 0o777,
            Sha256::digest(fs::read(p).unwrap())
        ),
    }
}
fn files(prefix: &Path, dlls: &[&str]) -> Vec<PathBuf> {
    ["system32", "syswow64"]
        .iter()
        .flat_map(|arch| {
            dlls.iter()
                .map(move |file| prefix.join("drive_c/windows").join(arch).join(file))
        })
        .collect()
}
fn verify(paths: &[PathBuf], installed: &Value, index_name: &str) {
    let path = Path::new(installed["payload_path"].as_str().unwrap());
    let index: Value =
        serde_json::from_slice(&fs::read(path.parent().unwrap().join(index_name)).unwrap())
            .unwrap();
    assert_eq!(paths.len(), index["files"].as_array().unwrap().len());
    for (p, e) in paths.iter().zip(index["files"].as_array().unwrap()) {
        assert_eq!(
            format!("{:x}", Sha256::digest(fs::read(p).unwrap())),
            e["sha256"]
        );
    }
}
fn native(logs: &str, dll: &str) -> bool {
    logs.lines().any(|l| {
        let l = l.to_ascii_lowercase();
        l.contains(dll) && l.contains("native")
    })
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    assert_eq!(
        a.len(),
        7,
        "usage: linux_catalog_matrix_smoke CORE DATA ENV_NAME ARCHIVE_DIR D3D9_EXE D3D12_EXE"
    );
    let mut c = Client::new(&a[1], &a[2]);
    let envs = c.call("list_environments", Value::Null);
    let env = envs
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == a[3])
        .unwrap()
        .clone();
    let id = env["id"].clone();
    let runner = env["managed_runtime_id"].clone();
    assert!(
        env["dxvk"].is_null() && env["vkd3d"].is_null() && env["nvapi"].is_null(),
        "Start with restored disposable prefix"
    );
    let prefix = Path::new(&a[2])
        .join("environments")
        .join(id.as_str().unwrap())
        .join("prefix");
    let dxfiles = files(
        &prefix,
        &[
            "d3d8.dll",
            "d3d9.dll",
            "d3d10core.dll",
            "d3d11.dll",
            "dxgi.dll",
        ],
    );
    let vkfiles = files(&prefix, &["d3d12.dll", "d3d12core.dll"]);
    let base = dxfiles
        .iter()
        .chain(&vkfiles)
        .map(|p| fingerprint(p))
        .collect::<Vec<_>>();
    let catalog = c.call("list_components", Value::Null);
    let key = |name: &str, version: &str| {
        catalog
            .as_array()
            .unwrap()
            .iter()
            .find(|v| {
                v["manifest"]["key"]["id"] == name && v["manifest"]["key"]["version"] == version
            })
            .unwrap()["manifest"]["key"]
            .clone()
    };
    let mut versions = vec![];
    for version in ["2.6.2", "3.1.1", "3.2.1"] {
        let dx = key("dxvk", version);
        let installed = c.install(
            &dx,
            &Path::new(&a[4]).join(format!("dxvk-{version}.tar.gz")),
        );
        let selected = c.call(
            "select_graphics_stack",
            json!({"environment_id":id,"dxvk_key":dx,"vkd3d_key":null,"nvapi_key":null}),
        );
        assert_eq!(selected["dxvk"]["key"]["version"], version);
        let logs = c.launch(&id, &runner, &a[5]);
        assert!(native(&logs, "d3d9.dll"), "{logs}");
        assert!(logs.contains("CELLAR_D3D9_LOADED"));
        verify(&dxfiles, &installed, "dxvk-integrity.json");
        let report = logs
            .lines()
            .filter(|l| {
                l.contains("CELLAR_D3D9_ADAPTERS") || l.contains("CELLAR_D3D9_CREATE_UNAVAILABLE")
            })
            .collect::<Vec<_>>();
        println!("REAL_DXVK_CATALOG_VERSION_PASS {version} {report:?}");
        versions.push(dx);
    }
    let vk = key("vkd3d-proton", "3.1");
    let installed = c.install(&vk, &Path::new(&a[4]).join("vkd3d-proton-3.1.tar.zst"));
    c.call(
        "select_graphics_stack",
        json!({"environment_id":id,"dxvk_key":versions[2],"vkd3d_key":vk,"nvapi_key":null}),
    );
    let logs = c.launch(&id, &runner, &a[6]);
    assert!(
        native(&logs, "d3d12.dll") && native(&logs, "d3d12core.dll"),
        "{logs}"
    );
    assert!(logs.contains("D3D12_NATIVE_MODULES_LOADED"));
    verify(&vkfiles, &installed, "vkd3d-integrity.json");
    println!(
        "REAL_VKD3D_CATALOG_VERSION_PASS 3.1 {:?}",
        logs.lines()
            .filter(|l| l.contains("D3D12_CREATE_HRESULT") || l.contains("D3D12_DEVICE_"))
            .collect::<Vec<_>>()
    );
    c.call(
        "select_graphics_stack",
        json!({"environment_id":id,"dxvk_key":null,"vkd3d_key":null,"nvapi_key":null}),
    );
    let logs = c.launch(&id, &runner, &a[5]);
    assert!(
        logs.lines()
            .any(|l| l.contains("d3d9.dll") && l.contains("builtin"))
    );
    assert_eq!(
        dxfiles
            .iter()
            .chain(&vkfiles)
            .map(|p| fingerprint(p))
            .collect::<Vec<_>>(),
        base
    );
    for key in versions.into_iter().chain([vk]) {
        c.call("remove_component", json!({"key":key}));
    }
    println!("REAL_CATALOG_GRAPHICS_RESTORE_PASS");
    c.close();
}
