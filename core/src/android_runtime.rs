// SPDX-License-Identifier: GPL-3.0-only
//! Android Wine runtime: explicit Bionic provider, package-installed translator,
//! literal guest argv, private runner and prefix paths. Display/audio are separate.
use crate::{
    android_runner::{ID, RunnerStore},
    contracts::RuntimeService,
    domain::*,
    launch::{CommandSpec, SessionPlan},
    launch_settings::LaunchSettings,
};
use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
pub struct AndroidRuntime {
    root: PathBuf,
    translator: Option<PathBuf>,
    store: RunnerStore,
}
impl AndroidRuntime {
    pub fn new(root: PathBuf, translator: Option<PathBuf>) -> Self {
        Self {
            store: RunnerStore::new(root.clone()),
            root,
            translator,
        }
    }
    fn translator(&self) -> Result<PathBuf> {
        let path = self.translator.as_ref().ok_or_else(|| {
            CellarError::new(
                "android_translator_unavailable",
                "Package-installed Box64 is not available",
            )
        })?;
        if !path.is_absolute()
            || path.file_name().and_then(|n| n.to_str()) != Some("libcellar_box64.so")
            || !path.is_file()
        {
            return Err(CellarError::new(
                "android_translator_unavailable",
                "Package-installed Box64 is not available",
            ));
        }
        // The path is supplied exclusively by Android's nativeLibraryDir bridge.
        Ok(path.clone())
    }
    fn spec(
        &self,
        program: &Path,
        args: Vec<String>,
        base: &BTreeMap<String, String>,
        cwd: PathBuf,
    ) -> Result<CommandSpec> {
        let mut a = vec![
            program
                .to_str()
                .ok_or_else(|| CellarError::new("invalid_runtime", "Non-UTF8 runner path"))?
                .into(),
        ];
        a.extend(args);
        Ok(CommandSpec {
            program: self.translator()?,
            args: a,
            environment: base.clone(),
            unset_environment: vec![
                "LD_PRELOAD".into(),
                "LD_LIBRARY_PATH".into(),
                "DISPLAY".into(),
                "WAYLAND_DISPLAY".into(),
                "XAUTHORITY".into(),
            ],
            working_directory: Some(cwd),
        })
    }
}
impl RuntimeService for AndroidRuntime {
    fn discovery_capability(&self) -> Capability {
        let available = self.translator().is_ok();
        Capability::new(
            Feature::RuntimeDiscovery,
            available,
            if available {
                "Pinned Android/Bionic Proton runner; explicit import only"
            } else {
                "Android Box64 is not packaged in this build"
            },
        )
    }
    fn discover(&self) -> Result<Vec<Runtime>> {
        if self.translator().is_err() {
            Ok(vec![])
        } else {
            self.store.discover()
        }
    }
    fn install_runtime_archive(&self, path: &Path) -> Result<Runtime> {
        self.translator()?;
        self.store.install(path)
    }
    fn validate_managed(&self, id: &str) -> Result<()> {
        if id != ID {
            return Err(CellarError::new(
                "invalid_runtime",
                "Select the installed Bionic runner",
            ));
        }
        self.translator()?;
        self.store.verify_layout(&self.store.path())
    }
    fn plan(&self, request: &LaunchRequest, prefix: PathBuf) -> Result<SessionPlan> {
        self.validate_managed(&request.runtime_id)?;
        let exe = PathBuf::from(&request.executable);
        if !exe.is_absolute()
            || !exe
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
            || !exe.is_file()
        {
            return Err(CellarError::new(
                "invalid_executable",
                "Select an existing absolute Windows .exe",
            ));
        }
        let exe = exe.canonicalize()?;
        let mut magic = [0; 2];
        File::open(&exe)?.read_exact(&mut magic)?;
        if &magic != b"MZ" {
            return Err(CellarError::new(
                "invalid_executable",
                "Missing Windows MZ header",
            ));
        }
        if request.arguments.len() > 128
            || request
                .arguments
                .iter()
                .any(|a| a.len() > 8192 || a.contains('\0'))
        {
            return Err(CellarError::new(
                "invalid_arguments",
                "Invalid literal guest arguments",
            ));
        }
        let root = self.store.path().canonicalize()?;
        let wine = root.join("bin/wine");
        let server = root.join("bin/wineserver");
        let mut base = BTreeMap::new();
        for (key, path) in [
            ("HOME", self.root.join("android-home")),
            ("TMPDIR", self.root.join("android-tmp")),
            ("WINEPREFIX", prefix.clone()),
            ("WINELOADER", wine.clone()),
            ("WINESERVER", server.clone()),
            ("PREFIX", root.clone()),
            ("BOX64_PATH", root.join("bin")),
            ("BOX64_LD_LIBRARY_PATH", root.join("lib/wine/x86_64-unix")),
        ] {
            if key == "HOME" || key == "TMPDIR" {
                fs::create_dir_all(&path)?;
                if fs::symlink_metadata(&path)?.file_type().is_symlink() {
                    return Err(CellarError::new(
                        "unsafe_path",
                        "Unsafe private runtime directory",
                    ));
                }
            }
            base.insert(
                key.into(),
                path.to_str()
                    .ok_or_else(|| CellarError::new("invalid_path", "Path must be UTF-8"))?
                    .into(),
            );
        }
        base.insert(
            "PATH".into(),
            format!("{}:/system/bin", root.join("bin").display()),
        );
        for (k, v) in [
            ("BOX64_DYNAREC", "1"),
            ("BOX64_DYNACACHE", "0"),
            ("BOX64_LOG", "0"),
            ("BOX64_NOBANNER", "1"),
            ("BOX64_NORCFILES", "1"),
            ("WINEDLLOVERRIDES", "mscoree,mshtml="),
            ("PROTON_NO_NTSYNC", "1"),
            // Match the successful device diagnostic until sync providers are validated.
            ("WINEESYNC", "0"),
            ("WINEFSYNC", "0"),
            ("LC_ALL", "C.UTF-8"),
            ("WINEDEBUG", "fixme-all,warn-all,err+all"),
        ] {
            base.insert(k.into(), v.into());
        }
        if let Some(debug) = &request.wine_debug {
            if debug.len() > 512 || debug.contains(['\0', '\n']) {
                return Err(CellarError::new("invalid_debug", "Invalid WINEDEBUG"));
            }
            base.insert("WINEDEBUG".into(), debug.clone());
        }
        let mut argv = vec![
            exe.to_str()
                .ok_or_else(|| CellarError::new("invalid_executable", "Path must be UTF-8"))?
                .into(),
        ];
        argv.extend(request.arguments.clone());
        let control = |program: &Path, args: &[&str]| {
            self.spec(
                program,
                args.iter().map(|s| s.to_string()).collect(),
                &base,
                prefix.clone(),
            )
        };
        Ok(SessionPlan {
            prefix: prefix.clone(),
            init: if crate::android_prefix::initialized(&prefix) {
                None
            } else {
                Some(control(&wine, &["wineboot", "-i"])?)
            },
            launch: self.spec(
                &wine,
                argv,
                &base,
                exe.parent().unwrap_or(&prefix).to_path_buf(),
            )?,
            pre_launch: None,
            post_launch: None,
            wait: control(&server, &["-w"])?,
            graceful_stop: control(&server, &["-k"])?,
            force_stop: control(&server, &["-k9"])?,
            windows_probe: None,
            dxvk: None,
            vkd3d: None,
            nvapi: None,
        })
    }
    fn prefix_diagnostics(&self, prefix: &Path) -> Result<PrefixDiagnostics> {
        let parent = prefix
            .parent()
            .ok_or_else(|| CellarError::new("invalid_prefix", "Missing prefix parent"))?;
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(libc::O_NOFOLLOW)
            .open(parent.join(".android-session.lock"))?;
        let bound = crate::runner_binding::read(parent)?;
        let acquired = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
        if !acquired {
            return Ok(PrefixDiagnostics {
                status: PrefixStatus::Leased,
                recorded_runtime_id: bound,
                can_verify_recovery: false,
                detail: "Android session owns the prefix".into(),
            });
        }
        let interrupted = fs::symlink_metadata(parent.join(".android-session-active")).is_ok();
        Ok(PrefixDiagnostics {
            status: if interrupted {
                PrefixStatus::RecoveryRequired
            } else {
                PrefixStatus::Untracked
            },
            recorded_runtime_id: bound,
            can_verify_recovery: interrupted,
            detail: if interrupted {
                "Interrupted Android session; verify stopped before reuse".into()
            } else {
                "No Android session marker".into()
            },
        })
    }
    fn verify_prefix_recovery(&self, prefix: &Path) -> Result<PrefixDiagnostics> {
        let parent = prefix
            .parent()
            .ok_or_else(|| CellarError::new("invalid_prefix", "Missing prefix parent"))?;
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(libc::O_NOFOLLOW)
            .open(parent.join(".android-session.lock"))?;
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(CellarError::new("environment_busy", "Prefix is in use"));
        }
        let mark = parent.join(".android-session-active");
        if !fs::symlink_metadata(&mark).is_ok() {
            drop(lock);
            return self.prefix_diagnostics(prefix);
        }
        if !fs::symlink_metadata(&mark)?.is_file()
            || fs::symlink_metadata(&mark)?.file_type().is_symlink()
        {
            return Err(CellarError::new("unsafe_prefix", "Invalid session marker"));
        }
        if crate::runner_binding::read(parent)?.as_deref() != Some(ID) {
            return Err(CellarError::new(
                "runner_locked",
                "Interrupted prefix runner is unknown",
            ));
        }
        self.validate_managed(ID)?;
        let runner = self.store.path().canonicalize()?;
        let translator = self.translator()?;
        let mut child = std::process::Command::new(translator)
            .arg(runner.join("bin/wineserver"))
            .arg("-w")
            .env("WINEPREFIX", prefix)
            .env("HOME", self.root.join("android-home"))
            .env("TMPDIR", self.root.join("android-tmp"))
            .env("PREFIX", &runner)
            .env("BOX64_PATH", runner.join("bin"))
            .env("BOX64_LD_LIBRARY_PATH", runner.join("lib/wine/x86_64-unix"))
            .env("PROTON_NO_NTSYNC", "1")
            .env("WINEESYNC", "0")
            .env("WINEFSYNC", "0")
            .env("BOX64_DYNACACHE", "0")
            .env_remove("LD_PRELOAD")
            .env_remove("LD_LIBRARY_PATH")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        let start = std::time::Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(CellarError::new(
                        "recovery_required",
                        "Could not verify wineserver stopped",
                    ));
                }
                break;
            }
            if start.elapsed() > std::time::Duration::from_secs(3) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(CellarError::new(
                    "environment_busy",
                    "Private wineserver still active; nothing was terminated",
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        fs::remove_file(mark)?;
        drop(lock);
        self.prefix_diagnostics(prefix)
    }
    fn configure_game_tools(
        &self,
        defaults: &LaunchSettings,
        overrides: &LaunchSettings,
        plan: &mut SessionPlan,
    ) -> Result<()> {
        let (hud, mode) = defaults.effective_game_tools(overrides);
        if hud == Some(true)
            || mode == Some(true)
            || overrides.gamescope.or(defaults.gamescope) == Some(true)
            || defaults.host_commands_requested()
            || overrides.host_commands_requested()
        {
            return Err(CellarError::new(
                "unsupported",
                "Android native host hooks and Linux performance tools are unavailable",
            ));
        }
        for settings in [defaults, overrides] {
            for key in settings.environment.keys() {
                let k = key.to_ascii_uppercase();
                if k.starts_with("BOX64_")
                    || k.starts_with("PROTON_")
                    || [
                        "PREFIX",
                        "TMPDIR",
                        "TMP",
                        "TEMP",
                        "LC_ALL",
                        "LANG",
                        "WINELOADERNOEXEC",
                    ]
                    .contains(&k.as_str())
                {
                    return Err(CellarError::new(
                        "invalid_launch_settings",
                        format!("{key} is provider-controlled"),
                    ));
                }
            }
        }
        if plan
            .launch
            .environment
            .get("WINEESYNC")
            .is_some_and(|v| v == "1")
            || plan
                .launch
                .environment
                .get("WINEFSYNC")
                .is_some_and(|v| v == "1")
            || plan
                .launch
                .environment
                .get("WINENTSYNC")
                .is_some_and(|v| v == "1")
        {
            return Err(CellarError::new(
                "sync_unavailable",
                "Android fast synchronization has not been verified",
            ));
        }
        // Retain the validated server-mode baseline for this initial provider.
        for spec in plan.commands_mut() {
            for k in ["WINEESYNC", "WINEFSYNC", "WINENTSYNC"] {
                spec.unset_environment.retain(|v| v != k);
                spec.environment.insert(k.into(), "0".into());
            }
        }
        Ok(())
    }
}
