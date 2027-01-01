// SPDX-License-Identifier: GPL-3.0-only
//! Services are injected individually rather than branching on the host OS in core logic.
//! Operational contracts expand when their first real vertical slice is implemented.
use crate::domain::*;

pub trait RuntimeService: Send + Sync {
    fn discover(&self) -> Result<Vec<Runtime>>;
}
pub trait StorageService: Send + Sync {
    fn list(&self) -> Result<Vec<Environment>>;
    fn create(&self, name: &str, template: Template) -> Result<Environment>;
}
pub trait DisplayService: Send + Sync {
    fn capabilities(&self) -> Vec<Capability>;
}
pub trait InputService: Send + Sync {
    fn capability(&self) -> Capability;
}
pub trait AudioService: Send + Sync {
    fn capability(&self) -> Capability;
}
pub trait ProcessService: Send + Sync {
    fn capability(&self) -> Capability;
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
