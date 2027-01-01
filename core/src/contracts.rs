// SPDX-License-Identifier: GPL-3.0-only
//! Services are injected individually rather than branching on the host OS in core logic.
//! Operational contracts expand when their first real vertical slice is implemented.
use crate::{domain::*, launch::SessionPlan};
use std::path::PathBuf;

pub trait RuntimeService: Send + Sync {
    fn discover(&self) -> Result<Vec<Runtime>>;
    fn plan(&self, _request: &LaunchRequest, _prefix: PathBuf) -> Result<SessionPlan> {
        Err(CellarError::new(
            "unsupported",
            "Runtime launch is not supported by this provider",
        ))
    }
}
pub trait StorageService: Send + Sync {
    fn list(&self) -> Result<Vec<Environment>>;
    fn create(&self, name: &str, template: Template) -> Result<Environment>;
    fn prefix(&self, _environment_id: &str) -> Result<PathBuf> {
        Err(CellarError::new(
            "unsupported",
            "Prefix storage is not supported by this provider",
        ))
    }
    fn prefix_capability(&self) -> Capability {
        Capability::new(
            Feature::PrefixStorage,
            false,
            "Prefix storage is not supported",
        )
    }
}
pub trait DisplayService: Send + Sync {
    fn capabilities(&self) -> Vec<Capability>;
    fn configure(&self, _preference: DisplayPreference, _plan: &mut SessionPlan) -> Result<()> {
        Ok(())
    }
}
pub trait InputService: Send + Sync {
    fn capability(&self) -> Capability;
}
pub trait AudioService: Send + Sync {
    fn capability(&self) -> Capability;
}
pub trait ProcessService: Send + Sync {
    fn capability(&self) -> Capability;
    fn start(&self, _request: LaunchRequest, _plan: SessionPlan) -> Result<Session> {
        Err(CellarError::new(
            "unsupported",
            "Runtime sessions are not supported by this provider",
        ))
    }
    fn list(&self) -> Result<Vec<Session>> {
        Ok(vec![])
    }
    fn logs(&self, _id: &str, _after: u64) -> Result<SessionLogs> {
        Err(CellarError::new(
            "unsupported",
            "Session logs are not supported",
        ))
    }
    fn stop(&self, _id: &str, _mode: StopMode) -> Result<Session> {
        Err(CellarError::new(
            "unsupported",
            "Session stop is not supported",
        ))
    }
}
pub trait PlatformLifecycle: Send + Sync {
    fn capability(&self) -> Capability;
}
pub trait CapabilityService: Send + Sync {
    fn platform(&self) -> (&str, &str);
}

pub struct Services {
    pub runtime: Box<dyn RuntimeService>,
    pub storage: Box<dyn StorageService>,
    pub display: Box<dyn DisplayService>,
    pub input: Box<dyn InputService>,
    pub audio: Box<dyn AudioService>,
    pub process: Box<dyn ProcessService>,
    pub lifecycle: Box<dyn PlatformLifecycle>,
    pub host: Box<dyn CapabilityService>,
}
