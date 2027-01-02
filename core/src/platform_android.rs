// SPDX-License-Identifier: GPL-3.0-only
//! Android's initial provider owns private Bottle metadata only. Never treat
//! Linux's process/display adapters as Android implementations.
use crate::{
    android_display::AndroidDisplay,
    android_process::AndroidProcesses,
    android_runtime::AndroidRuntime,
    components::NoComponents,
    contracts::*,
    domain::*,
    launch_settings::{LaunchSettings, SyncPreference},
    snapshots::NoSnapshots,
    storage::JsonStorage,
};
use std::path::PathBuf;

struct AndroidStorage(JsonStorage, bool);
impl StorageService for AndroidStorage {
    fn list(&self) -> Result<Vec<Environment>> {
        self.0.list()
    }
    fn create(&self, name: &str, template: Template) -> Result<Environment> {
        self.0.create(name, template)
    }
    fn rename_environment(&self, id: &str, name: &str) -> Result<Environment> {
        self.0.rename_environment(id, name)
    }
    fn set_launch_settings(
        &self,
        id: &str,
        settings: LaunchSettings,
        sync: SyncPreference,
        default_runner: Option<DefaultRunnerPreference>,
    ) -> Result<Environment> {
        self.0
            .set_launch_settings(id, settings, sync, default_runner)
    }
    fn prefix_capability(&self) -> Capability {
        Capability::new(
            Feature::PrefixStorage,
            self.1,
            "Private per-Bottle prefix; only initialized on explicit launch",
        )
    }
    fn prefix(&self, id: &str) -> Result<PathBuf> {
        if !self.1 {
            return Err(CellarError::new(
                "unsupported",
                "Package-installed Android runtime is unavailable",
            ));
        }
        self.0.prefix(id)
    }
    fn applications(&self) -> Result<Vec<Application>> {
        self.0.applications()
    }
    fn register_application(&self, name: &str, launch: LaunchRequest) -> Result<Application> {
        if !self.1 {
            return Err(CellarError::new(
                "unsupported",
                "Android runtime unavailable",
            ));
        }
        self.0.register_application(name, launch)
    }
    fn update_application(&self, id: &str, edit: ApplicationEdit) -> Result<Application> {
        self.0.update_application(id, edit)
    }
    fn update_application_settings(
        &self,
        id: &str,
        settings: LaunchSettings,
    ) -> Result<Application> {
        self.0.update_application_settings(id, settings)
    }
    fn remove_application(&self, id: &str) -> Result<()> {
        self.0.remove_application(id)
    }
}
struct AndroidDeferred;
fn unavailable(feature: Feature, provider: &str) -> Capability {
    Capability::new(feature, false, format!("{provider} not yet implemented"))
}
impl InputService for AndroidDeferred {
    fn capability(&self) -> Capability {
        unavailable(Feature::Input, "Android input bridge")
    }
}
impl AudioService for AndroidDeferred {
    fn capability(&self) -> Capability {
        unavailable(Feature::Audio, "Android audio bridge")
    }
}
impl ProcessService for AndroidDeferred {
    fn capability(&self) -> Capability {
        unavailable(Feature::ProcessManagement, "Android runtime supervisor")
    }
}
impl PlatformLifecycle for AndroidDeferred {
    fn capability(&self) -> Capability {
        unavailable(Feature::Lifecycle, "Android Wine session lifecycle")
    }
}
impl CapabilityService for AndroidDeferred {
    fn platform(&self) -> (&str, &str) {
        ("android", std::env::consts::ARCH)
    }
}
pub fn services(root: PathBuf) -> Services {
    services_with_translator(root, None)
}
pub fn services_with_translator(root: PathBuf, translator: Option<PathBuf>) -> Services {
    let runtime = AndroidRuntime::new(root.clone(), translator);
    let enabled = runtime.discovery_capability().available;
    let process: Box<dyn ProcessService> = if enabled {
        Box::new(AndroidProcesses::new())
    } else {
        Box::new(AndroidDeferred)
    };
    Services {
        runtime: Box::new(runtime),
        storage: Box::new(AndroidStorage(JsonStorage::new(root.clone()), enabled)),
        components: Box::new(NoComponents),
        snapshots: Box::new(NoSnapshots),
        display: Box::new(AndroidDisplay::new(root)),
        input: Box::new(AndroidDeferred),
        audio: Box::new(AndroidDeferred),
        process,
        lifecycle: Box::new(AndroidDeferred),
        host: Box::new(AndroidDeferred),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Core;
    use serde_json::{Value, json};
    fn call(core: &Core, method: &str, params: Value) -> Value {
        serde_json::to_value(
            core.handle(
                &json!({
                    "api_version": 1, "id": 1, "method": method, "params": params
                })
                .to_string(),
            ),
        )
        .unwrap()
    }
    #[test]
    fn android_metadata_roundtrip_no_runtime_claims() {
        let root = tempfile::tempdir().unwrap();
        let core = Core::new(services(root.path().to_path_buf()));
        let hello = call(&core, "hello", Value::Null);
        assert_eq!(hello["result"]["platform"], "android");
        for cap in hello["result"]["capabilities"].as_array().unwrap() {
            assert_eq!(cap["available"], false, "{cap}");
        }
        let env = call(
            &core,
            "create_environment",
            json!({"name":"测试 Bottle","template":"gaming"}),
        );
        assert_eq!(env["status"], "ok", "{env}");
        let id = env["result"]["id"].as_str().unwrap();
        let renamed = call(
            &core,
            "rename_environment",
            json!({"environment_id": id,"name":"改名 Bottle"}),
        );
        assert_eq!(renamed["result"]["name"], "改名 Bottle", "{renamed}");
        assert_eq!(
            call(&core, "list_runtimes", Value::Null)["result"],
            json!([])
        );
        assert_eq!(
            call(&core, "list_sessions", Value::Null)["result"],
            json!([])
        );
        let launch = call(
            &core,
            "start_session",
            json!({"environment_id":id,"runtime_id":"unavailable","executable":"/tmp/test.exe","arguments":[]}),
        );
        assert_eq!(launch["error"]["code"], "unsupported", "{launch}");
        assert!(!root.path().join("environments").exists());
        let reopened = Core::new(services(root.path().to_path_buf()));
        let list = call(&reopened, "list_environments", Value::Null);
        assert_eq!(list["result"][0]["id"], id);
        assert_eq!(list["result"][0]["name"], "改名 Bottle");
    }
}

#[cfg(test)]
mod runner_tests {
    use super::*;
    use crate::{android_runner, protocol::Core};
    use serde_json::{Value, json};
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::Path,
        thread,
        time::{Duration, Instant},
    };
    fn call(core: &Core, method: &str, params: Value) -> Value {
        serde_json::to_value(
            core.handle(
                &json!({"api_version":1,"id":1,"method":method,"params":params}).to_string(),
            ),
        )
        .unwrap()
    }
    fn wait_for_terminal(core: &Core, id: &str) -> Value {
        let start = Instant::now();
        loop {
            let sessions = call(core, "list_sessions", Value::Null);
            let item = sessions["result"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == id)
                .unwrap()
                .clone();
            if ["exited", "failed", "interrupted"].contains(&item["state"].as_str().unwrap()) {
                return item;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "session not terminal: {item}"
            );
            thread::sleep(Duration::from_millis(30));
        }
    }
    /// This opt-in host test uses real publisher WCP bytes but a fake translator
    /// to check managed process/argument/lifecycle behavior, not Wine emulation.
    #[test]
    fn android_pinned_wcp_and_managed_sessions() {
        let Ok(source) = std::env::var("CELLAR_ANDROID_WCP") else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("app");
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("runner-inbox")).unwrap();
        let archive = root.join("runner-inbox/bionic-proton.wcp.xz");
        fs::copy(source, &archive).unwrap();
        let native = tmp.path().join("native");
        fs::create_dir(&native).unwrap();
        let translator = native.join("libcellar_box64.so");
        fs::write(
            &translator,
            r#"#!/bin/sh
case "$1" in
  */bin/wineserver)
    case "$2" in -k|-k9) exit 1 ;; *) exit 0 ;; esac
    ;;
  */bin/wine)
    shift
    if [ "$1" = wineboot ]; then
      test -f "$WINEPREFIX/dosdevices/c:/windows/system32/kernel32.dll" || exit 93
      test -f "$WINEPREFIX/dosdevices/c:/windows/syswow64/kernel32.dll" || exit 94
      test -f "$WINEPREFIX/user.reg" || exit 95
      printf 'registry' > "$WINEPREFIX/system.reg"
      printf 'fixture-wineboot\n'
    elif [ "$2" = slow ]; then
      exec sleep 20
    else
      printf 'fixture-pe:%s\n' "$2"
    fi
    ;;
  *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&translator, fs::Permissions::from_mode(0o700)).unwrap();
        let core = Core::new(services_with_translator(root.clone(), Some(translator)));
        let install = call(
            &core,
            "install_runtime_archive",
            json!({"archive_path":archive}),
        );
        assert_eq!(install["status"], "ok", "{install}");
        assert_eq!(install["result"]["id"], android_runner::ID);
        let runners = call(&core, "list_runtimes", Value::Null);
        assert_eq!(runners["result"].as_array().unwrap().len(), 1);
        let wine = Path::new(runners["result"][0]["executable"].as_str().unwrap());
        assert!(fs::symlink_metadata(wine).unwrap().file_type().is_symlink());
        let env = call(
            &core,
            "create_environment",
            json!({"name":"Android bottle","template":"custom"}),
        );
        let id = env["result"]["id"].as_str().unwrap();
        let exe = root.join("测试 program.exe");
        fs::write(&exe, b"MZfixture").unwrap();
        let hello = call(&core, "hello", Value::Null);
        let caps = hello["result"]["capabilities"].as_array().unwrap();
        assert!(caps.iter().any(|c| c["feature"] == "wayland"
            && c["available"] == false
            && c["detail"].as_str().unwrap().contains("does not include")));
        assert!(caps.iter().any(|c| c["feature"] == "x11"
            && c["available"] == false
            && c["detail"].as_str().unwrap().contains("not connected")));
        let no_wayland = call(
            &core,
            "start_session",
            json!({"environment_id":id,"runtime_id":android_runner::ID,"executable":exe,"display":"wayland"}),
        );
        assert_eq!(
            no_wayland["error"]["code"], "display_driver_missing",
            "{no_wayland}"
        );
        let no_x11 = call(
            &core,
            "start_session",
            json!({"environment_id":id,"runtime_id":android_runner::ID,"executable":exe,"display":"x11"}),
        );
        assert_eq!(
            no_x11["error"]["code"], "display_provider_unavailable",
            "{no_x11}"
        );
        let start = call(
            &core,
            "start_session",
            json!({"environment_id":id,"runtime_id":android_runner::ID,"executable":exe,"arguments":["literal ; space"]}),
        );
        assert_eq!(start["status"], "ok", "{start}");
        let sid = start["result"]["id"].as_str().unwrap();
        let s = wait_for_terminal(&core, sid);
        assert_eq!(s["state"], "exited", "{s}");
        assert_eq!(s["exit_code"], 0);
        let logs = call(&core, "session_logs", json!({"session_id":sid,"after":0}));
        assert!(
            logs.to_string().contains("fixture-pe:literal ; space"),
            "{logs}"
        );
        let prefix = root.join("environments").join(id).join("prefix");
        assert!(prefix.join("system.reg").is_file());
        assert!(crate::android_prefix::initialized(&prefix));
        assert_eq!(
            fs::read_link(prefix.join("dosdevices/c:")).unwrap(),
            Path::new("../drive_c")
        );
        assert_eq!(
            fs::read_link(prefix.join("dosdevices/z:")).unwrap(),
            Path::new("/")
        );
        let runner = wine.parent().unwrap().parent().unwrap();
        for (src, dst) in [("x86_64-windows", "system32"), ("i386-windows", "syswow64")] {
            let a = runner.join("lib/wine").join(src).join("kernel32.dll");
            let b = prefix
                .join("drive_c/windows")
                .join(dst)
                .join("kernel32.dll");
            assert_eq!(fs::read(a).unwrap(), fs::read(b).unwrap());
        }
        assert!(!crate::android_prefix::seed_if_empty(&prefix, runner).unwrap());
        assert!(logs.to_string().contains("verified Bionic prefix pack"));
        let second = call(
            &core,
            "start_session",
            json!({"environment_id":id,"runtime_id":android_runner::ID,"executable":exe,"arguments":["slow"]}),
        );
        assert_eq!(second["status"], "ok", "{second}");
        let sid = second["result"]["id"].as_str().unwrap();
        let busy = call(
            &core,
            "start_session",
            json!({"environment_id":id,"runtime_id":android_runner::ID,"executable":exe,"arguments":[]}),
        );
        assert_eq!(busy["error"]["code"], "environment_busy", "{busy}");
        let stop = call(
            &core,
            "stop_session",
            json!({"session_id":sid,"mode":"force"}),
        );
        assert_eq!(stop["status"], "ok", "{stop}");
        let s = wait_for_terminal(&core, sid);
        assert_eq!(s["state"], "exited", "{s}");
        assert!(
            !prefix
                .parent()
                .unwrap()
                .join(".android-session-active")
                .exists()
        );
        fs::write(
            prefix.parent().unwrap().join(".android-session-active"),
            "interrupted",
        )
        .unwrap();
        let recovery = call(
            &core,
            "verify_prefix_recovery",
            json!({"environment_id":id}),
        );
        assert_eq!(recovery["status"], "ok", "{recovery}");
        assert!(
            !prefix
                .parent()
                .unwrap()
                .join(".android-session-active")
                .exists()
        );
        assert_eq!(
            fs::read_to_string(prefix.join("system.reg")).unwrap(),
            "registry"
        );
    }
}
