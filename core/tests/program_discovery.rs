// SPDX-License-Identifier: GPL-3.0-only
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::{Command, Stdio},
};
use wine_cellar_core::{contracts::StorageService, domain::Template, storage::JsonStorage};

fn ipc(root: &Path, bin: &Path, method: &str, params: Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"))
        .args(["--data-dir", root.to_str().unwrap()])
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({"api_version":1,"id":1,"method":method,"params":params})
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}
fn ok(v: Value) -> Value {
    assert_eq!(v["status"], "ok", "{v}");
    v["result"].clone()
}
fn set32(b: &mut [u8], offset: usize, value: u32) {
    b[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
fn string(b: &mut Vec<u8>, value: &str) {
    let units = value.encode_utf16().collect::<Vec<_>>();
    b.extend_from_slice(&(units.len() as u16).to_le_bytes());
    for unit in units {
        b.extend_from_slice(&unit.to_le_bytes());
    }
}
fn nul_w(b: &mut Vec<u8>, value: &str) {
    for unit in value.encode_utf16().chain([0]) {
        b.extend_from_slice(&unit.to_le_bytes());
    }
}

/// Local-volume Unicode LinkInfo and five ordered StringData fields.
fn lnk(target: &str, args: &str) -> Vec<u8> {
    let mut header = vec![0; 76];
    set32(&mut header, 0, 76);
    header[4..20].copy_from_slice(&[1, 20, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
    set32(&mut header, 20, 0x80 | 2 | 4 | 8 | 16 | 32 | 64);
    set32(&mut header, 56, 2);
    let mut info = vec![0; 36];
    set32(&mut info, 4, 36);
    set32(&mut info, 8, 1);
    set32(&mut info, 12, 36);
    let mut volume = vec![0; 17];
    set32(&mut volume, 0, 17);
    set32(&mut volume, 4, 3);
    set32(&mut volume, 12, 16);
    info.extend(volume);
    let p = info.len() as u32;
    set32(&mut info, 16, p);
    info.extend_from_slice(b"C:\\unused.exe\0");
    let p = info.len() as u32;
    set32(&mut info, 24, p);
    info.push(0);
    let p = info.len() as u32;
    set32(&mut info, 28, p);
    nul_w(&mut info, target);
    let p = info.len() as u32;
    set32(&mut info, 32, p);
    nul_w(&mut info, "");
    let size = info.len() as u32;
    set32(&mut info, 0, size);
    header.extend(info);
    string(&mut header, "Program description");
    string(&mut header, "ignored relative path");
    string(&mut header, "C:\\Program Files\\测试");
    string(&mut header, args);
    string(&mut header, "C:\\Program Files\\测试\\icon.ico");
    header.extend_from_slice(&[0; 4]);
    header
}

#[test]
fn bounded_discovery_add_ignore_refresh_and_no_external_paths() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("data");
    let storage = JsonStorage::new(root.clone());
    let env = storage
        .create("Discover fixture", Template::Custom)
        .unwrap();
    let untouched = storage.create("Fresh", Template::Custom).unwrap();
    let bin = temp.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let marker = temp.path().join("executed");
    let wine = bin.join("wine");
    fs::write(&wine, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    fs::set_permissions(&wine, fs::Permissions::from_mode(0o700)).unwrap();
    // A candidate is a complete loader/server pair; neither may run during discovery.
    let server = bin.join("wineserver");
    fs::copy(&wine, &server).unwrap();
    let prefix = storage.prefix(&env.id).unwrap();
    let drive = prefix.join("drive_c");
    let dir = drive.join("Program Files/测试");
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("Example.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    fs::write(dir.join("icon.ico"), b"icon").unwrap();
    fs::write(dir.join("Help.chm"), b"help").unwrap();
    let start = drive.join("ProgramData/Microsoft/Windows/Start Menu/Programs");
    fs::create_dir_all(&start).unwrap();
    let user_start =
        drive.join("users/alice/AppData/Roaming/Microsoft/Windows/Start Menu/Programs");
    fs::create_dir_all(&user_start).unwrap();
    let first = start.join("测试程序.lnk");
    fs::write(
        &first,
        lnk(
            "C:\\program files\\测试\\example.EXE",
            r#"--mode "two words" "" "literal;$(touch nope)" C:\data"#,
        ),
    )
    .unwrap();
    fs::write(
        user_start.join("Other.lnk"),
        lnk("C:\\Program Files\\测试\\Example.exe", "--second"),
    )
    .unwrap();
    fs::write(start.join("truncated.lnk"), b"broken").unwrap();
    fs::write(
        start.join("Help.lnk"),
        lnk(r"C:\Program Files\测试\Help.chm", ""),
    )
    .unwrap();
    fs::write(
        start.join("network.lnk"),
        lnk("\\\\remote\\share\\bad.exe", ""),
    )
    .unwrap();
    fs::write(
        start.join("external-drive.lnk"),
        lnk("Z:\\etc\\evil.exe", ""),
    )
    .unwrap();
    fs::write(start.join("traversal.lnk"), lnk("C:\\..\\outside.exe", "")).unwrap();
    let outside = temp.path().join("outside.exe");
    fs::write(&outside, b"MZ external").unwrap();
    symlink(&outside, dir.join("Alias.exe")).unwrap();
    fs::write(
        start.join("escape.lnk"),
        lnk("C:\\Program Files\\测试\\Alias.exe", ""),
    )
    .unwrap();
    symlink(&first, start.join("linked.lnk")).unwrap();
    symlink(&user_start, start.join("linked directory")).unwrap();
    let large = fs::File::create(start.join("huge.lnk")).unwrap();
    large.set_len(300_000).unwrap();
    let params = json!({"environment_id":env.id});
    let empty = ok(ipc(
        &root,
        &bin,
        "discover_programs",
        json!({"environment_id":untouched.id}),
    ));
    assert_eq!(empty["candidates"], json!([]));
    assert!(!root.join("environments").join(&untouched.id).exists());
    let report = ok(ipc(&root, &bin, "discover_programs", params.clone()));
    let candidates = report["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 2, "{report}");
    assert!(report["skipped_links"].as_u64().unwrap() >= 8);
    let skipped = report["skipped_shortcuts"].as_array().unwrap();
    assert!(
        skipped.iter().any(
            |item| item["source"].as_str().unwrap().ends_with("Help.lnk")
                && item["reason"] == "non_executable"
        ),
        "{report}"
    );
    assert!(skipped.iter().any(
        |item| item["source"].as_str().unwrap().ends_with("truncated.lnk")
            && item["reason"] == "unsupported_shortcut"
    ));
    assert!(skipped.iter().any(|item| {
        item["source"]
            .as_str()
            .unwrap()
            .ends_with("external-drive.lnk")
            && item["reason"] == "missing_or_unsafe_target"
    }));
    let selected = candidates
        .iter()
        .find(|p| p["name"] == "测试程序")
        .unwrap()
        .clone();
    let second = candidates
        .iter()
        .find(|p| p["name"] == "Other")
        .unwrap()
        .clone();
    assert_eq!(selected["executable"], exe.to_str().unwrap());
    assert_eq!(selected["working_directory"], dir.to_str().unwrap());
    assert_eq!(
        selected["arguments"],
        json!([
            "--mode",
            "two words",
            "",
            "literal;$(touch nope)",
            r"C:\data"
        ])
    );
    assert_eq!(
        selected["icon_path"],
        dir.join("icon.ico").to_str().unwrap()
    );
    assert_eq!(selected["icon_index"], 2);
    assert!(!marker.exists());
    assert_eq!(
        ok(ipc(&root, &bin, "list_applications", Value::Null)),
        json!([])
    );

    // Persist a hidden candidate across independent managers.
    assert_eq!(
        ok(ipc(
            &root,
            &bin,
            "ignore_discovered_program",
            json!({"environment_id":env.id,"program_id":second["id"],"ignored":true})
        )),
        true
    );
    let report = ok(ipc(&root, &bin, "discover_programs", params.clone()));
    assert!(
        report["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == second["id"] && p["ignored"] == true)
    );
    // A held prefix lease blocks a refresh; it will never stop Wine.
    let lease = wine_cellar_core::prefix_lock::acquire(&prefix).unwrap();
    assert_eq!(
        ipc(&root, &bin, "discover_programs", params.clone())["error"]["code"],
        "environment_busy"
    );
    drop(lease);

    // Mutating the link between refresh and add requires a fresh decision.
    let add = json!({"environment_id":env.id,"program_id":selected["id"],"revision":selected["revision"],
                  "name":"My shortcut","runtime_id":"system-wine"});
    let old = fs::read(&first).unwrap();
    fs::write(
        &first,
        lnk("C:\\Program Files\\测试\\Example.exe", "--changed"),
    )
    .unwrap();
    assert_eq!(
        ipc(&root, &bin, "add_discovered_program", add.clone())["error"]["code"],
        "program_changed"
    );
    fs::write(&first, old).unwrap();
    let saved = ok(ipc(&root, &bin, "add_discovered_program", add.clone()));
    assert_eq!(saved["name"], "My shortcut");
    assert_eq!(saved["icon_path"], selected["icon_path"]);
    assert_eq!(saved["icon_index"], selected["icon_index"]);
    assert_eq!(saved["launch"]["arguments"], selected["arguments"]);
    assert_eq!(
        saved["launch"]["launch_settings"]["working_directory"],
        selected["working_directory"]
    );
    assert_eq!(
        ipc(&root, &bin, "add_discovered_program", add)["error"]["code"],
        "program_already_saved"
    );
    fs::remove_file(first).unwrap();
    let report = ok(ipc(&root, &bin, "discover_programs", params));
    assert_eq!(report["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(
        ok(ipc(&root, &bin, "list_applications", Value::Null)),
        json!([saved])
    );
    assert!(!marker.exists());
    assert_eq!(fs::read(outside).unwrap(), b"MZ external");
}

#[test]
fn wine_style_counted_strings_and_ansi_linkinfo_are_discovered() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("data");
    let storage = JsonStorage::new(root.clone());
    let env = storage
        .create("Wine writer fixture", Template::Custom)
        .unwrap();
    let prefix = storage.prefix(&env.id).unwrap();
    let drive = prefix.join("drive_c");
    let local = drive.join("CellarFixture");
    fs::create_dir_all(&local).unwrap();
    let exe = local.join("create_start_menu_link.exe");
    fs::write(&exe, b"MZ fixture").unwrap();
    let start = drive.join("users/alice/AppData/Roaming/Microsoft/Windows/Start Menu/Programs");
    fs::create_dir_all(&start).unwrap();
    let mut header = vec![0; 76];
    set32(&mut header, 0, 76);
    header[4..20].copy_from_slice(&[1, 20, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
    set32(&mut header, 20, 0x80 | 2 | 4 | 16 | 32 | 64);
    let mut info = vec![0; 28];
    set32(&mut info, 4, 28);
    set32(&mut info, 8, 1);
    set32(&mut info, 12, 28);
    let mut volume = vec![0; 17];
    set32(&mut volume, 0, 17);
    set32(&mut volume, 4, 3);
    set32(&mut volume, 12, 16);
    info.extend(volume);
    let p = info.len() as u32;
    set32(&mut info, 16, p);
    info.extend_from_slice(b"C:\\CellarFixture\\create_start_menu_link.exe\0");
    let p = info.len() as u32;
    set32(&mut info, 24, p);
    info.push(0);
    let size = info.len() as u32;
    set32(&mut info, 0, size);
    header.extend(info);
    // Wine 10+ Stream_WriteString counts the final UTF-16 NUL.
    string(&mut header, "Wine-created shortcut\0");
    string(&mut header, "C:\\CellarFixture\0");
    string(&mut header, "--fixture \"two words\" \"\"\0");
    string(
        &mut header,
        "C:\\CellarFixture\\create_start_menu_link.exe\0",
    );
    header.extend_from_slice(&[0; 4]);
    fs::write(start.join("Cellar Discovery Fixture.lnk"), header).unwrap();
    let report = ok(ipc(
        &root,
        temp.path(),
        "discover_programs",
        json!({"environment_id":env.id}),
    ));
    let apps = report["candidates"].as_array().unwrap();
    assert_eq!(apps.len(), 1, "{report}");
    assert_eq!(apps[0]["executable"], exe.to_str().unwrap());
    assert_eq!(apps[0]["arguments"], json!(["--fixture", "two words", ""]));
    assert_eq!(apps[0]["icon_path"], exe.to_str().unwrap());
}
