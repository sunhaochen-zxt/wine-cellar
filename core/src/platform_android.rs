// SPDX-License-Identifier: GPL-3.0-only
//! Android's initial provider owns private Bottle metadata only. Never treat
//! Linux's process/display adapters as Android implementations.
use crate::{
    components::NoComponents,
    contracts::*,
    domain::*,
    launch_settings::{LaunchSettings, SyncPreference},
    snapshots::NoSnapshots,
    storage::JsonStorage,
};
use std::path::PathBuf;

struct AndroidStorage(JsonStorage);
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
    // In particular, do not create the prefix directory or allow saved EXEs
    // to reference Android paths before a real runtime and SAF provider exist.
}
struct AndroidRuntime;
impl RuntimeService for AndroidRuntime {
    fn discovery_capability(&self) -> Capability {
        unavailable(Feature::RuntimeDiscovery, "Android runner provider")
    }
    fn discover(&self) -> Result<Vec<Runtime>> {
        Ok(vec![])
    }
}
struct AndroidDeferred;
fn unavailable(feature: Feature, provider: &str) -> Capability {
    Capability::new(feature, false, format!("{provider} not yet implemented"))
}
impl DisplayService for AndroidDeferred {
    fn capabilities(&self) -> Vec<Capability> {
        vec![
            unavailable(Feature::Wayland, "Embedded Wayland compositor"),
            unavailable(Feature::X11, "Embedded X11 server"),
        ]
    }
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
    Services {
        runtime: Box::new(AndroidRuntime),
        storage: Box::new(AndroidStorage(JsonStorage::new(root))),
        components: Box::new(NoComponents),
        snapshots: Box::new(NoSnapshots),
        display: Box::new(AndroidDeferred),
        input: Box::new(AndroidDeferred),
        audio: Box::new(AndroidDeferred),
        process: Box::new(AndroidDeferred),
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
