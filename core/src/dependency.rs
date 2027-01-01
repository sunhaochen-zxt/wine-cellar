// SPDX-License-Identifier: GPL-3.0-only
//! Extension contract only. No dependency catalog or automatic installation.
//! A future provider can prepare an explicitly requested installer for the
//! ordinary launch supervisor, retaining prefix and runtime identity.
use crate::{
    domain::{LaunchRequest, Result},
    native_tools::NativeToolRequest,
};
#[derive(Clone, Debug)]
pub struct DependencyInstallRequest {
    pub environment_id: String,
    pub runtime_id: String,
    pub dependency_id: String,
}
#[derive(Clone, Debug)]
pub enum DependencyInstallPlan {
    Executable(LaunchRequest),
    NativeInstaller(NativeToolRequest),
}
pub trait DependencyInstaller: Send + Sync {
    fn prepare(&self, request: &DependencyInstallRequest) -> Result<DependencyInstallPlan>;
}
