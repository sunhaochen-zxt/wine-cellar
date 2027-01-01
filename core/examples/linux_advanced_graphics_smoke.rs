// SPDX-License-Identifier: GPL-3.0-only
//! Real concurrent Wine DLL policies and explicitly selected user hooks.
//! This test mutates a named disposable managed prefix only.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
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
    fn call(&mut self, m: &str, p: Value) -> Value {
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
    fn install(&mut self, key: &Value, p: &Path) {
        let catalog = self.call("list_components", Value::Null);
        if catalog
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["manifest"]["key"] == *key && e["installed"] == true)
        {
            return;
        }
        let id = self.call("install_component", json!({"key":key,"local_archive":p}))["id"].clone();
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            let a = self.call("list_install_tasks", Value::Null);
            let t = a
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["id"] == id)
                .unwrap();
            if t["status"] == "succeeded" {
                return;
            }
            assert_ne!(t["status"], "failed", "{t}");
            assert!(Instant::now() < end, "{t}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    fn start(
        &mut self,
        env: &Value,
        runtime: &Value,
        exe: &str,
        args: Value,
        settings: Value,
    ) -> Value {
        self.call("start_session",json!({"environment_id":env,"runtime_id":runtime,"executable":exe,"arguments":args,"display":"x11","wine_debug":"-all,+loaddll","launch_settings":settings}))["id"].clone()
    }
    fn logs(&mut self, id: &Value) -> String {
        self.call("session_logs", json!({"session_id":id,"after":0}))["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["text"].as_str().unwrap())
            .collect()
    }
    fn state(&mut self, id: &Value) -> Value {
        self.call("list_sessions", Value::Null)
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == *id)
            .unwrap()
            .clone()
    }
    fn wait_ready(&mut self, id: &Value) -> String {
        let end = Instant::now() + Duration::from_secs(90);
        loop {
            let logs = self.logs(id);
            if logs.contains("CELLAR_POLICY_READY") {
                return logs;
            }
            let s = self.state(id);
            assert!(
                !["failed", "exited", "interrupted"].contains(&s["state"].as_str().unwrap()),
                "{s} {logs}"
            );
            assert!(Instant::now() < end, "{s} {logs}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn wait_done(&mut self, id: &Value) -> String {
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            let s = self.state(id);
            if ["failed", "exited", "interrupted"].contains(&s["state"].as_str().unwrap()) {
                let logs = self.logs(id);
                assert_eq!(s["state"], "exited", "{s} {logs}");
                assert_eq!(s["exit_code"], 0, "{s} {logs}");
                assert!(logs.contains("CELLAR_POLICY_EXIT"), "{logs}");
                return logs;
            }
            assert!(Instant::now() < end, "{s}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn close(self) {
        drop(self.input);
        assert!(self.child.wait_with_output().unwrap().status.success());
    }
}
fn mode(log: &str, dll: &str, kind: &str) -> bool {
    log.lines().any(|l| {
        let lower = l.to_ascii_lowercase();
        lower.contains(dll)
            && lower.contains(kind)
            && (lower.contains("build_module loaded ") || lower.contains("loaded module"))
            && !lower.contains("unloaded module")
    })
}
fn fingerprint(p: &Path) -> String {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_symlink() => format!("link:{:?}", fs::read_link(p).unwrap()),
        Ok(_) => format!("{:x}", Sha256::digest(fs::read(p).unwrap())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "missing".into(),
        Err(e) => panic!("{e}"),
    }
}
fn files(prefix: &Path) -> Vec<PathBuf> {
    ["system32", "syswow64"]
        .iter()
        .flat_map(|arch| {
            [
                "d3d9.dll",
                "d3d11.dll",
                "dxgi.dll",
                "d3d12.dll",
                "d3d12core.dll",
                "nvapi64.dll",
                "nvapi.dll",
                "nvofapi64.dll",
            ]
            .iter()
            .map(move |dll| prefix.join("drive_c/windows").join(arch).join(dll))
        })
        .collect()
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    assert_eq!(
        a.len(),
        8,
        "usage: linux_advanced_graphics_smoke CORE DATA ENV ARCHIVES EXE HOOK WRAPPER"
    );
    let mut c = Client::new(&a[1], &a[2]);
    let env = c
        .call("list_environments", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == a[3])
        .unwrap()
        .clone();
    let id = env["id"].clone();
    let runtime = env["managed_runtime_id"].clone();
    let prefix = Path::new(&a[2])
        .join("environments")
        .join(id.as_str().unwrap())
        .join("prefix");
    // A previous disposable smoke may have interrupted the supervisor.
    // Never adopt/kill a live server; recovery verifies a genuinely idle
    // server and graphics restoration runs through the normal supervisor.
    let diagnostics = c.call("prefix_diagnostics", json!({"environment_id":id}));
    if diagnostics["status"] == "recovery_required" {
        c.call("verify_prefix_recovery", json!({"environment_id":id}));
    }
    if !env["dxvk"].is_null() || !env["vkd3d"].is_null() || !env["nvapi"].is_null() {
        c.call(
            "select_graphics_stack",
            json!({"environment_id":id,"dxvk_key":null,"vkd3d_key":null,"nvapi_key":null}),
        );
        let restored = c.start(&id, &runtime, &a[5], json!([]), json!({}));
        c.wait_done(&restored);
    }
    let tracked = files(&prefix);
    let baseline = tracked.iter().map(|p| fingerprint(p)).collect::<Vec<_>>();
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
    let dx = key("dxvk", "3.1");
    let vk = key("vkd3d-proton", "3.1");
    let nv = key("dxvk-nvapi", "0.9.3");
    let archives = Path::new(&a[4]);
    c.install(&dx, &archives.join("dxvk-3.1.tar.gz"));
    c.install(&vk, &archives.join("vkd3d-proton-3.1.tar.zst"));
    c.install(&nv, &archives.join("dxvk-nvapi-v0.9.3.tar.gz"));
    c.call(
        "select_graphics_stack",
        json!({"environment_id":id,"dxvk_key":dx,"vkd3d_key":vk,"nvapi_key":nv}),
    );
    let marker = prefix.join("drive_c/cellar-graphics-release");
    let _ = fs::remove_file(&marker);
    let hooklog = Path::new(&a[2]).join("advanced-hooks.log");
    let _ = fs::remove_file(&hooklog);
    let literal = "literal;$(not executed)";
    let settings = json!({"dxvk_frame_rate":60,"wrapper":{"kind":"command","executable":a[7],"arguments":[hooklog,literal]},"pre_launch":{"kind":"command","executable":a[6],"arguments":[hooklog,"pre",literal]},"post_launch":{"kind":"command","executable":a[6],"arguments":[hooklog,"post",literal]}});
    let first = c.start(&id, &runtime, &a[5], json!(["hold"]), settings);
    let logs = c.wait_ready(&first);
    for dll in [
        "d3d9.dll",
        "d3d11.dll",
        "dxgi.dll",
        "d3d12.dll",
        "nvapi64.dll",
    ] {
        assert!(mode(&logs, dll, "native"), "Native {dll}: {logs}");
    }
    assert!(logs.contains("maxFrameRate = 60"), "{logs}");
    let before = tracked.iter().map(|p| fingerprint(p)).collect::<Vec<_>>();
    let second = c.start(
        &id,
        &runtime,
        &a[5],
        json!([]),
        json!({"disable_dxvk":true,"disable_vkd3d":true,"disable_nvapi":true}),
    );
    let secondlog = c.wait_done(&second);
    for dll in ["d3d9.dll", "d3d11.dll", "dxgi.dll", "d3d12.dll"] {
        assert!(
            mode(&secondlog, dll, "builtin"),
            "Builtin {dll}: {secondlog}"
        );
        assert!(
            !mode(&secondlog, dll, "native"),
            "Unexpected native {dll}: {secondlog}"
        );
    }
    assert!(!mode(&secondlog, "nvapi64.dll", "native"), "{secondlog}");
    assert_eq!(c.state(&first)["state"], "running");
    assert_eq!(
        tracked.iter().map(|p| fingerprint(p)).collect::<Vec<_>>(),
        before
    );
    fs::write(&marker, b"release").unwrap();
    c.wait_done(&first);
    fs::remove_file(&marker).unwrap();
    let hooks = fs::read_to_string(&hooklog).unwrap();
    let lines: Vec<&str> = hooks.lines().collect();
    assert_eq!(lines.len(), 3, "{hooks}");
    assert!(lines[0].starts_with(&format!("pre|{literal}|")));
    assert_eq!(lines[1], format!("wrapper|{literal}"));
    assert!(lines[2].starts_with(&format!("post|{literal}|")));
    println!("REAL_HOST_HOOK_WRAPPER_LITERAL_PASS");
    let third = c.start(&id, &runtime, &a[5], json!([]), json!({}));
    let logs = c.wait_done(&third);
    assert!(mode(&logs, "d3d9.dll", "native"), "{logs}");
    assert!(mode(&logs, "nvapi64.dll", "native"), "{logs}");
    assert_eq!(
        tracked.iter().map(|p| fingerprint(p)).collect::<Vec<_>>(),
        before
    );
    c.call(
        "select_graphics_stack",
        json!({"environment_id":id,"dxvk_key":null,"vkd3d_key":null,"nvapi_key":null}),
    );
    let last = c.start(&id, &runtime, &a[5], json!([]), json!({}));
    c.wait_done(&last);
    assert_eq!(
        tracked.iter().map(|p| fingerprint(p)).collect::<Vec<_>>(),
        baseline
    );
    println!("REAL_CONCURRENT_GRAPHICS_POLICY_RESTORE_PASS");
    c.close();
}
