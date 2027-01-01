// SPDX-License-Identifier: GPL-3.0-only
//! Actual IPC fixture for explicit local-only Wine archives.
#![cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Cursor, Write},
    os::unix::fs::{PermissionsExt, symlink},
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
    fn new(root: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"))
            .args(["--data-dir", root.to_str().unwrap()])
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
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], self.id);
        response
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let res = self.call(method, params);
        assert_eq!(res["status"], "ok", "{res}");
        res["result"].clone()
    }
    fn wait(&mut self, task: &Value) -> Value {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let tasks = self.ok("list_install_tasks", Value::Null);
            let state = tasks
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == task["id"])
                .unwrap();
            if ["succeeded", "failed", "cancelled"]
                .iter()
                .any(|s| state["status"] == *s)
            {
                return state.clone();
            }
            assert!(Instant::now() < end, "{state}");
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn runner_tar(root: &Path) -> Vec<u8> {
    let src = root.join("runner");
    fs::create_dir_all(src.join("bin")).unwrap();
    for n in ["wine", "wineserver"] {
        fs::copy("/bin/true", src.join("bin").join(n)).unwrap();
        fs::set_permissions(src.join("bin").join(n), fs::Permissions::from_mode(0o755)).unwrap();
    }
    for n in ["x86_64-unix", "x86_64-windows", "i386-windows"] {
        fs::create_dir_all(src.join("lib/wine").join(n)).unwrap();
        fs::write(src.join("lib/wine").join(n).join("fixture"), b"layout").unwrap();
    }
    let mut bytes = vec![];
    let mut tar = tar::Builder::new(&mut bytes);
    tar.append_dir_all("unbranded-wine", &src).unwrap();
    tar.finish().unwrap();
    drop(tar);
    bytes
}
fn unsafe_tar() -> Vec<u8> {
    let mut bytes = vec![];
    let mut tar = tar::Builder::new(&mut bytes);
    let mut h = tar::Header::new_ustar();
    h.set_size(3);
    h.set_mode(0o644);
    h.as_mut_bytes()[..9].copy_from_slice(b"../escape");
    h.set_cksum();
    tar.append(&h, Cursor::new(b"bad")).unwrap();
    tar.finish().unwrap();
    drop(tar);
    bytes
}
fn key(id: &str) -> Value {
    json!({"id":id,"version":"1","os":"linux","arch":"x86_64","abi":"glibc-wow64"})
}
fn request(path: &Path, id: &str) -> Value {
    json!({"path":path,"id":id,"version":"1","name":format!("Local {id}")})
}

#[test]
fn explicit_local_runner_pin_install_reverify_remove_and_reinstall() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("data");
    let tar = runner_tar(tmp.path());
    let archive = tmp.path().join("private-original-archive.tar.xz");
    let mut encoded = xz2::write::XzEncoder::new(Vec::new(), 1);
    encoded.write_all(&tar).unwrap();
    let bytes = encoded.finish().unwrap();
    fs::write(&archive, &bytes).unwrap();
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let mut c = Client::new(&root);
    let imported = c.ok("import_local_runner", request(&archive, "local-example"));
    let imported = c.wait(&imported);
    assert_eq!(imported["status"], "succeeded", "{imported}");
    let manifest = &imported["installed"]["manifest"];
    assert_eq!(manifest["key"], key("local-example"));
    assert_eq!(manifest["artifact"]["source"], "local");
    assert_eq!(manifest["artifact"]["sha256"], digest);
    assert_eq!(manifest["artifact"]["size_bytes"], bytes.len());
    assert_eq!(manifest["artifact"]["format"], "tar_xz");
    assert!(manifest.get("source_url").is_none());
    assert!(manifest["artifact"].get("url").is_none());
    // Local metadata cannot smuggle a file URL (or an HTTPS downloader URL)
    // into the local source type, nor omit its exact pinned size.
    for (id, url) in [
        ("bad-file-url", "file:///etc/passwd"),
        ("bad-https-url", "https://example.com/archive"),
    ] {
        let mut malformed = manifest.clone();
        malformed["key"]["id"] = json!(id);
        malformed["artifact"]["url"] = json!(url);
        assert_eq!(
            c.call("register_component", malformed)["error"]["code"],
            "invalid_manifest"
        );
    }
    let mut malformed = manifest.clone();
    malformed["key"]["id"] = json!("missing-pinned-size");
    malformed["artifact"]["size_bytes"] = Value::Null;
    assert_eq!(
        c.call("register_component", malformed)["error"]["code"],
        "invalid_manifest"
    );

    assert!(
        !fs::read_to_string(root.join("components/catalog.json"))
            .unwrap()
            .contains("private-original-archive")
    );
    let runtimes = c.ok("list_runtimes", Value::Null);
    assert!(
        runtimes
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["name"] == "Local local-example")
    );
    // Existing HTTPS entries retain their original schema and URL.
    let entries = c.ok("list_components", Value::Null);
    let remote = entries
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["manifest"]["key"]["id"] == "kron4ek-wine")
        .unwrap();
    assert!(
        remote["manifest"]["artifact"]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://")
    );
    assert!(remote["manifest"]["artifact"].get("source").is_none());
    let rejected = c.call("install_component", json!({"key":key("local-example")}));
    assert_eq!(rejected["error"]["code"], "local_archive_required");
    // Local reverify must check the selected bytes, even for an installed version.
    let mismatch = tmp.path().join("mismatch.tar.xz");
    let mut bad = bytes.clone();
    let middle = bad.len() / 2;
    bad[middle] ^= 0x01;
    fs::write(&mismatch, bad).unwrap();
    let rejected = c.ok(
        "install_component",
        json!({"key":key("local-example"),"local_archive":mismatch}),
    );
    assert_eq!(c.wait(&rejected)["error"]["code"], "checksum_mismatch");
    let collision = c.ok("import_local_runner", request(&mismatch, "local-example"));
    assert_eq!(c.wait(&collision)["error"]["code"], "immutable_version");
    let same = c.ok(
        "install_component",
        json!({"key":key("local-example"),"local_archive":archive}),
    );
    assert_eq!(c.wait(&same)["status"], "succeeded");
    // Removing a runner does not retain a path to its original source file.
    c.ok("remove_component", json!({"key":key("local-example")}));
    assert_eq!(
        c.call("install_component", json!({"key":key("local-example")}))["error"]["code"],
        "local_archive_required"
    );
    let renamed = tmp.path().join("new-filename.tar.xz");
    fs::rename(&archive, &renamed).unwrap();
    let reinstall = c.ok(
        "install_component",
        json!({"key":key("local-example"),"local_archive":renamed}),
    );
    assert_eq!(c.wait(&reinstall)["status"], "succeeded");
    drop(c);
    let mut restarted = Client::new(&root);
    assert!(
        restarted
            .ok("list_runtimes", Value::Null)
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["name"] == "Local local-example")
    );
}

#[test]
fn local_runner_all_supported_formats_and_reject_unsafe_sources() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("data");
    let tar = runner_tar(tmp.path());
    let mut c = Client::new(&root);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&tar).unwrap();
    let gz = gz.finish().unwrap();
    let zst = zstd::stream::encode_all(Cursor::new(&tar), 1).unwrap();
    for (id, suffix, contents) in [
        ("plain", "tar", &tar),
        ("gzip", "tar.gz", &gz),
        ("zstd", "tar.zst", &zst),
    ] {
        let path = tmp.path().join(format!("{id}.{suffix}"));
        fs::write(&path, contents).unwrap();
        let task = c.ok("import_local_runner", request(&path, id));
        assert_eq!(c.wait(&task)["status"], "succeeded");
    }
    let plain = tmp.path().join("plain.tar");
    let link = tmp.path().join("linked.tar");
    symlink(&plain, &link).unwrap();
    let fifo = tmp.path().join("pipe.tar");
    let cpath = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(cpath.as_ptr(), 0o600) }, 0);
    assert_eq!(
        c.call("import_local_runner", request(&fifo, "fifo"))["error"]["code"],
        "invalid_archive"
    );
    assert_eq!(
        c.call("import_local_runner", request(&link, "link"))["error"]["code"],
        "invalid_archive"
    );
    assert_eq!(
        c.call(
            "import_local_runner",
            request(Path::new("plain.tar"), "relative")
        )["error"]["code"],
        "invalid_archive"
    );
    assert_eq!(
        c.call("import_local_runner", request(&plain, "../bad"))["error"]["code"],
        "invalid_component_key"
    );
    let bad_suffix = tmp.path().join("wrong.zip");
    fs::write(&bad_suffix, &tar).unwrap();
    assert_eq!(
        c.call("import_local_runner", request(&bad_suffix, "suffix"))["error"]["code"],
        "invalid_archive"
    );
    let unsafe_path = tmp.path().join("unsafe.tar");
    fs::write(&unsafe_path, unsafe_tar()).unwrap();
    let task = c.ok("import_local_runner", request(&unsafe_path, "unsafe"));
    assert_eq!(c.wait(&task)["error"]["code"], "unsafe_archive");
    let entries = c.ok("list_components", Value::Null);
    assert!(
        !entries
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["manifest"]["key"]["id"] == "unsafe")
    );
    assert!(!root.join("escape").exists());
}

#[test]
fn local_multilib_is_detected_staged_but_host_readiness_is_separate() {
    use wine_cellar_core::component_store::ComponentManager;
    use wine_cellar_core::components::ComponentService;
    use wine_cellar_core::runner_integrity::{RunnerProfile, runtime_id};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("data");
    let _ = runner_tar(tmp.path());
    let src = tmp.path().join("runner");
    fs::create_dir_all(src.join("lib/wine/i386-unix")).unwrap();
    let mut elf32 = [0u8; 52];
    elf32[..7].copy_from_slice(b"\x7fELF\x01\x01\x01");
    elf32[16..20].copy_from_slice(&[3, 0, 3, 0]);
    // A library-only i386 tree is common even in older pure WoW64 packages.
    fs::write(src.join("lib/wine/i386-unix/ntdll.so"), elf32).unwrap();
    assert_eq!(
        wine_cellar_core::runner_integrity::detect_profile(&src).unwrap(),
        RunnerProfile::LinuxX86_64GlibcWow64
    );
    let loader = src.join("lib/wine/i386-unix/wine");
    fs::write(&loader, elf32).unwrap();
    fs::set_permissions(&loader, fs::Permissions::from_mode(0o755)).unwrap();
    let archive = tmp.path().join("multi.tar");
    let mut tar = tar::Builder::new(fs::File::create(&archive).unwrap());
    tar.append_dir_all("arbitrary", &src).unwrap();
    tar.finish().unwrap();
    drop(tar);
    let mut c = Client::new(&root);
    let task = c.ok(
        "import_local_runner",
        request(&archive, "unbranded-multilib"),
    );
    let state = c.wait(&task);
    assert_eq!(state["status"], "succeeded", "{state}");
    assert_eq!(state["key"]["abi"], "glibc-multilib");
    let entries = c.ok("list_components", Value::Null);
    let entry = entries
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["manifest"]["key"]["id"] == "unbranded-multilib")
        .unwrap();
    assert_eq!(entry["host_compatible"], true);
    assert_eq!(entry["installed"], true);
    let m = serde_json::from_value(entry["manifest"].clone()).unwrap();
    let id = runtime_id(&m).unwrap();
    let manager = ComponentManager::new(root);
    if RunnerProfile::LinuxX86_64GlibcMultilib
        .host_readiness()
        .is_err()
    {
        assert!(
            entry["host_dependency"]
                .as_str()
                .unwrap()
                .contains("/lib/ld-linux.so.2")
        );
        assert!(
            !c.ok("list_runtimes", Value::Null)
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["id"] == id)
        );
        assert_eq!(
            manager.resolve_runner(&id).unwrap_err().code,
            "runner_host_dependency"
        );
    } else {
        assert!(entry.get("host_dependency").is_none());
        assert!(manager.resolve_runner(&id).is_ok());
    }
    let mut mislabeled = m.clone();
    mislabeled.key.id = "mislabeled".into();
    mislabeled.key.abi = "glibc-wow64".into();
    c.ok(
        "register_component",
        serde_json::to_value(&mislabeled).unwrap(),
    );
    let task = c.ok(
        "install_component",
        json!({"key":mislabeled.key, "local_archive":archive}),
    );
    assert_eq!(c.wait(&task)["error"]["code"], "invalid_runner_layout");
}
