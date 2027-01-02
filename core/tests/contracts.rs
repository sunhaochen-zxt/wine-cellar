// SPDX-License-Identifier: GPL-3.0-only
//! Deterministic provider fixture: it requires no Wine, compositor or system tools.
use serde_json::{Value, json};
use std::sync::Mutex;
use wine_cellar_core::{contracts::*, domain::*, protocol::Core};

struct MockRuntime;
impl RuntimeService for MockRuntime {
    fn discover(&self) -> Result<Vec<Runtime>> {
        Ok(vec![Runtime {
            id: "mock".into(),
            name: "Mock runtime".into(),
            executable: "/mock/wine".into(),
        }])
    }
}
#[derive(Default)]
struct MockStorage(Mutex<Vec<Environment>>);
impl StorageService for MockStorage {
    fn list(&self) -> Result<Vec<Environment>> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn create(&self, name: &str, template: Template) -> Result<Environment> {
        let mut records = self.0.lock().unwrap();
        let env = Environment {
            id: format!("mock-{}", records.len()),
            name: name.into(),
            template,
            dxvk: None,
            vkd3d: None,
            nvapi: None,
            launch_settings: Default::default(),
            sync: Default::default(),
            managed_runtime_id: None,
            default_runtime_id: None,
            ignored_programs: vec![],
        };
        records.push(env.clone());
        Ok(env)
    }
}

struct MockHost;
impl CapabilityService for MockHost {
    fn platform(&self) -> (&str, &str) {
        ("mock", "test")
    }
}
impl DisplayService for MockHost {
    fn capabilities(&self) -> Vec<Capability> {
        vec![Capability::new(Feature::Wayland, false, "Mock display")]
    }
}
impl InputService for MockHost {
    fn capability(&self) -> Capability {
        Capability::new(Feature::Input, false, "Mock input")
    }
}
impl AudioService for MockHost {
    fn capability(&self) -> Capability {
        Capability::new(Feature::Audio, false, "Mock audio")
    }
}
impl ProcessService for MockHost {
    fn capability(&self) -> Capability {
        Capability::new(Feature::ProcessManagement, false, "Mock process")
    }
}
impl PlatformLifecycle for MockHost {
    fn capability(&self) -> Capability {
        Capability::new(Feature::Lifecycle, false, "Mock lifecycle")
    }
}

#[test]
fn protocol_accepts_independent_provider_implementations() {
    let core = Core::new(Services {
        pocketnt: None,
        wine: WineServices {
            runtime: Box::new(MockRuntime),
            components: Box::new(wine_cellar_core::components::NoComponents),
            storage: Box::new(MockStorage::default()),
            snapshots: Box::new(wine_cellar_core::snapshots::NoSnapshots),
            display: Box::new(MockHost),
            process: Box::new(MockHost),
        },
        input: Box::new(MockHost),
        audio: Box::new(MockHost),
        lifecycle: Box::new(MockHost),
        host: Box::new(MockHost),
    });
    let call = |value: Value| serde_json::to_value(core.handle(&value.to_string())).unwrap();
    assert_eq!(
        call(json!({"api_version":1,"id":1,"method":"hello"}))["result"]["platform"],
        "mock"
    );
    let engines = call(json!({"api_version":1,"id":10,"method":"list_engines"}));
    assert_eq!(engines["result"][0]["engine"], "wine");
    assert_eq!(engines["result"][0]["environment_format"], "wine_prefix");
    assert_eq!(engines["result"][1]["engine"], "pocketnt");
    assert_eq!(engines["result"][1]["available"], false);
    let unsupported = call(json!({"api_version":1,"id":11,"method":"pocketnt_overview"}));
    assert_eq!(unsupported["status"], "error");
    assert_eq!(unsupported["error"]["code"], "unsupported");
    assert_eq!(
        call(json!({"api_version":1,"id":2,"method":"list_runtimes"}))["result"][0]["id"],
        "mock"
    );
    assert_eq!(
        call(
            json!({"api_version":1,"id":3,"method":"create_environment","params":{"name":"App","template":"application"}})
        )["result"]["id"],
        "mock-0"
    );
    assert_eq!(
        call(json!({"api_version":1,"id":4,"method":"list_environments"}))["result"][0]["name"],
        "App"
    );
}
