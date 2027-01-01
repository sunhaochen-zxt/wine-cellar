// SPDX-License-Identifier: GPL-3.0-only
use crate::{contracts::Services, domain::*};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
pub struct Request {
    pub api_version: u32,
    pub id: u64,
    #[serde(flatten)]
    pub action: Action,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Action {
    Hello,
    ListEnvironments,
    CreateEnvironment { name: String, template: Template },
    ListRuntimes,
}
#[derive(Debug, Serialize)]
pub struct Response {
    pub api_version: u32,
    pub id: Option<u64>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    Ok { result: Value },
    Error { error: CellarError },
}
pub struct Core {
    services: Services,
}

impl Core {
    pub fn new(services: Services) -> Self {
        Self { services }
    }

    pub fn handle(&self, input: &str) -> Response {
        let parsed = match serde_json::from_str::<Value>(input) {
            Ok(value) => value,
            Err(error) => {
                return Response {
                    api_version: API_VERSION,
                    id: None,
                    outcome: Outcome::Error {
                        error: error.into(),
                    },
                };
            }
        };
        let id = parsed.get("id").and_then(Value::as_u64);
        let result = serde_json::from_value::<Request>(parsed)
            .map_err(|e| CellarError::new("invalid_request", e.to_string()))
            .and_then(|request| {
                if request.api_version != API_VERSION {
                    return Err(CellarError::new(
                        "unsupported_api",
                        format!("Core supports API version {API_VERSION}"),
                    ));
                }
                self.dispatch(request.action)
            });
        Response {
            api_version: API_VERSION,
            id,
            outcome: match result {
                Ok(result) => Outcome::Ok { result },
                Err(error) => Outcome::Error { error },
            },
        }
    }

    fn dispatch(&self, action: Action) -> Result<Value> {
        Ok(match action {
            Action::Hello => {
                let (platform, architecture) = self.services.host.platform();
                let mut capabilities = vec![
                    Capability::new(
                        Feature::RuntimeDiscovery,
                        true,
                        "Discover executables on host PATH (not yet launched)",
                    ),
                    Capability::new(
                        Feature::PrefixStorage,
                        false,
                        "Environment metadata storage is implemented; Wine prefix initialization pending",
                    ),
                ];
                capabilities.extend(self.services.display.capabilities());
                capabilities.extend([
                    self.services.input.capability(),
                    self.services.audio.capability(),
                    self.services.process.capability(),
                    self.services.lifecycle.capability(),
                ]);
                json!(HostInfo {
                    platform: platform.into(),
                    architecture: architecture.into(),
                    capabilities
                })
            }
            Action::ListRuntimes => json!(self.services.runtime.discover()?),
            Action::ListEnvironments => json!(self.services.storage.list()?),
            Action::CreateEnvironment { name, template } => {
                json!(self.services.storage.create(&name, template)?)
            }
        })
    }
}
