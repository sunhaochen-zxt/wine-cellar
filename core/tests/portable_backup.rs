// SPDX-License-Identifier: GPL-3.0-only
//! Portable archive roundtrip through the actual stdio IPC with fixture Wine.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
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
    fn new(root: &Path, bin: &Path) -> Self {
        Self::with_display(root, bin, None, None)
    }
    fn with_display(root: &Path, bin: &Path, wayland: Option<&str>, x11: Option<&str>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"));
        command
            .args(["--data-dir", root.to_str().unwrap()])
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if let Some(value) = wayland {
            command.env("WAYLAND_DISPLAY", value);
        }
        if let Some(value) = x11 {
            command.env("DISPLAY", value);
        }
        let mut child = command.spawn().unwrap();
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
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], self.id);
        value
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let response = self.call(method, params);
        assert_eq!(response["status"], "ok", "{response}");
        response["result"].clone()
    }
    fn env(&mut self, name: &str) -> String {
        self.ok(
            "create_environment",
            json!({"name":name,"template":"custom"}),
        )["id"]
            .as_str()
            .unwrap()
            .into()
    }
    fn start(&mut self, env: &str, exe: &Path, args: &[&str]) -> Value {
        self.call("start_session", json!({"environment_id":env,"runtime_id":"system-wine","executable":exe,"arguments":args,"wine_debug":"-all"}))
    }
    fn wait(&mut self, id: &str, states: &[&str]) -> Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let list = self.ok("list_sessions", Value::Null);
            let state = list
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == id)
                .unwrap()
                .clone();
            if states.iter().any(|s| state["state"] == *s) {
                return state;
            }
            assert!(Instant::now() < deadline, "Timed out: {state}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn executable(path: &Path, contents: &str) {
    fs::write(path, contents).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}
fn fixture(root: &Path) -> std::path::PathBuf {
    let bin = root.join("bin");
    fs::create_dir(&bin).unwrap();
    executable(
        &bin.join("wine"),
        r#"#!/bin/sh
case "${1:-}" in
 wineboot.exe)
  case "${2:-}" in
   --init) printf 'initialized\n'; : > "$WINEPREFIX/system.reg"; : > "$WINEPREFIX/user.reg";;
   --end-session) : > "$WINEPREFIX/stop";;
   *) exit 21;;
  esac;;
 *)
  shift
  printf 'argv=%s\n' "${1:-}"
  printf 'stderr fixture\n' >&2
  printf 'display=%s wayland=%s\n' "${DISPLAY:-unset}" "${WAYLAND_DISPLAY:-unset}"
  case "${1:-}" in
   hold) i=0; while [ "$i" -lt 70 ] && [ ! -e "$WINEPREFIX/stop" ]; do i=$((i+1)); sleep 0.1; done;;
   detached) : > "$WINEPREFIX/linger"; (sleep 2; rm -f "$WINEPREFIX/linger") </dev/null >/dev/null 2>&1 & ;;
   fail) exit 42;;
   flood) i=0; while [ "$i" -lt 300 ]; do printf '%4095s\n' "$i"; i=$((i+1)); done;;
  esac
  ;;
esac
"#,
    );
    executable(
        &bin.join("wineserver"),
        r#"#!/bin/sh
case "$1" in -w) if [ -e "$WINEPREFIX/foreign" ]; then sleep 10; fi; if [ -e "$WINEPREFIX/snapshot_slow" ]; then sleep 0.3; fi; while [ -e "$WINEPREFIX/linger" ] && [ ! -e "$WINEPREFIX/stop" ]; do sleep 0.05; done; rm -f "$WINEPREFIX/stop"; exit 0;; -k) : > "$WINEPREFIX/stop";; *) exit 12;; esac
"#,
    );
    bin
}
fn result_id(response: &Value) -> String {
    assert_eq!(response["status"], "ok", "{response}");
    response["result"]["id"].as_str().unwrap().into()
}
fn wait_backup(client: &mut Client, task: &Value) -> Value {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let tasks = client.ok("list_backup_tasks", Value::Null);
        let state = tasks
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == task["id"])
            .unwrap();
        if ["succeeded", "failed", "cancelled"]
            .iter()
            .any(|s| state["status"] == *s)
        {
            return state.clone();
        }
        assert!(Instant::now() < deadline, "backup timed out: {state}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
#[test]
fn portable_roundtrip_rebases_shortcuts_and_preserves_mapping_text() {
    use std::os::unix::fs::MetadataExt;
    let tmp = tempfile::tempdir().unwrap();
    let bin = fixture(tmp.path());
    let root = tmp.path().join("data");
    let mut c = Client::new(&root, &bin);
    let env = c.env("Original");
    let bootstrap = tmp.path().join("bootstrap.exe");
    fs::write(&bootstrap, b"MZ").unwrap();
    let session = result_id(&c.start(&env, &bootstrap, &[]));
    assert_eq!(c.wait(&session, &["exited", "failed"])["state"], "exited");
    // Group may still hold its lease while draining; wait for existing marker.
    let parent = root.join("environments").join(&env);
    let prefix = parent.join("prefix");
    let deadline = Instant::now() + Duration::from_secs(10);
    while parent.join(".session-active").exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(30));
    }
    fs::create_dir(prefix.join("drive_c")).unwrap();
    let exe = prefix.join("drive_c/program.exe");
    fs::write(&exe, b"MZ portable contents").unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o751)).unwrap();
    xattr::set(&exe, "user.cellar-test", b"attribute").unwrap();
    fs::hard_link(&exe, prefix.join("copy.exe")).unwrap();
    let external = tmp.path().join("outside");
    fs::create_dir(&external).unwrap();
    fs::write(external.join("secret"), b"external-not-included").unwrap();
    std::os::unix::fs::symlink(&external, prefix.join("external-map")).unwrap();
    std::os::unix::fs::symlink(&exe, prefix.join("absolute-internal")).unwrap();
    c.ok("set_launch_settings",json!({"environment_id":env,"sync":"runner_default","settings":{"working_directory":prefix.join("drive_c"),"environment":{"CELLAR_TEST":"portable"}}}));
    c.ok("register_application",json!({"name":"Program","launch":{"environment_id":env,"runtime_id":"system-wine","executable":exe,"launch_settings":{"working_directory":prefix.join("drive_c")},"arguments":["literal test"]}}));
    c.ok("register_application",json!({"name":"Host EXE","launch":{"environment_id":env,"runtime_id":"system-wine","executable":bootstrap}}));
    // The ordinary import route persists a discovered icon. Simulate that
    // catalog metadata here, including a malicious external/symlink icon.
    let icon = prefix.join("drive_c/portable.ico");
    fs::write(&icon, b"icon fixture").unwrap();
    let symlink_icon = prefix.join("drive_c/outside.ico");
    std::os::unix::fs::symlink(&bootstrap, &symlink_icon).unwrap();
    c.ok("register_application",json!({"name":"Outside icon","launch":{"environment_id":env,"runtime_id":"system-wine","executable":exe}}));
    c.ok("register_application",json!({"name":"Symlink icon","launch":{"environment_id":env,"runtime_id":"system-wine","executable":exe}}));
    let catalog_path = root.join("environments.json");
    let mut catalog: Value = serde_json::from_slice(&fs::read(&catalog_path).unwrap()).unwrap();
    for app in catalog["applications"].as_array_mut().unwrap() {
        let path = match app["name"].as_str().unwrap() {
            "Program" => &icon,
            "Outside icon" => &bootstrap,
            "Symlink icon" => &symlink_icon,
            _ => continue,
        };
        app["icon_path"] = json!(path);
        app["icon_index"] = json!(-101);
    }
    fs::write(&catalog_path, serde_json::to_vec(&catalog).unwrap()).unwrap();

    // Export a selected-but-not-yet-installed graphics lock and its staged
    // layer metadata. Portable backups intentionally retain exact identities
    // even if the target host needs to install the packages later.
    use wine_cellar_core::{
        components::{ComponentKey, LockedGraphics},
        contracts::StorageService,
        storage::JsonStorage,
    };
    let locked = |id: &str, version: &str| LockedGraphics {
        key: ComponentKey {
            id: id.into(),
            version: version.into(),
            os: "linux".into(),
            arch: "x86_64".into(),
            abi: "windows-pe".into(),
        },
        artifact_sha256: "a".repeat(64),
    };
    let nvapi = locked("dxvk-nvapi", "0.9.3");
    JsonStorage::new(root.clone())
        .set_graphics_stack(&env, Some(locked("dxvk", "3.1")), None, Some(nvapi.clone()))
        .unwrap();
    fs::create_dir(parent.join(".nvapi")).unwrap();
    fs::write(
        parent.join(".nvapi/state.json"),
        br#"{"serial":"","active":null}"#,
    )
    .unwrap();
    let backup = tmp.path().join("backup.cellar");
    let ignored_id = "a".repeat(64);
    c.ok(
        "ignore_discovered_program",
        json!({"environment_id":env,"program_id":ignored_id,"ignored":true}),
    );
    let exported = c.ok("export_backup", json!({"environment_id":env,"path":backup}));
    let exported = wait_backup(&mut c, &exported);
    assert_eq!(exported["status"], "succeeded", "{exported}");
    let original = fs::read(&backup).unwrap();
    assert!(
        !original
            .windows(b"external-not-included".len())
            .any(|w| w == b"external-not-included")
    );
    let task = c.ok("export_backup", json!({"environment_id":env,"path":backup}));
    assert_ne!(wait_backup(&mut c, &task)["status"], "succeeded");
    assert_eq!(fs::read(&backup).unwrap(), original);
    // Import into a separate data root to exercise portability rather than
    // a same-directory restore.
    let other_root = tmp.path().join("other-data");
    let mut other = Client::new(&other_root, &bin);
    let imported = other.ok("import_backup", json!({"path":backup,"name":"Restored"}));
    let imported = wait_backup(&mut other, &imported);
    assert_eq!(imported["status"], "succeeded", "{imported}");
    assert_eq!(
        imported["environment"]["ignored_programs"],
        json!([ignored_id])
    );
    let new = imported["environment_id"].as_str().unwrap();
    assert_ne!(new, &env);
    let new_prefix = other_root.join("environments").join(new).join("prefix");
    let restored = new_prefix.join("drive_c/program.exe");
    assert_eq!(fs::read(&restored).unwrap(), b"MZ portable contents");
    assert_eq!(fs::metadata(&restored).unwrap().mode() & 0o777, 0o751);
    assert_eq!(
        xattr::get(&restored, "user.cellar-test").unwrap(),
        Some(b"attribute".to_vec())
    );
    assert_eq!(
        fs::metadata(&restored).unwrap().ino(),
        fs::metadata(new_prefix.join("copy.exe")).unwrap().ino()
    );
    assert_eq!(
        fs::read_link(new_prefix.join("external-map")).unwrap(),
        external
    );
    assert_eq!(
        fs::read_link(new_prefix.join("absolute-internal")).unwrap(),
        restored
    );
    assert_eq!(
        fs::read(external.join("secret")).unwrap(),
        b"external-not-included"
    );
    let applications = other.ok("list_applications", Value::Null);
    assert_eq!(applications.as_array().unwrap().len(), 3);
    assert_eq!(applications[0]["launch"]["executable"], json!(restored));
    assert_eq!(
        applications[0]["icon_path"],
        json!(new_prefix.join("drive_c/portable.ico"))
    );
    assert_eq!(applications[0]["icon_index"], -101);
    for rejected in &applications.as_array().unwrap()[1..] {
        assert!(rejected["icon_path"].is_null());
        assert!(rejected["icon_index"].is_null());
    }

    assert_eq!(
        applications[0]["launch"]["launch_settings"]["working_directory"],
        json!(new_prefix.join("drive_c"))
    );
    let environments = other.ok("list_environments", Value::Null);
    assert_eq!(environments[0]["nvapi"], json!(nvapi));
    assert_eq!(
        fs::read(new_prefix.parent().unwrap().join(".nvapi/state.json")).unwrap(),
        br#"{"serial":"","active":null}"#
    );
    assert_eq!(
        environments[0]["launch_settings"]["working_directory"],
        json!(new_prefix.join("drive_c"))
    );
    assert_eq!(
        environments[0]["launch_settings"]["environment"]["CELLAR_TEST"],
        "portable"
    );
    let duplicate = other.ok("import_backup", json!({"path":backup,"name":"Restored"}));
    assert_eq!(
        wait_backup(&mut other, &duplicate)["error"]["code"],
        "duplicate_name"
    );
    assert_eq!(
        other
            .ok("list_environments", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Corrupt a file payload and ensure no catalog entry gets published.
    let mut damaged = original.clone();
    let at = damaged
        .windows(b"MZ portable contents".len())
        .position(|w| w == b"MZ portable contents")
        .unwrap();
    damaged[at] ^= 1;
    let corrupt = tmp.path().join("damaged.cellar");
    fs::write(&corrupt, damaged).unwrap();
    let corrupt = other.ok("import_backup", json!({"path":corrupt,"name":"Damaged"}));
    assert_eq!(
        wait_backup(&mut other, &corrupt)["error"]["code"],
        "backup_checksum_mismatch"
    );
    // A forged traversal entry is rejected before any extraction outside stage.
    let magic = b"WINECELLAR-BACKUP-V1\0".len();
    let header_len = u32::from_le_bytes(original[magic..magic + 4].try_into().unwrap()) as usize;
    let ptr = magic + 4 + header_len;
    let len = u32::from_le_bytes(original[ptr..ptr + 4].try_into().unwrap()) as usize;
    let mut entry: Value = serde_json::from_slice(&original[ptr + 4..ptr + 4 + len]).unwrap();
    entry["path"] = json!(b"../escape".to_vec());
    let entry = serde_json::to_vec(&entry).unwrap();
    let mut malicious = original[..ptr].to_vec();
    malicious.extend_from_slice(&(entry.len() as u32).to_le_bytes());
    malicious.extend_from_slice(&entry);
    malicious.extend_from_slice(&original[ptr + 4 + len..]);
    let bad = tmp.path().join("bad.cellar");
    fs::write(&bad, malicious).unwrap();
    let bad = other.ok("import_backup", json!({"path":bad,"name":"Traversal"}));
    assert_eq!(
        wait_backup(&mut other, &bad)["error"]["code"],
        "invalid_backup"
    );
    assert!(!other_root.join("escape").exists());
    assert_eq!(
        other
            .ok("list_environments", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

/// The legacy v1 manifest lacked NVAPI and optional host tool fields. The
/// frame stream, digests, and payload representation did not change in v2.
#[test]
fn portable_v1_manifest_without_new_optional_fields_imports() {
    use sha2::{Digest, Sha256};
    let tmp = tempfile::tempdir().unwrap();
    let bin = fixture(tmp.path());
    let root = tmp.path().join("data");
    let mut c = Client::new(&root, &bin);
    let env = c.env("Legacy");
    let fixture_exe = tmp.path().join("fixture.exe");
    fs::write(&fixture_exe, b"MZ").unwrap();
    let sid = result_id(&c.start(&env, &fixture_exe, &[]));
    assert_eq!(c.wait(&sid, &["exited", "failed"])["exit_code"], 0);
    let prefix = root.join("environments").join(&env).join("prefix");
    fs::write(prefix.join("save.txt"), b"portable-v1").unwrap();
    let current = tmp.path().join("current.cellar");
    let exported = c.ok(
        "export_backup",
        json!({"environment_id":env,"path":current}),
    );
    assert_eq!(wait_backup(&mut c, &exported)["status"], "succeeded");
    let data = fs::read(&current).unwrap();
    let magic = b"WINECELLAR-BACKUP-V1\0".len();
    let old_len = u32::from_le_bytes(data[magic..magic + 4].try_into().unwrap()) as usize;
    let start = magic + 4;
    let old_header = &data[start..start + old_len];
    let mut legacy: Value = serde_json::from_slice(old_header).unwrap();
    assert_eq!(legacy["schema_version"], 2);
    legacy["schema_version"] = json!(1);
    let environment = legacy["environment"].as_object_mut().unwrap();
    environment.remove("nvapi");
    let settings = environment["launch_settings"].as_object_mut().unwrap();
    settings.remove("mangohud");
    settings.remove("gamemode");
    let header = serde_json::to_vec(&legacy).unwrap();
    let old_digest = format!("{:x}", Sha256::digest(old_header));
    let new_digest = format!("{:x}", Sha256::digest(&header));
    let mut body = data[start + old_len..].to_vec();
    let occurrences: Vec<_> = body
        .windows(old_digest.len())
        .enumerate()
        .filter_map(|(i, window)| (window == old_digest.as_bytes()).then_some(i))
        .collect();
    assert_eq!(
        occurrences.len(),
        1,
        "legacy manifest digest must occur only in end frame"
    );
    let offset = occurrences[0];
    body[offset..offset + new_digest.len()].copy_from_slice(new_digest.as_bytes());
    let mut legacy_bytes = data[..magic].to_vec();
    legacy_bytes.extend_from_slice(&(header.len() as u32).to_le_bytes());
    legacy_bytes.extend_from_slice(&header);
    legacy_bytes.extend_from_slice(&body);
    let old_archive = tmp.path().join("legacy.cellar");
    fs::write(&old_archive, legacy_bytes).unwrap();

    let other_root = tmp.path().join("restored");
    let mut other = Client::new(&other_root, &bin);
    let task = other.ok(
        "import_backup",
        json!({"path":old_archive,"name":"Legacy imported"}),
    );
    let imported = wait_backup(&mut other, &task);
    assert_eq!(imported["status"], "succeeded", "{imported}");
    let imported_id = imported["environment_id"].as_str().unwrap();
    assert_eq!(
        fs::read(
            other_root
                .join("environments")
                .join(imported_id)
                .join("prefix/save.txt")
        )
        .unwrap(),
        b"portable-v1"
    );
    let environment = &other.ok("list_environments", Value::Null)[0];
    assert!(environment["nvapi"].is_null());
    assert!(environment["launch_settings"]["mangohud"].is_null());
    assert!(environment["launch_settings"]["gamemode"].is_null());
}

#[test]
fn explicit_deletion_keeps_other_environments_external_targets_and_exported_backups() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let bin = fixture(tmp.path());
    let root = tmp.path().join("data");
    let mut c = Client::new(&root, &bin);
    let env = c.env("Delete me");
    let fresh = c.env("Fresh");
    let other = c.env("Keep me");
    let external = tmp.path().join("external.exe");
    fs::write(&external, b"MZ original external app").unwrap();
    let parent = root.join("environments").join(&env);
    let prefix = parent.join("prefix");
    let other_prefix = root.join("environments").join(&other).join("prefix");
    for p in [&prefix, &other_prefix] {
        fs::create_dir_all(p.join("dosdevices")).unwrap();
        fs::write(p.join("system.reg"), b"system").unwrap();
        fs::write(p.join("user.reg"), b"user data").unwrap();
        symlink(tmp.path(), p.join("dosdevices/z:")).unwrap();
    }
    let app = |id: &str| {
        json!({"name":"Shortcut","launch":{
            "environment_id":id,"runtime_id":"system-wine","executable":external,
            "arguments":[],"wine_debug":"-all"
        }})
    };
    c.ok("register_application", app(&env));
    c.ok("register_application", app(&other));
    let delete = json!({"environment_id":env,"confirmed_name":"Delete me"});
    let wrong = c.call(
        "delete_environment",
        json!({"environment_id":env,"confirmed_name":"Other name"}),
    );
    assert_eq!(wrong["error"]["code"], "environment_changed");
    assert_eq!(fs::read(prefix.join("user.reg")).unwrap(), b"user data");
    assert_eq!(
        c.ok(
            "delete_environment",
            json!({"environment_id":fresh,"confirmed_name":"Fresh"})
        ),
        true
    );
    assert!(!root.join("environments").join(&fresh).exists());

    // Create two actual internal snapshots and a genuine exported archive.
    let snapshots: Vec<Value> = ["First", "Second"]
        .into_iter()
        .map(|name| {
            let task = c.ok("create_snapshot", json!({"environment_id":env,"name":name}));
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let tasks = c.ok("list_snapshot_tasks", Value::Null);
                let item = tasks
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|x| x["id"] == task["id"])
                    .unwrap();
                if item["status"] == "succeeded" {
                    break item["snapshot"].clone();
                }
                assert_eq!(item["status"], "running", "{item}");
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(20));
            }
        })
        .collect();
    let backup = tmp.path().join("portable.wcb");
    let task = c.ok("export_backup", json!({"environment_id":env,"path":backup}));
    assert_eq!(wait_backup(&mut c, &task)["status"], "succeeded");
    let archive_bytes = fs::read(&backup).unwrap();
    let bad_export = other_prefix.join("unsafe.wcb");
    let task = c.ok(
        "export_backup",
        json!({"environment_id":env,"path":bad_export}),
    );
    assert_eq!(wait_backup(&mut c, &task)["status"], "failed");
    assert!(!bad_export.exists());
    assert_eq!(
        c.call("delete_environment", delete.clone())["error"]["code"],
        "snapshots_exist"
    );

    let snapshot_delete =
        |index: usize| json!({"environment_id":env,"snapshot_id":snapshots[index]["id"]});
    let records = root.join("snapshots").join(&env);
    let first = records.join(snapshots[0]["id"].as_str().unwrap());
    let second = records.join(snapshots[1]["id"].as_str().unwrap());
    // A genuine independent lease prevents both types of deletion.
    let lease = wine_cellar_core::prefix_lock::acquire(&prefix).unwrap();
    assert_eq!(
        c.call("delete_snapshot", snapshot_delete(0))["error"]["code"],
        "environment_busy"
    );
    assert_eq!(
        c.call("delete_environment", delete.clone())["error"]["code"],
        "environment_busy"
    );
    drop(lease);
    fs::write(parent.join(".session-active"), b"legacy").unwrap();
    assert_eq!(
        c.call("delete_snapshot", snapshot_delete(0))["error"]["code"],
        "recovery_required"
    );
    fs::remove_file(parent.join(".session-active")).unwrap();
    fs::write(first.join(".pending"), b"interrupted recovery").unwrap();
    assert_eq!(
        c.call("delete_snapshot", snapshot_delete(0))["error"]["code"],
        "recovery_required"
    );
    assert!(first.exists());
    fs::remove_file(first.join(".pending")).unwrap();
    assert_eq!(c.ok("delete_snapshot", snapshot_delete(0)), true);
    assert!(!first.exists());
    assert!(second.exists());
    assert_eq!(fs::read(prefix.join("user.reg")).unwrap(), b"user data");
    assert_eq!(c.ok("delete_snapshot", snapshot_delete(1)), true);
    assert_eq!(
        c.ok("list_snapshots", json!({"environment_id":env})),
        json!([])
    );
    // A previous-version or manually copied portable archive inside the
    // target tree blocks deletion; neither its bytes nor the prefix change.
    let inside = prefix.join("backup-with-unrelated-extension");
    fs::copy(&backup, &inside).unwrap();
    assert_eq!(
        c.call("delete_environment", delete.clone())["error"]["code"],
        "backup_inside_deletion"
    );
    assert_eq!(fs::read(&inside).unwrap(), archive_bytes);
    fs::rename(&inside, tmp.path().join("rescued.wcb")).unwrap();

    // External Wine process refusal uses the non-killing wineserver wait.
    fs::write(prefix.join("foreign"), b"active").unwrap();
    assert_eq!(
        c.call("delete_environment", delete.clone())["error"]["code"],
        "environment_busy"
    );
    assert!(prefix.join("foreign").exists());
    assert!(!prefix.join("stop").exists());
    fs::remove_file(prefix.join("foreign")).unwrap();
    assert_eq!(c.ok("delete_environment", delete), true);
    assert!(!parent.exists());
    assert_eq!(fs::read(&backup).unwrap(), archive_bytes);
    assert_eq!(fs::read(&external).unwrap(), b"MZ original external app");
    assert_eq!(
        fs::read(other_prefix.join("user.reg")).unwrap(),
        b"user data"
    );
    let environments = c.ok("list_environments", Value::Null);
    assert_eq!(environments.as_array().unwrap().len(), 1);
    assert_eq!(environments[0]["id"], other);
    let apps = c.ok("list_applications", Value::Null);
    assert_eq!(apps.as_array().unwrap().len(), 1);
    assert_eq!(apps[0]["launch"]["environment_id"], other);
    assert_eq!(
        fs::read_dir(root.join(".deletion-pending"))
            .unwrap()
            .count(),
        0
    );
    // The deleted requested ID cannot be silently re-created by launch.
    assert_eq!(
        c.call("prefix_diagnostics", json!({"environment_id":env}))["error"]["code"],
        "environment_not_found"
    );
}

#[test]
fn duplicate_config_and_external_import_preserve_source_and_never_execute_foreign_metadata() {
    use std::os::unix::fs::{MetadataExt, symlink};
    let tmp = tempfile::tempdir().unwrap();
    let bin = fixture(tmp.path());
    let root = tmp.path().join("data");
    let mut c = Client::new(&root, &bin);
    let env = c.env("Original");
    let bootstrap = tmp.path().join("bootstrap.exe");
    fs::write(&bootstrap, b"MZ").unwrap();
    let session = result_id(&c.start(&env, &bootstrap, &[]));
    c.wait(&session, &["exited", "failed"]);
    let parent = root.join("environments").join(&env);
    let prefix = parent.join("prefix");
    let deadline = Instant::now() + Duration::from_secs(10);
    while parent.join(".session-active").exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    fs::create_dir(prefix.join("drive_c")).unwrap();
    let exe = prefix.join("drive_c/app.exe");
    fs::write(&exe, b"MZ original").unwrap();
    fs::hard_link(&exe, prefix.join("linked.exe")).unwrap();
    let outside = tmp.path().join("outside");
    fs::write(&outside, b"outside only").unwrap();
    symlink(&outside, prefix.join("outside-map")).unwrap();
    symlink(&exe, prefix.join("internal-map")).unwrap();
    c.ok("set_launch_settings",json!({"environment_id":env,"sync":"fsync","settings":{"working_directory":prefix.join("drive_c"),"environment":{"FIXTURE":"value"}}}));
    let app=c.ok("register_application",json!({"name":"App","launch":{"environment_id":env,"runtime_id":"system-wine","executable":exe,"arguments":["literal arg",""]}}));
    // Active lease must block duplicate.
    let hold = result_id(&c.start(&env, &exe, &["hold"]));
    c.wait(&hold, &["running"]);
    let task = c.ok(
        "duplicate_environment",
        json!({"environment_id":env,"name":"Blocked"}),
    );
    assert_eq!(
        wait_backup(&mut c, &task)["error"]["code"],
        "environment_busy"
    );
    c.ok("stop_session", json!({"session_id":hold,"mode":"force"}));
    c.wait(&hold, &["exited", "failed"]);
    let task = c.ok(
        "duplicate_environment",
        json!({"environment_id":env,"name":"A duplicate"}),
    );
    let done = wait_backup(&mut c, &task);
    assert_eq!(done["status"], "succeeded", "{done}");
    let new = done["environment_id"].as_str().unwrap();
    let new_prefix = root.join("environments").join(new).join("prefix");
    let new_exe = new_prefix.join("drive_c/app.exe");
    assert_eq!(fs::read(&new_exe).unwrap(), b"MZ original");
    assert_eq!(
        fs::metadata(&new_exe).unwrap().ino(),
        fs::metadata(new_prefix.join("linked.exe")).unwrap().ino()
    );
    assert_ne!(
        fs::metadata(&new_exe).unwrap().ino(),
        fs::metadata(&exe).unwrap().ino()
    );
    assert_eq!(
        fs::read_link(new_prefix.join("outside-map")).unwrap(),
        outside
    );
    assert_eq!(
        fs::read_link(new_prefix.join("internal-map")).unwrap(),
        new_exe
    );
    let apps = c.ok("list_applications", Value::Null);
    let duplicate = apps
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["launch"]["environment_id"] == new)
        .unwrap();
    assert_ne!(duplicate["id"], app["id"]);
    assert_eq!(duplicate["launch"]["executable"], json!(new_exe));
    assert_eq!(duplicate["launch"]["arguments"], json!(["literal arg", ""]));
    assert_eq!(
        done["environment"]["launch_settings"]["working_directory"],
        json!(new_prefix.join("drive_c"))
    );
    fs::write(new_exe, b"changed duplicate").unwrap();
    assert_eq!(fs::read(&exe).unwrap(), b"MZ original");
    // Configuration only: no prefix bytes, programs, runner binding or host cwd.
    let config = tmp.path().join("profile.json");
    let task = c.ok("export_config", json!({"environment_id":env,"path":config}));
    assert_eq!(wait_backup(&mut c, &task)["status"], "succeeded");
    let bytes = fs::read(&config).unwrap();
    let json_config: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(json_config.get("applications").is_none());
    assert!(json_config.get("managed_runtime_id").is_none());
    assert_eq!(
        json_config["launch_settings"]["working_directory"],
        Value::Null
    );
    assert_eq!(json_config["sync"], "fsync");
    let task = c.ok("import_config", json!({"path":config,"name":"Config only"}));
    let done = wait_backup(&mut c, &task);
    assert_eq!(done["status"], "succeeded", "{done}");
    let cfg_id = done["environment_id"].as_str().unwrap();
    assert_eq!(
        fs::read_dir(root.join("environments").join(cfg_id).join("prefix"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(
        done["environment"]["launch_settings"]["environment"]["FIXTURE"],
        "value"
    );
    assert_eq!(
        c.ok("list_applications", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let task = c.ok("export_config", json!({"environment_id":env,"path":config}));
    assert_eq!(wait_backup(&mut c, &task)["error"]["code"], "backup_exists");
    assert_eq!(fs::read(&config).unwrap(), bytes);
    // Arbitrary external prefix folder. Metadata is never executed.
    let foreign = tmp.path().join("foreign-bottle");
    fs::create_dir_all(foreign.join("drive_c")).unwrap();
    fs::write(foreign.join("system.reg"), b"system").unwrap();
    fs::write(foreign.join("user.reg"), b"user").unwrap();
    fs::write(foreign.join("drive_c/foreign.exe"), b"MZ external").unwrap();
    fs::write(
        foreign.join("bottle.yml"),
        b"Runner: foreign-script\nCommand: touch SHOULD_NOT_RUN",
    )
    .unwrap();
    symlink(&outside, foreign.join("outside-map")).unwrap();
    symlink(
        foreign.join("drive_c/foreign.exe"),
        foreign.join("internal-map"),
    )
    .unwrap();
    let task = c.ok(
        "import_external_prefix",
        json!({"path":foreign,"name":"Not confirmed","confirmed_stopped":false}),
    );
    assert_eq!(
        wait_backup(&mut c, &task)["error"]["code"],
        "external_prefix_active"
    );
    let task = c.ok(
        "import_external_prefix",
        json!({"path":foreign,"name":"Foreign copy","confirmed_stopped":true}),
    );
    let done = wait_backup(&mut c, &task);
    assert_eq!(done["status"], "succeeded", "{done}");
    assert!(
        done["warnings"]
            .to_string()
            .contains("Bottles metadata detected")
    );
    let imported = root
        .join("environments")
        .join(done["environment_id"].as_str().unwrap())
        .join("prefix");
    assert_eq!(
        fs::read(imported.join("drive_c/foreign.exe")).unwrap(),
        b"MZ external"
    );
    assert_eq!(
        fs::read_link(imported.join("internal-map")).unwrap(),
        imported.join("drive_c/foreign.exe")
    );
    assert_eq!(
        fs::read_link(imported.join("outside-map")).unwrap(),
        outside
    );
    assert_eq!(
        fs::read(foreign.join("drive_c/foreign.exe")).unwrap(),
        b"MZ external"
    );
    assert_eq!(fs::read(&outside).unwrap(), b"outside only");
    assert!(!foreign.join("SHOULD_NOT_RUN").exists());
    let alias = tmp.path().join("alias");
    symlink(&foreign, &alias).unwrap();
    let task = c.ok(
        "import_external_prefix",
        json!({"path":alias,"name":"Alias rejected","confirmed_stopped":true}),
    );
    assert_eq!(wait_backup(&mut c, &task)["status"], "failed");
    // An external source containing a special file is not a supported copy.
    let fifo = foreign.join("unsupported-fifo");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let task = c.ok(
        "import_external_prefix",
        json!({"path":foreign,"name":"Special file rejected","confirmed_stopped":true}),
    );
    assert_eq!(
        wait_backup(&mut c, &task)["error"]["code"],
        "unsafe_snapshot"
    );
    assert!(fs::symlink_metadata(&fifo).is_ok());
    assert_eq!(
        c.ok("list_environments", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(
        c.ok("list_snapshots", json!({"environment_id":env})),
        json!([])
    );
}

#[test]
fn export_with_host_commands_sanitizes_archive_without_modifying_live_settings() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = fixture(tmp.path());
    let root = tmp.path().join("data");
    let mut c = Client::new(&root, &bin);
    let env = c.env("Hooks");
    let bootstrap = tmp.path().join("bootstrap.exe");
    fs::write(&bootstrap, b"MZ").unwrap();
    let session = result_id(&c.start(&env, &bootstrap, &[]));
    c.wait(&session, &["exited", "failed"]);
    let parent = root.join("environments").join(&env);
    let prefix = parent.join("prefix");
    let deadline = Instant::now() + Duration::from_secs(10);
    while parent.join(".session-active").exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    let exe = prefix.join("app.exe");
    fs::write(&exe, b"MZ").unwrap();
    // No executable is run in this test. Its explicit local path is metadata;
    // exporting must sanitize only the copy, not compare it to the live data.
    let settings = json!({
        "pre_launch":{"kind":"command","executable":"/bin/true","arguments":[]},
        "post_launch":{"kind":"disabled"},
        "environment":{"FIXTURE":"keep"}
    });
    c.ok(
        "set_launch_settings",
        json!({"environment_id":env,"sync":"runner_default","settings":settings}),
    );
    let app = c.ok(
        "register_application",
        json!({"name":"App","launch":{
            "environment_id":env,"runtime_id":"system-wine","executable":exe,
            "launch_settings":{"wrapper":{"kind":"disabled"}}
        }}),
    );
    let original_env = c.ok("list_environments", Value::Null);
    let original_apps = c.ok("list_applications", Value::Null);
    let backup = tmp.path().join("hooks.cellar");
    let task = c.ok("export_backup", json!({"environment_id":env,"path":backup}));
    let done = wait_backup(&mut c, &task);
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_eq!(c.ok("list_environments", Value::Null), original_env);
    assert_eq!(c.ok("list_applications", Value::Null), original_apps);
    let imported = c.ok("import_backup", json!({"path":backup,"name":"Restored"}));
    let imported = wait_backup(&mut c, &imported);
    assert_eq!(imported["status"], "succeeded", "{imported}");
    assert_eq!(
        imported["environment"]["launch_settings"]["pre_launch"],
        Value::Null
    );
    assert_eq!(
        imported["environment"]["launch_settings"]["post_launch"],
        Value::Null
    );
    assert_eq!(
        imported["environment"]["launch_settings"]["environment"]["FIXTURE"],
        "keep"
    );
    let apps = c.ok("list_applications", Value::Null);
    let copy = apps
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] != app["id"])
        .unwrap();
    assert_eq!(copy["launch"]["launch_settings"]["wrapper"], Value::Null);
}

#[test]
fn exports_and_external_prefix_import_cannot_bypass_an_alternate_library() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = fixture(tmp.path());
    let root = tmp.path().join("data");
    let other_root = tmp.path().join("other-library");
    let mut c = Client::new(&root, &bin);
    let env = c.env("Export source");
    let mut other = Client::new(&other_root, &bin);
    let target = other.env("Other prefix");
    let exe = tmp.path().join("bootstrap.exe");
    fs::write(&exe, b"MZ").unwrap();
    let session = result_id(&other.start(&target, &exe, &[]));
    other.wait(&session, &["exited", "failed"]);
    let parent = other_root.join("environments").join(&target);
    let prefix = parent.join("prefix");
    let deadline = Instant::now() + Duration::from_secs(10);
    while parent.join(".session-active").exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    let config = prefix.join("config.json");
    let task = c.ok("export_config", json!({"environment_id":env,"path":config}));
    let export = wait_backup(&mut c, &task);
    let task = c.ok(
        "import_external_prefix",
        json!({"path":prefix,"name":"Bypass owning library","confirmed_stopped":true}),
    );
    let imported = wait_backup(&mut c, &task);
    assert_eq!(
        export["status"], "failed",
        "export={export}; import={imported}"
    );
    assert!(!config.exists());
    assert_eq!(imported["status"], "failed", "{imported}");
    assert_eq!(
        c.ok("list_environments", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        other
            .ok("list_environments", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
