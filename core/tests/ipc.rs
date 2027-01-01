// SPDX-License-Identifier: GPL-3.0-only
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

fn exchange(root: &std::path::Path, requests: &[Value]) -> Vec<Value> {
    exchange_with_path(root, requests, None)
}
fn exchange_with_path(
    root: &std::path::Path,
    requests: &[Value],
    path: Option<&std::path::Path>,
) -> Vec<Value> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"));
    if let Some(path) = path {
        command.env("PATH", path);
    }
    let mut child = command
        .args(["--data-dir", root.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut input = child.stdin.take().unwrap();
        for request in requests {
            writeln!(input, "{request}").unwrap();
        }
    }
    let responses = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
        .collect();
    assert!(child.wait().unwrap().success());
    responses
}

#[test]
fn create_list_restart_and_validate() {
    let dir = tempfile::tempdir().unwrap();
    let response = exchange(
        dir.path(),
        &[
            json!({"api_version":1,"id":1,"method":"hello"}),
            json!({"api_version":1,"id":2,"method":"list_environments"}),
            json!({"api_version":1,"id":3,"method":"create_environment","params":{"name":"测试 Wine","template":"application"}}),
            json!({"api_version":1,"id":4,"method":"create_environment","params":{"name":"测试 Wine","template":"custom"}}),
            json!({"api_version":1,"id":5,"method":"create_environment","params":{"name":" ","template":"gaming"}}),
            json!({"api_version":2,"id":6,"method":"hello"}),
            json!({"api_version":1,"id":7,"method":"bad_method"}),
            json!({"api_version":1,"id":8,"method":"list_runtimes"}),
        ],
    );
    assert_eq!(response[0]["result"]["platform"], "linux");
    assert_eq!(response[1]["result"], json!([]));
    assert_eq!(response[2]["result"]["name"], "测试 Wine");
    assert_eq!(response[3]["error"]["code"], "duplicate_name");
    assert_eq!(response[4]["error"]["code"], "invalid_name");
    assert_eq!(response[5]["error"]["code"], "unsupported_api");
    assert_eq!(response[6]["error"]["code"], "invalid_request");
    assert!(response[7]["result"].is_array());
    assert_eq!(
        response
            .iter()
            .map(|x| x["id"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        (1..=8).collect::<Vec<_>>()
    );
    let restarted = exchange(
        dir.path(),
        &[json!({"api_version":1,"id":1,"method":"list_environments"})],
    );
    assert_eq!(
        restarted[0]["result"],
        json!([response[2]["result"].clone()])
    );
}

#[test]
fn unknown_schema_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("environments.json");
    let original = r#"{"schema_version":999,"environments":[]}"#;
    std::fs::write(&path, original).unwrap();
    let response = exchange(
        dir.path(),
        &[
            json!({"api_version":1,"id":1,"method":"create_environment","params":{"name":"Test","template":"custom"}}),
        ],
    );
    assert_eq!(response[0]["error"]["code"], "unsupported_schema");
    assert_eq!(std::fs::read_to_string(path).unwrap(), original);
}

#[test]
fn concurrent_creates_do_not_lose_records() {
    let dir = tempfile::tempdir().unwrap();
    std::thread::scope(|scope| {
        for i in 0..12 {
            let root = dir.path();
            scope.spawn(move || {
                let response = exchange(root, &[json!({"api_version":1,"id":1,"method":"create_environment","params":{"name":format!("Cellar {i}"),"template":"custom"}})]);
                assert_eq!(response[0]["status"], "ok");
            });
        }
    });
    let response = exchange(
        dir.path(),
        &[json!({"api_version":1,"id":1,"method":"list_environments"})],
    );
    assert_eq!(response[0]["result"].as_array().unwrap().len(), 12);
}

#[test]
fn linux_runtime_discovery_does_not_execute_candidates() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let executable = dir.path().join("wine");
    // Deliberately not an executable format: only discover the path.
    std::fs::write(&executable, b"not an executable binary").unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
    let server = dir.path().join("wineserver");
    std::fs::write(&server, b"not an executable binary").unwrap();
    std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"))
        .args(["--data-dir", dir.path().to_str().unwrap()])
        .env("PATH", dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        r#"{{"api_version":1,"id":1,"method":"list_runtimes"}}"#
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        response["result"][0]["executable"],
        executable.to_str().unwrap()
    );
}

#[test]
fn explicit_storage_root_prepare_keeps_existing_libraries_and_rejects_unsafe_locations() {
    use std::{fs, os::unix::fs::symlink, path::Path};
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original");
    let other = dir.path().join("other with spaces");
    let create = |name: &str| json!({"api_version":1,"id":1,"method":"create_environment","params":{"name":name,"template":"custom"}});
    let list = json!({"api_version":1,"id":2,"method":"list_environments"});
    assert_eq!(
        exchange(&original, &[create("Original")])[0]["status"],
        "ok"
    );
    let saved = fs::read(original.join("environments.json")).unwrap();
    let cli = |current: &Path, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"))
            .args([
                "--cli",
                "--data-dir",
                current.to_str().unwrap(),
                "--json",
                "storage",
            ])
            .args(args)
            .output()
            .unwrap()
    };
    let result = cli(&original, &["prepare", other.to_str().unwrap()]);
    assert!(result.status.success(), "{:?}", result);
    assert_eq!(
        serde_json::from_slice::<Value>(&result.stdout).unwrap()["path"],
        json!(other)
    );
    assert!(other.join(".cellar-storage-root").is_file());
    assert_eq!(
        exchange(&other, std::slice::from_ref(&list))[0]["result"],
        json!([])
    );
    assert_eq!(exchange(&other, &[create("Other")])[0]["status"], "ok");
    assert_eq!(fs::read(original.join("environments.json")).unwrap(), saved);
    assert!(
        cli(&original, &["prepare", other.to_str().unwrap()])
            .status
            .success()
    );
    assert_eq!(
        exchange(&other, std::slice::from_ref(&list))[0]["result"][0]["name"],
        "Other"
    );
    let unsafe_dir = dir.path().join("unrelated");
    fs::create_dir(&unsafe_dir).unwrap();
    fs::write(unsafe_dir.join("keep"), b"untouched").unwrap();
    let alias = dir.path().join("alias");
    symlink(&other, &alias).unwrap();
    for bad in [
        &unsafe_dir,
        &alias,
        &original,
        &original.join("nested"),
        &dir.path().to_path_buf(),
    ] {
        assert!(
            !cli(&original, &["prepare", bad.to_str().unwrap()])
                .status
                .success()
        );
    }
    assert_eq!(fs::read(unsafe_dir.join("keep")).unwrap(), b"untouched");
    assert_eq!(fs::read(original.join("environments.json")).unwrap(), saved);
}

#[test]
fn default_runner_selection_persists_without_initializing_prefix() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    for name in ["wine", "wine64", "wineserver"] {
        std::fs::write(bin.join(name), "not executed").unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let data = dir.path().join("data");
    let created = exchange(
        &data,
        &[
            json!({"api_version":1,"id":1,"method":"create_environment","params":{"name":"Default Runner","template":"custom"}}),
        ],
    );
    let id = created[0]["result"]["id"].as_str().unwrap();
    let set = |runner: Value| json!({"api_version":1,"id":2,"method":"set_launch_settings","params":{"environment_id":id,"sync":"runner_default","settings":{},"default_runner":{"runtime_id":runner}}});
    let list = json!({"api_version":1,"id":3,"method":"list_environments"});
    let saved = exchange_with_path(&data, &[set(json!("system-wine64"))], Some(&bin));
    assert_eq!(
        saved[0]["result"]["default_runtime_id"], "system-wine64",
        "{saved:?}"
    );
    assert!(saved[0]["result"]["managed_runtime_id"].is_null());
    assert!(
        !data
            .join("environments")
            .join(id)
            .join(".runner-binding.json")
            .exists()
    );
    let persisted = exchange(&data, std::slice::from_ref(&list));
    assert_eq!(
        persisted[0]["result"][0]["default_runtime_id"],
        "system-wine64"
    );
    let legacy_edit = json!({"api_version":1,"id":4,"method":"set_launch_settings","params":{"environment_id":id,"sync":"runner_default","settings":{}}});
    let unchanged = exchange_with_path(
        &data,
        &[legacy_edit, set(json!("missing")), list.clone()],
        Some(&bin),
    );
    assert_eq!(
        unchanged[0]["result"]["default_runtime_id"],
        "system-wine64"
    );
    assert_eq!(unchanged[1]["error"]["code"], "invalid_runtime");
    assert_eq!(
        unchanged[2]["result"][0]["default_runtime_id"],
        "system-wine64"
    );
    let cleared = exchange_with_path(&data, &[set(Value::Null), list], Some(&bin));
    assert_eq!(cleared[0]["status"], "ok");
    assert!(cleared[1]["result"][0]["default_runtime_id"].is_null());
}

#[test]
fn catalog_symlink_never_reads_or_replaces_another_library() {
    use std::{fs, os::unix::fs::symlink};
    let tmp = tempfile::tempdir().unwrap();
    let original = tmp.path().join("original");
    let other = tmp.path().join("other");
    let create = |name: &str| json!({"api_version":1,"id":1,"method":"create_environment","params":{"name":name,"template":"custom"}});
    let list = json!({"api_version":1,"id":2,"method":"list_environments"});
    assert_eq!(
        exchange(&original, &[create("Original")])[0]["status"],
        "ok"
    );
    fs::create_dir(&other).unwrap();
    let catalog = original.join("environments.json");
    let old = fs::read(&catalog).unwrap();
    let link = other.join("environments.json");
    symlink(&catalog, &link).unwrap();
    let result = exchange(&other, &[list, create("Two")]);
    assert_eq!(result[0]["error"]["code"], "unsafe_catalog", "{result:?}");
    assert_eq!(result[1]["error"]["code"], "unsafe_catalog", "{result:?}");
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(&catalog).unwrap(), old);
    fs::remove_file(&link).unwrap();
    fs::hard_link(&catalog, &link).unwrap();
    let result = exchange(&other, &[create("Two")]);
    assert_eq!(result[0]["error"]["code"], "unsafe_catalog", "{result:?}");
    assert_eq!(fs::read(&catalog).unwrap(), old);
    fs::remove_file(&link).unwrap();
    let lock = other.join(".catalog.lock");
    fs::remove_file(&lock).unwrap();
    symlink(original.join(".catalog.lock"), &lock).unwrap();
    let result = exchange(&other, &[create("Two")]);
    assert_eq!(result[0]["error"]["code"], "unsafe_catalog", "{result:?}");
    assert!(!link.exists());
    assert_eq!(fs::read(&catalog).unwrap(), old);
}
