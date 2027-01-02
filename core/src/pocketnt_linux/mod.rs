// SPDX-License-Identifier: GPL-3.0-only
//! Linux PocketNT orchestration. The independent provider delegates immutable
//! release installation, fixed-engine Bottle storage, and native launcher sessions.
mod bottles;
mod fs;
mod runners;
mod sessions;

use crate::{
    domain::Result,
    engines::pocketnt::{LaunchMode, PocketBottle, PocketNtService, PocketOverview, PocketStatus},
};
use bottles::BottleStore;
use fs::{error, pages_ok};
use runners::{RunnerStore, VERSION, release};
use sessions::Sessions;
use std::path::PathBuf;

pub struct PocketNt {
    bottles: BottleStore,
    runners: RunnerStore,
    sessions: Sessions,
}

impl PocketNt {
    pub fn new(root: PathBuf) -> Self {
        let root = root.join("pocketnt");
        Self {
            bottles: BottleStore::new(&root),
            runners: RunnerStore::new(&root),
            sessions: Sessions::default(),
        }
    }
}

impl PocketNtService for PocketNt {
    fn active(&self) -> bool {
        self.runners.active() || self.sessions.active()
    }
    fn overview(&self) -> Result<PocketOverview> {
        let release = release()?;
        let locations = self.bottles.list()?;
        let ids = locations
            .iter()
            .map(|loc| loc.bottle.id.as_str())
            .collect::<Vec<_>>();
        let statuses = self.sessions.statuses(&ids)?;
        let bottles = locations
            .into_iter()
            .map(|loc| {
                let status = &statuses[&loc.bottle.id];
                PocketStatus {
                    rootfs: loc.rootfs().to_string_lossy().into_owned(),
                    initialized: loc.initialized(),
                    bottle: loc.bottle,
                    running: status.running,
                    exit_code: status.exit_code,
                }
            })
            .collect();
        Ok(PocketOverview {
            version: VERSION,
            architecture: release.arch,
            installed: self.runners.installed(),
            page_size_supported: pages_ok(),
            download_url: self.runners.url()?,
            bottles,
        })
    }
    fn create(&self, name: &str) -> Result<PocketBottle> {
        self.bottles.create(name)
    }
    fn delete(&self, id: &str, confirmed_name: &str) -> Result<()> {
        let bottle = self.bottles.get(id)?;
        if bottle.bottle.name != confirmed_name {
            return Err(error(
                "confirmation_required",
                "The confirmed Bottle name does not match",
            ));
        }
        self.sessions
            .delete_idle(&bottle, || self.bottles.delete(&bottle, confirmed_name))
    }
    fn install(&self, local_archive: Option<&str>) -> Result<()> {
        self.runners.install(local_archive)
    }
    fn launch(
        &self,
        id: &str,
        mode: LaunchMode,
        executable: Option<&str>,
        arguments: &[String],
    ) -> Result<()> {
        let bottle = self.bottles.get(id)?;
        if !pages_ok() {
            return Err(error(
                "unsupported_pages",
                "PocketNT requires 4 KiB memory pages",
            ));
        }
        if !self.runners.installed() {
            return Err(error("runner_missing", "Install PocketNT first"));
        }
        self.sessions.start(
            &self.runners.runner()?,
            &bottle,
            mode,
            executable,
            arguments,
        )
    }
    fn logs(&self, id: &str) -> Result<String> {
        self.sessions.logs(&self.bottles.get(id)?)
    }
}
