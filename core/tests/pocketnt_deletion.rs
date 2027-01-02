// SPDX-License-Identifier: GPL-3.0-only
#![cfg(target_os = "linux")]
use serde_json::{Value, json};
use std::{fs, os::unix::fs::symlink, process::Command};
use wine_cellar_core::{platform_linux, protocol::Core};

#[test]
fn pocketnt_delete_is_confirmed_isolated_and_refuses_live_owners() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let core = Core::new(platform_linux::services(root.clone()));
    let call = |method: &str, params: Value| {
        serde_json::to_value(
            core.handle(
                &json!({
                    "api_version":1,"id":1,"method":method,"params":params,
                })
                .to_string(),
            ),
        )
        .unwrap()
    };
    let first = call("pocketnt_create", json!({"name":"First Windows"}));
    assert_eq!(first["status"], "ok", "{first}");
    let id = first["result"]["id"].as_str().unwrap();
    let second = call("pocketnt_create", json!({"name":"Other Windows"}));
    let other = second["result"]["id"].as_str().unwrap();
    let base = root.join("pocketnt/bottles");
    let bottle = base.join(id);
    fs::create_dir(bottle.join("rootfs")).unwrap();
    let sentinel = root.join("external");
    fs::create_dir(&sentinel).unwrap();
    fs::write(sentinel.join("keep"), b"outside").unwrap();
    symlink(&sentinel, bottle.join("rootfs/external")).unwrap();
    fs::write(bottle.join("rootfs/program"), b"inside").unwrap();
    let delete = |name| {
        call(
            "pocketnt_delete",
            json!({"bottle_id":id,"confirmed_name":name}),
        )
    };
    assert_eq!(delete("Wrong")["error"]["code"], "confirmation_required");
    let lease = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(bottle.join(".launch.lock"))
        .unwrap();
    lease.try_lock().unwrap();
    assert_eq!(delete("First Windows")["error"]["code"], "already_running");
    drop(lease);
    // Legacy launchers may outlive the original manager. The --root path
    // might be an alias of the app's canonical root.
    let alias = root.join("root-alias");
    symlink(bottle.join("rootfs"), &alias).unwrap();
    let mut live = Command::new("sh")
        .args(["-c", "sleep 3; :", "fixture", "--root"])
        .arg(&alias)
        .spawn()
        .unwrap();
    let refused = delete("First Windows");
    let _ = live.kill();
    let _ = live.wait();
    assert_eq!(refused["error"]["code"], "already_running", "{refused}");
    assert!(bottle.exists());
    let removed = delete("First Windows");
    assert_eq!(removed["status"], "ok", "{removed}");
    assert!(!bottle.exists());
    assert!(base.join(other).exists());
    assert_eq!(fs::read(sentinel.join("keep")).unwrap(), b"outside");
    let overview = call("pocketnt_overview", Value::Null);
    assert_eq!(overview["result"]["bottles"].as_array().unwrap().len(), 1);
    assert_eq!(overview["result"]["bottles"][0]["bottle"]["id"], other);
}
