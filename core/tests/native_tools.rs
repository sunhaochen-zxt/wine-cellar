// SPDX-License-Identifier: GPL-3.0-only
//! Exercise typed native tools through the actual stdio protocol and the
//! Linux supervisor. The fixture launcher stands in for Wine binaries.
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
        let mut child = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"))
            .args(["--data-dir", root.to_str().unwrap()])
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env_remove("WAYLAND_DISPLAY")
            .env("DISPLAY", ":99")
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
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], self.id);
        value
    }
    fn ok(&mut self, method: &str, params: Value) -> Value {
        let response = self.call(method, params);
        assert_eq!(response["status"], "ok", "{response}");
        response["result"].clone()
    }
    fn env(&mut self) -> String {
        let name = format!("Tool test {}", self.id);
        self.ok(
            "create_environment",
            json!({"name":name,"template":"custom"}),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn wait(&mut self, id: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let sessions = self.ok("list_sessions", Value::Null);
            let session = sessions
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == id)
                .unwrap();
            if session["state"] == "exited" || session["state"] == "failed" {
                return session.clone();
            }
            assert!(Instant::now() < deadline, "{session}");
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
fn fixture(path: &Path) -> std::path::PathBuf {
    let bin = path.join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(
        bin.join("wine"),
        r#"#!/bin/sh
if [ "$1" = wineboot.exe ]; then
  [ "$2" != --init ] || { : > "$WINEPREFIX/system.reg"; : > "$WINEPREFIX/user.reg"; }
  exit 0
fi
printf 'prefix=<%s>\nserver=<%s>\ndisplay=<%s>\ncwd=<%s>\n' "$WINEPREFIX" "$WINESERVER" "$DISPLAY" "$PWD"
printf 'argc=<%s>\n' "$#"
for arg; do printf 'arg=<%s>\n' "$arg"; [ "$arg" != /quiet ] || sleep 0.3; done
"#,
    )
    .unwrap();
    fs::write(bin.join("wineserver"), "#!/bin/sh\nexit 0\n").unwrap();
    for name in ["wine", "wineserver"] {
        fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o700)).unwrap();
    }
    bin
}
fn request(env: &str, tool: Value) -> Value {
    json!({"environment_id":env,"runtime_id":"system-wine","display":"x11","tool":tool})
}
#[test]
fn tools_use_selected_prefix_runner_exact_arguments_and_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let mut core = Client::new(&data, &bin);
    let env = core.env();
    let other = core.env();
    let prefix = data.join("environments").join(&env).join("prefix");
    let msi = dir.path().join("installer space; touch INJECTED.msi");
    fs::write(&msi, [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]).unwrap();
    let msi_name = msi.file_name().unwrap().to_str().unwrap();
    let commands = [
        (json!({"kind":"winecfg"}), vec!["winecfg.exe"]),
        (
            json!({"kind":"windows_version","version":"win10"}),
            vec!["winecfg.exe", "/v", "win10"],
        ),
        (json!({"kind":"regedit"}), vec!["regedit.exe"]),
        (
            json!({"kind":"console"}),
            vec!["wineconsole.exe", "cmd.exe"],
        ),
        (
            json!({"kind":"msi_install","path":msi}),
            vec!["msiexec.exe", "/i", msi_name],
        ),
        (json!({"kind":"uninstaller"}), vec!["uninstaller.exe"]),
        (json!({"kind":"explorer"}), vec!["explorer.exe"]),
        (
            json!({"kind":"virtual_desktop","width":1280,"height":720}),
            vec!["explorer.exe", "/desktop=Cellar,1280x720"],
        ),
    ];
    for (tool, args) in commands {
        let session = core.ok("launch_tool", request(&env, tool));
        let id = session["id"].as_str().unwrap();
        assert_eq!(session["environment_id"], env);
        assert_eq!(session["runtime_id"], "system-wine");
        let terminal = core.wait(id);
        assert_eq!(terminal["state"], "exited", "{terminal}");
        assert_eq!(terminal["exit_code"], 0);
        let logs = core.ok("session_logs", json!({"session_id":id}));
        let text = logs["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["stream"] == "stdout")
            .filter_map(|e| e["text"].as_str())
            .collect::<String>();
        assert!(
            text.contains(&format!("prefix=<{}>", prefix.display())),
            "{text}"
        );
        assert!(
            text.contains(&format!("server=<{}>", bin.join("wineserver").display())),
            "{text}"
        );
        assert!(text.contains("display=<:99>"), "{text}");
        if args[0] == "msiexec.exe" {
            assert!(
                text.contains(&format!("cwd=<{}>", msi.parent().unwrap().display())),
                "{text}"
            );
        }
        assert!(text.contains(&format!("argc=<{}>", args.len())), "{text}");
        for arg in args {
            assert!(text.contains(&format!("arg=<{arg}>")), "{text}");
        }
    }
    assert!(prefix.join("system.reg").is_file());
    assert!(
        !data
            .join("environments")
            .join(other)
            .join("prefix/system.reg")
            .is_file()
    );
    assert!(!dir.path().join("INJECTED.msi").exists());
}

#[test]
fn rejects_untyped_commands_dimensions_invalid_msi_and_arbitrary_exe() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let mut core = Client::new(&data, &bin);
    let env = core.env();
    let bad_msi = dir.path().join("invalid.msi");
    fs::write(&bad_msi, b"not compound file").unwrap();
    for (tool, expected) in [
        (json!({"kind":"powershell"}), "invalid_request"),
        (
            json!({"kind":"windows_version","version":"--unsafe"}),
            "invalid_request",
        ),
        (
            json!({"kind":"winecfg","arguments":["--anything"]}),
            "invalid_request",
        ),
        (
            json!({"kind":"virtual_desktop","width":9,"height":720}),
            "invalid_desktop_size",
        ),
        (
            json!({"kind":"msi_install","path":"relative.msi"}),
            "invalid_msi",
        ),
        (json!({"kind":"msi_install","path":bad_msi}), "invalid_msi"),
    ] {
        let response = core.call("launch_tool", request(&env, tool));
        assert_eq!(response["status"], "error", "{response}");
        assert_eq!(response["error"]["code"], expected, "{response}");
    }
    let normal = core.call(
        "start_session",
        json!({"environment_id":env,"runtime_id":"system-wine","executable":"winecfg.exe"}),
    );
    assert_eq!(normal["error"]["code"], "invalid_executable");
    assert_eq!(core.ok("list_sessions", Value::Null), json!([]));
    assert!(
        !data
            .join("environments")
            .join(env)
            .join("prefix/system.reg")
            .exists()
    );
}

#[test]
fn direct_prefix_configuration_scopes_drives_fonts_and_idle_lock() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let mut core = Client::new(&data, &bin);
    let env = core.env();
    let prefix = data.join("environments").join(&env).join("prefix");
    let config =
        |op: Value| json!({"environment_id":env,"runtime_id":"system-wine","operation":op});
    assert_eq!(
        core.call("configure_prefix", config(json!({"kind":"inspect"})))["status"],
        "error"
    );
    let session = core.ok("launch_tool", request(&env, json!({"kind":"winecfg"})));
    assert_eq!(
        core.wait(session["id"].as_str().unwrap())["state"],
        "exited"
    );
    let drives = prefix.join("dosdevices");
    let fonts = prefix.join("drive_c/windows/Fonts");
    fs::create_dir_all(&drives).unwrap();
    fs::create_dir_all(&fonts).unwrap();
    symlink("../drive_c", drives.join("c:")).unwrap();
    symlink("/", drives.join("z:")).unwrap();
    let source = dir.path().join("user data");
    fs::create_dir(&source).unwrap();
    let source_file = source.join("file");
    fs::write(&source_file, b"preserve").unwrap();
    let inspect = core.ok("configure_prefix", config(json!({"kind":"inspect"})));
    assert_eq!(inspect["drives"].as_array().unwrap().len(), 2);
    assert_eq!(
        core.call(
            "configure_prefix",
            config(json!({"kind":"add_drive","letter":"C","path":source}))
        )["error"]["code"],
        "invalid_drive"
    );
    let mapped = core.ok(
        "configure_prefix",
        config(json!({"kind":"add_drive","letter":"D","path":source})),
    );
    assert_eq!(mapped["drives"][1]["letter"], "D");
    assert_eq!(fs::read_link(drives.join("d:")).unwrap(), source);
    assert_eq!(
        core.call(
            "configure_prefix",
            config(json!({"kind":"add_drive","letter":"d","path":source}))
        )["error"]["code"],
        "drive_exists"
    );
    let lease = wine_cellar_core::prefix_lock::acquire(&prefix).unwrap();
    assert_eq!(
        core.call(
            "configure_prefix",
            config(json!({"kind":"remove_drive","letter":"D"}))
        )["error"]["code"],
        "environment_busy"
    );
    drop(lease);
    core.ok(
        "configure_prefix",
        config(json!({"kind":"remove_drive","letter":"D"})),
    );
    assert_eq!(fs::read(&source_file).unwrap(), b"preserve");
    assert!(!drives.join("d:").exists());
    fs::write(drives.join("e:"), b"ordinary file").unwrap();
    assert_eq!(
        core.call(
            "configure_prefix",
            config(json!({"kind":"remove_drive","letter":"E"}))
        )["error"]["code"],
        "invalid_drive"
    );
    symlink("/dev/null", drives.join("f::")).unwrap();
    assert_eq!(
        core.call(
            "configure_prefix",
            config(json!({"kind":"add_drive","letter":"F","path":source}))
        )["error"]["code"],
        "drive_exists"
    );
    let local = dir.path().join("Example font.ttf");
    let bytes = b"\x00\x01\x00\x00fixturefont";
    fs::write(&local, bytes).unwrap();
    let imported = core.ok(
        "configure_prefix",
        config(json!({"kind":"install_font","path":local})),
    );
    let name = imported["fonts"][0].as_str().unwrap();
    let copied = fonts.join(name);
    assert_eq!(fs::read(&copied).unwrap(), bytes);
    assert_eq!(
        core.call(
            "configure_prefix",
            config(json!({"kind":"install_font","path":local}))
        )["error"]["code"],
        "font_exists"
    );
    let existing = fonts.join("preexisting.ttf");
    fs::write(&existing, bytes).unwrap();
    assert_eq!(
        core.call(
            "configure_prefix",
            config(json!({"kind":"remove_font","name":"preexisting.ttf"}))
        )["error"]["code"],
        "invalid_font"
    );
    assert!(existing.exists());
    fs::write(&copied, b"\x00\x01\x00\x00tamperedfont").unwrap();
    assert_eq!(
        core.call(
            "configure_prefix",
            config(json!({"kind":"remove_font","name":name}))
        )["error"]["code"],
        "font_modified"
    );
    fs::write(&copied, bytes).unwrap();
    core.ok(
        "configure_prefix",
        config(json!({"kind":"remove_font","name":name})),
    );
    assert!(!copied.exists());
    assert_eq!(fs::read(&local).unwrap(), bytes);
    fs::rename(&fonts, prefix.join("oldfonts")).unwrap();
    symlink(&source, &fonts).unwrap();
    assert_eq!(
        core.call(
            "configure_prefix",
            config(json!({"kind":"install_font","path":local}))
        )["error"]["code"],
        "unsafe_prefix"
    );
    assert_eq!(fs::read(&source_file).unwrap(), b"preserve");
}

#[test]
fn windows_version_native_tool_requires_exclusive_session() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let path = bin.join("wine");
    let old = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        old.replace("printf 'prefix", "sleep 1\nprintf 'prefix"),
    )
    .unwrap();
    let data = dir.path().join("data");
    let mut core = Client::new(&data, &bin);
    let env = core.env();
    let session = core.ok(
        "launch_tool",
        request(&env, json!({"kind":"windows_version","version":"win7"})),
    );
    let blocked = core.call("launch_tool", request(&env, json!({"kind":"winecfg"})));
    assert_eq!(blocked["error"]["code"], "environment_busy", "{blocked}");
    assert_eq!(
        core.wait(session["id"].as_str().unwrap())["state"],
        "exited"
    );
    let ordinary = core.ok("launch_tool", request(&env, json!({"kind":"winecfg"})));
    assert_eq!(
        core.call(
            "launch_tool",
            request(&env, json!({"kind":"windows_version","version":"win10"}))
        )["error"]["code"],
        "environment_busy"
    );
    assert_eq!(
        core.wait(ordinary["id"].as_str().unwrap())["state"],
        "exited"
    );
}

#[test]
fn dependency_steps_use_supervised_verified_local_installers_and_typed_overrides() {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let mut core = Client::new(&data, &bin);
    let env = core.env();
    let source = dir.path().join("local-installer.exe");
    fs::write(&source, b"MZ synthetic fixture").unwrap();
    let sha = format!("{:x}", Sha256::digest(fs::read(&source).unwrap()));
    let yaml = format!(
        r#"Name: fixture
Description: Test Redistributable
Provider: Local Test
License: GPL-3.0
License_url: https://example.invalid/license
Dependencies: []
Steps:
  - action: install_exe
    file_name: setup.exe
    url: https://example.invalid/setup.exe
    file_checksum: {sha}
    arguments: /quiet /norestart
  - action: override_dll
    dll: vcruntime140
    type: native,builtin
  - action: run_script
    path: /bin/sh
"#
    );
    let manifest = core.ok("inspect_dependency", json!({"manifest_yaml":yaml}));
    assert_eq!(manifest["supported"], false);
    assert_eq!(manifest["steps"][0]["supported"], true);
    assert_eq!(manifest["steps"][1]["supported"], true);
    assert_eq!(manifest["steps"][2]["supported"], false);
    let mut request = json!({"environment_id":env,"runtime_id":"system-wine",
        "display":"x11","manifest_yaml":yaml,"step_index":0,"local_path":source,
        "expected_sha256":"0".repeat(64)});
    assert_eq!(
        core.call("launch_dependency_step", request.clone())["error"]["code"],
        "checksum_mismatch"
    );
    request["expected_sha256"] = json!(sha);
    request["step_index"] = json!(2);
    assert_eq!(
        core.call("launch_dependency_step", request.clone())["error"]["code"],
        "unsupported_dependency_step"
    );
    request["step_index"] = json!(0);
    let session = core.ok("launch_dependency_step", request);
    let concurrent = core.call("start_session", json!({"environment_id":env,"runtime_id":"system-wine","display":"x11","executable":source}));
    assert_eq!(
        concurrent["error"]["code"], "environment_busy",
        "{concurrent}"
    );
    let staged = std::path::PathBuf::from(session["executable"].as_str().unwrap());
    // Change the source after scheduling the installation; the staged file is independent.
    fs::write(&source, b"MZ changed contents").unwrap();
    assert_eq!(fs::read(&staged).unwrap(), b"MZ synthetic fixture");
    let id = session["id"].as_str().unwrap();
    let exited = core.wait(id);
    assert_eq!(exited["state"], "exited");
    assert_eq!(exited["exit_code"], 0);
    let logs = core.ok("session_logs", json!({"session_id":id}));
    let log = logs.to_string();
    assert!(
        log.contains("arg=</quiet>") && log.contains("arg=</norestart>"),
        "{log}"
    );
    let request = json!({"environment_id":env,"runtime_id":"system-wine",
        "display":"x11","manifest_yaml":yaml,"step_index":1});
    let session = core.ok("apply_dependency_override", request);
    let id = session["id"].as_str().unwrap();
    assert_eq!(core.wait(id)["exit_code"], 0);
    let logs = core
        .ok("session_logs", json!({"session_id":id}))
        .to_string();
    assert!(
        logs.contains("arg=<reg.exe>")
            && logs.contains("arg=<native,builtin>")
            && logs.contains("arg=<vcruntime140>"),
        "{logs}"
    );
}

#[test]
fn upstream_catalog_rejects_path_injection_and_manifest_arguments_are_restricted() {
    use wine_cellar_core::dependency::{inspect, inspect_catalog};
    let index = r#"vcredist:
  Category: Essentials
  Description: Redistributable
steam:
  Name: Steam
  Description: Game Launcher
  Category: Games
  Arch: win64
  Grade: Silver
"#;
    let entries = inspect_catalog(index, "programs").unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().any(|e| e.manifest_path == "Games/steam.yml"));
    assert!(inspect_catalog("'../escape': {Category: Essentials}", "dependencies").is_err());
    assert!(inspect_catalog("valid: {Category: '../escape'}", "dependencies").is_err());
    let yaml = r#"Name: strange
Steps:
  - action: install_exe
    file_name: setup.exe
    url: https://example.invalid/setup.exe
    arguments: /quiet;touch
  - action: install_exe
    file_name: ../setup.exe
    url: https://example.invalid/setup.exe
  - action: install_exe
    file_name: setup.exe
    url: https://example.invalid/setup.exe
    command: /bin/sh
  - action: override_dll
    dll: 'foo\bar'
    type: native,builtin
"#;
    let recipe = inspect(yaml).unwrap();
    assert!(recipe.steps.iter().all(|s| !s.supported));
}

#[test]
fn dependency_msi_and_legacy_checksum_are_checked_without_shell() {
    use md5::Md5;
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let bin = fixture(dir.path());
    let data = dir.path().join("data");
    let mut core = Client::new(&data, &bin);
    let env = core.env();
    let path = dir.path().join("fixture.msi");
    let contents = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
    fs::write(&path, contents).unwrap();
    let checksum = format!("{:x}", Md5::digest(contents));
    let sha = format!("{:x}", Sha256::digest(contents));
    let yaml = format!(
        r#"Name: msitest
Steps:
  - action: install_msi
    file_name: fixture.msi
    url: https://example.invalid/fixture.msi
    file_checksum: {checksum}
    arguments: /quiet /norestart
"#
    );
    let mut params = json!({"environment_id":env,"runtime_id":"system-wine","display":"x11",
        "manifest_yaml":yaml.replace(&checksum, &"0".repeat(32)), "step_index":0,"local_path":path,"expected_sha256":sha});
    assert_eq!(
        core.call("launch_dependency_step", params.clone())["error"]["code"],
        "checksum_mismatch"
    );
    params["manifest_yaml"] = json!(yaml.replace("/quiet /norestart", "/x evil.msi"));
    assert_eq!(
        core.call("launch_dependency_step", params.clone())["error"]["code"],
        "unsupported_dependency_step"
    );
    params["manifest_yaml"] = json!(yaml);
    let session = core.ok("launch_dependency_step", params);
    let id = session["id"].as_str().unwrap();
    assert_eq!(core.wait(id)["exit_code"], 0);
    let logs = core
        .ok("session_logs", json!({"session_id":id}))
        .to_string();
    assert!(
        logs.contains("arg=<msiexec.exe>")
            && logs.contains("arg=</i>")
            && logs.contains("arg=<fixture.msi>"),
        "{logs}"
    );
}
