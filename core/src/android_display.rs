// SPDX-License-Identifier: GPL-3.0-only
//! Display is independent of the runner. A driver in a WCP is necessary
//! but not sufficient: no graphical capability is advertised without an
//! actually connected Android display provider.
use crate::{
    android_runner::RunnerStore,
    contracts::DisplayService,
    domain::{Capability, CellarError, DisplayPreference, Feature, Result},
    launch::SessionPlan,
};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Drivers {
    x11: bool,
    wayland: bool,
}
impl Drivers {
    fn inspect(root: &Path) -> Self {
        let pair = |name: &str| {
            // We require the matching PE and Unix driver from the same
            // installed runner; never mix drivers copied across Proton builds.
            ["x86_64", "aarch64"].into_iter().any(|arch| {
                root.join(format!("lib/wine/{arch}-windows/{name}.drv"))
                    .is_file()
                    && root
                        .join(format!("lib/wine/{arch}-unix/{name}.so"))
                        .is_file()
            })
        };
        Self {
            x11: pair("winex11"),
            wayland: pair("winewayland"),
        }
    }
}
pub struct AndroidDisplay {
    store: RunnerStore,
}
impl AndroidDisplay {
    pub fn new(root: PathBuf) -> Self {
        Self {
            store: RunnerStore::new(root),
        }
    }
    fn capabilities_for(&self, drivers: Drivers) -> Vec<Capability> {
        vec![
            Capability::new(
                Feature::Wayland,
                false,
                if drivers.wayland {
                    "Matching Wine Wayland driver found; Android compositor not connected"
                } else {
                    "Installed runner does not include a matching Wine Wayland driver; select a Wayland-enabled Android runner"
                },
            ),
            Capability::new(
                Feature::X11,
                false,
                if drivers.x11 {
                    "Wine X11 client driver found; Android X server not connected"
                } else {
                    "Installed runner does not include a matching Wine X11 driver"
                },
            ),
        ]
    }
}
impl DisplayService for AndroidDisplay {
    fn capabilities(&self) -> Vec<Capability> {
        self.capabilities_for(Drivers::inspect(&self.store.path()))
    }
    fn configure(&self, preference: DisplayPreference, _plan: &mut SessionPlan) -> Result<()> {
        if preference == DisplayPreference::Auto {
            // Headless console launches remain available. Nothing is advertised
            // as graphical until a real provider is wired and validated.
            return Ok(());
        }
        let drivers = Drivers::inspect(&self.store.path());
        let (found, label) = match preference {
            DisplayPreference::Wayland => (drivers.wayland, "Wayland"),
            DisplayPreference::X11 => (drivers.x11, "X11"),
            DisplayPreference::Auto => unreachable!(),
        };
        if !found {
            return Err(CellarError::new(
                "display_driver_missing",
                format!(
                    "The selected Android runner does not have the matching {label} client driver"
                ),
            ));
        }
        Err(CellarError::new(
            "display_provider_unavailable",
            format!(
                "The Wine {label} driver exists, but its Android display provider is not connected"
            ),
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn driver_requires_matching_pair_and_reports_not_connected() {
        let root = tempfile::tempdir().unwrap();
        let store = RunnerStore::new(root.path().into());
        let runner = store.path();
        let windows = runner.join("lib/wine/x86_64-windows");
        let unix = runner.join("lib/wine/x86_64-unix");
        fs::create_dir_all(&windows).unwrap();
        fs::create_dir_all(&unix).unwrap();
        fs::write(windows.join("winex11.drv"), b"fixture").unwrap();
        assert_eq!(Drivers::inspect(&runner), Drivers::default());
        fs::write(unix.join("winex11.so"), b"fixture").unwrap();
        let drivers = Drivers::inspect(&runner);
        assert!(drivers.x11 && !drivers.wayland);
        let display = AndroidDisplay::new(root.path().into());
        let caps = display.capabilities();
        assert!(caps.iter().all(|c| !c.available));
        assert!(caps[0].detail.contains("does not include"));
        assert!(caps[1].detail.contains("not connected"));
    }
}
