// SPDX-License-Identifier: GPL-3.0-only
use crate::{contracts::StorageService, domain::*};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize)]
struct Catalog {
    schema_version: u32,
    environments: Vec<Environment>,
    #[serde(default)]
    applications: Vec<Application>,
}

pub struct JsonStorage {
    root: PathBuf,
}

impl JsonStorage {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn describe_binding(&self, environment: &mut Environment) -> Result<()> {
        #[cfg(unix)]
        if environment.id.starts_with("env-")
            && environment
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            let base = self.root.join("environments");
            let parent = base.join(&environment.id);
            if fs::symlink_metadata(&base).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
                && fs::symlink_metadata(&parent)
                    .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
            {
                environment.managed_runtime_id = crate::runner_binding::read(&parent)?;
            }
        }
        Ok(())
    }

    // OS advisory lock serializes writers across separate manager processes.
    fn lock_catalog(&self) -> Result<File> {
        fs::create_dir_all(&self.root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let meta = fs::metadata(&self.root)?;
            if !meta.is_dir()
                || meta.uid() != unsafe { libc::geteuid() }
                || meta.mode() & 0o022 != 0
            {
                return Err(CellarError::new(
                    "unsafe_catalog",
                    "Storage directory must be owned and not writable by other users",
                ));
            }
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        let file = open_catalog_file(&mut options, &self.root.join(".catalog.lock"))?;
        file.lock()?;
        Ok(file)
    }

    fn path(&self) -> PathBuf {
        self.root.join("environments.json")
    }

    fn load(&self) -> Result<Catalog> {
        let mut options = OpenOptions::new();
        options.read(true);
        let file = match open_catalog_file(&mut options, &self.path()) {
            Ok(file) => file,
            Err(error) if error.code == "catalog_absent" => {
                return Ok(Catalog {
                    schema_version: SCHEMA_VERSION,
                    environments: vec![],
                    applications: vec![],
                });
            }
            Err(error) => return Err(error),
        };
        let mut content = Vec::new();
        (&file).read_to_end(&mut content)?;
        let mut catalog: Catalog = serde_json::from_slice(&content)?;
        if (1..SCHEMA_VERSION).contains(&catalog.schema_version) {
            catalog.schema_version = SCHEMA_VERSION;
        }
        if catalog.schema_version != SCHEMA_VERSION {
            return Err(CellarError::new(
                "unsupported_schema",
                "Environment catalog has an unsupported schema version",
            ));
        }
        for environment in &catalog.environments {
            crate::programs::validate_ignored(&environment.ignored_programs)?;
        }
        Ok(catalog)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn cleanup_catalog(&self) -> Result<Vec<Application>> {
        Ok(self.load()?.applications)
    }

    fn save(&self, catalog: &Catalog) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let nonce = timestamp()?;
        let tmp = self
            .root
            .join(format!(".environments-{}-{nonce}.tmp", std::process::id()));
        let result = (|| -> Result<()> {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&tmp)?;
            file.write_all(&serde_json::to_vec_pretty(catalog)?)?;
            file.sync_all()?;
            fs::rename(&tmp, self.path())?;
            // Persist the rename on Linux; no externally supplied paths are used here.
            #[cfg(unix)]
            fs::File::open(&self.root)?.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
}

/// Catalog and lease files are private to exactly one local data root.
/// A symbolic/hard link to another library must not be treated as the
/// current library (or silently replaced by a subsequent atomic write).
fn open_catalog_file(options: &mut OpenOptions, path: &Path) -> Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .mode(0o600);
    }
    let file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(CellarError::new("catalog_absent", "Catalog file absent"));
        }
        #[cfg(unix)]
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => {
            return Err(CellarError::new(
                "unsafe_catalog",
                "Catalog and lock files must not be symbolic links",
            ));
        }
        Err(error) => return Err(error.into()),
    };
    let meta = file.metadata()?;
    let valid = meta.is_file();
    #[cfg(unix)]
    let valid = {
        use std::os::unix::fs::MetadataExt;
        valid
            && meta.uid() == unsafe { libc::geteuid() }
            && meta.nlink() == 1
            && meta.mode() & 0o022 == 0
    };
    if !valid {
        return Err(CellarError::new(
            "unsafe_catalog",
            "Catalog and lock files must be owned regular files, not shared with another library",
        ));
    }
    Ok(file)
}

fn timestamp() -> Result<u128> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .map_err(|_| CellarError::new("clock_error", "System clock is before Unix epoch"))
}

pub fn validate_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(CellarError::new(
            "invalid_name",
            "Enter a name of 1–80 characters without control characters",
        ));
    }
    Ok(name)
}

fn validate_executable(executable: &str) -> Result<()> {
    let path = Path::new(executable);
    if !path.is_absolute()
        || !path.is_file()
        || !path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|v| v.eq_ignore_ascii_case("exe"))
    {
        return Err(CellarError::new(
            "invalid_executable",
            "Select an existing absolute EXE path",
        ));
    }
    Ok(())
}

pub(crate) fn validate_saved_launch(launch: &LaunchRequest) -> Result<()> {
    launch.launch_settings.validate()?;
    if launch.runtime_id.is_empty()
        || launch.runtime_id.len() > 128
        || launch.runtime_id.chars().any(char::is_control)
        || launch.arguments.len() > 128
        || launch
            .arguments
            .iter()
            .any(|a| a.len() > 8192 || a.contains('\0'))
        || launch
            .wine_debug
            .as_ref()
            .is_some_and(|d| d.len() > 512 || d.contains('\0') || d.contains('\n'))
    {
        return Err(CellarError::new(
            "invalid_arguments",
            "Invalid saved launch configuration",
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
impl JsonStorage {
    /// Discovery never creates an empty Wine prefix. The original lease
    /// prevents manager sessions, migrations and snapshot exchange during
    /// a scan/add; external applications remain outside manager control.
    fn discovery_prefix(&self, id: &str) -> Result<Option<(PathBuf, File)>> {
        if !id.starts_with("env-")
            || id.len() > 120
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(CellarError::new(
                "invalid_environment",
                "Invalid environment ID",
            ));
        }
        let mut prefix = self.root.canonicalize()?;
        crate::deletion_linux::ensure_clear(&prefix, id)?;
        for part in ["environments", id, "prefix"] {
            prefix.push(part);
            if crate::deletion_linux::metadata(&prefix)?.is_none() {
                return Ok(None);
            }
            crate::snapshot_linux::plain_dir(&prefix, false)?;
        }
        let lease = crate::prefix_lock::acquire(&prefix)?;
        Ok(Some((prefix, lease)))
    }
    fn discovery_report(
        &self,
        catalog: &Catalog,
        id: &str,
        prefix: &Path,
    ) -> Result<crate::programs::ProgramDiscovery> {
        let environment = catalog
            .environments
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        let mut report = crate::programs_linux::scan(prefix)?;
        for candidate in &mut report.candidates {
            candidate.ignored = environment.ignored_programs.contains(&candidate.id);
            candidate.saved_application_id = catalog
                .applications
                .iter()
                .find(|app| {
                    app.launch.environment_id == id
                        && app.launch.executable == candidate.executable
                        && app.launch.arguments == candidate.arguments
                        && app.launch.launch_settings.working_directory
                            == candidate.working_directory
                })
                .map(|app| app.id.clone());
        }
        Ok(report)
    }

    pub(crate) fn portable_metadata(&self, id: &str) -> Result<(Environment, Vec<Application>)> {
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let mut environment = catalog
            .environments
            .into_iter()
            .find(|e| e.id == id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        self.describe_binding(&mut environment)?;
        catalog
            .applications
            .retain(|a| a.launch.environment_id == id);
        Ok((environment, catalog.applications))
    }
    /// Called only while the exclusive usage gate and original prefix lease
    /// are held. A non-deletion_pending error means publication is known not
    /// to have happened, so the caller may roll the staged tree back.
    pub(crate) fn delete_catalog_entry(&self, id: &str, confirmed_name: &str) -> Result<()> {
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let environment = catalog
            .environments
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        if environment.name != confirmed_name {
            return Err(CellarError::new(
                "environment_changed",
                "Environment name changed; confirm the new name",
            ));
        }
        catalog.environments.retain(|e| e.id != id);
        catalog
            .applications
            .retain(|a| a.launch.environment_id != id);
        if let Err(err) = self.save(&catalog) {
            match self.load() {
                Ok(current) if current.environments.iter().any(|e| e.id == id) => return Err(err),
                _ => {
                    return Err(CellarError::new(
                        "deletion_pending",
                        format!("Catalog deletion durability is uncertain: {}", err.message),
                    ));
                }
            }
        }
        Ok(())
    }
    /// Publish a validated new environment, never exchange or overwrite an
    /// existing directory. A catalog-save failure retains an orphan only if
    /// the successful catalog publication cannot be ruled out.
    pub(crate) fn publish_portable(
        &self,
        environment: Environment,
        applications: Vec<Application>,
        stage: &Path,
        destination: &Path,
    ) -> Result<()> {
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        if catalog
            .environments
            .iter()
            .any(|e| e.id == environment.id || e.name.eq_ignore_ascii_case(&environment.name))
        {
            return Err(CellarError::new(
                "duplicate_name",
                "Choose a new environment name; existing environments are never overwritten",
            ));
        }
        if applications
            .iter()
            .any(|a| catalog.applications.iter().any(|old| old.id == a.id))
        {
            return Err(CellarError::new(
                "id_conflict",
                "Retry importing environment",
            ));
        }
        let expected = self
            .root
            .canonicalize()?
            .join("environments")
            .join(&environment.id);
        if destination != expected || stage.parent().and_then(Path::parent) != destination.parent()
        {
            return Err(CellarError::new(
                "invalid_backup",
                "Unexpected staging or destination path",
            ));
        }
        crate::snapshot_linux::rename_flags(stage, destination, libc::RENAME_NOREPLACE)?;
        if let Err(err) = crate::snapshot_linux::sync_dir(destination.parent().unwrap()) {
            let _ = crate::snapshot_linux::rename_flags(destination, stage, libc::RENAME_NOREPLACE);
            return Err(err);
        }
        let id = environment.id.clone();
        catalog.environments.push(environment);
        catalog.applications.extend(applications);
        if let Err(err) = self.save(&catalog) {
            match self.load() {
                Ok(published) if published.environments.iter().any(|e| e.id == id) => {
                    // Catalog rename happened, but durability sync failed. The
                    // new environment is retained; do not destroy its data.
                    return Err(CellarError::new(
                        "backup_publication_pending",
                        format!(
                            "Imported environment may already be present; inspect {id}: {}",
                            err.message
                        ),
                    ));
                }
                Ok(_) => {
                    if crate::snapshot_linux::rename_flags(
                        destination,
                        stage,
                        libc::RENAME_NOREPLACE,
                    )
                    .is_err()
                    {
                        return Err(CellarError::new(
                            "backup_publication_pending",
                            format!("Catalog save failed; staged environment {id} retained"),
                        ));
                    }
                }
                Err(_) => {
                    return Err(CellarError::new(
                        "backup_publication_pending",
                        format!(
                            "Cannot verify catalog publication; imported directory {id} retained"
                        ),
                    ));
                }
            }
            return Err(err);
        }
        Ok(())
    }
}

impl StorageService for JsonStorage {
    #[cfg(target_os = "linux")]
    fn program_discovery_available(&self) -> bool {
        true
    }

    #[cfg(target_os = "linux")]
    fn discover_programs(&self, id: &str) -> Result<crate::programs::ProgramDiscovery> {
        let _guard = self.lock_catalog()?;
        let catalog = self.load()?;
        if !catalog.environments.iter().any(|e| e.id == id) {
            return Err(CellarError::new(
                "environment_not_found",
                "Unknown environment",
            ));
        }
        let Some((prefix, _lease)) = self.discovery_prefix(id)? else {
            return Ok(crate::programs::ProgramDiscovery::default());
        };
        self.discovery_report(&catalog, id, &prefix)
    }

    #[cfg(target_os = "linux")]
    fn add_discovered_program(
        &self,
        id: &str,
        program_id: &str,
        revision: &str,
        name: &str,
        runtime_id: &str,
    ) -> Result<Application> {
        crate::programs::validate_id(program_id)?;
        crate::programs::validate_id(revision)?;
        let name = validate_name(name)?;
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let mut environment = catalog
            .environments
            .iter()
            .find(|e| e.id == id)
            .cloned()
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        let (prefix, _lease) = self.discovery_prefix(id)?.ok_or_else(|| {
            CellarError::new(
                "program_not_found",
                "Initialize this Wine prefix and refresh installed programs",
            )
        })?;
        self.describe_binding(&mut environment)?;
        if environment
            .managed_runtime_id
            .as_deref()
            .is_some_and(|bound| bound != runtime_id)
        {
            return Err(CellarError::new(
                "runner_locked",
                "Select the bound managed Wine runner",
            ));
        }
        let candidate=self.discovery_report(&catalog,id,&prefix)?.candidates.into_iter()
            .find(|candidate|candidate.id==program_id && candidate.revision==revision)
            .ok_or_else(||CellarError::new("program_changed","The Start Menu link changed, is missing or is no longer supported; refresh before adding"))?;
        if candidate.ignored {
            return Err(CellarError::new(
                "program_ignored",
                "Show and unignore this program before adding",
            ));
        }
        if candidate.saved_application_id.is_some() {
            return Err(CellarError::new(
                "program_already_saved",
                "An equivalent shortcut already exists; it was not changed",
            ));
        }
        if catalog
            .applications
            .iter()
            .any(|app| app.launch.environment_id == id && app.name.eq_ignore_ascii_case(name))
        {
            return Err(CellarError::new(
                "duplicate_name",
                "Choose a different shortcut name; the existing shortcut was not changed",
            ));
        }
        let launch = LaunchRequest {
            environment_id: id.into(),
            runtime_id: runtime_id.into(),
            executable: candidate.executable,
            arguments: candidate.arguments,
            wine_debug: None,
            display: Default::default(),
            launch_settings: crate::launch_settings::LaunchSettings {
                working_directory: candidate.working_directory,
                ..Default::default()
            },
        };
        validate_saved_launch(&launch)?;
        let app = Application {
            id: format!("app-{}-{}", std::process::id(), timestamp()?),
            name: name.into(),
            launch,
            icon_path: candidate.icon_path,
            icon_index: candidate.icon_index,
        };
        catalog.applications.push(app.clone());
        self.save(&catalog)?;
        Ok(app)
    }

    #[cfg(target_os = "linux")]
    fn ignore_discovered_program(&self, id: &str, program_id: &str, ignored: bool) -> Result<()> {
        crate::programs::validate_id(program_id)?;
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let environment = catalog
            .environments
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        if ignored && !environment.ignored_programs.iter().any(|v| v == program_id) {
            environment.ignored_programs.push(program_id.into());
        } else if !ignored {
            environment.ignored_programs.retain(|v| v != program_id);
        }
        crate::programs::validate_ignored(&environment.ignored_programs)?;
        self.save(&catalog)
    }

    fn list(&self) -> Result<Vec<Environment>> {
        let _guard = self.lock_catalog()?;
        let mut environments = self.load()?.environments;
        for environment in &mut environments {
            self.describe_binding(environment)?;
        }
        Ok(environments)
    }

    fn prefix_capability(&self) -> Capability {
        Capability::new(
            Feature::PrefixStorage,
            true,
            "Private per-environment Wine prefix location; initialization on first launch",
        )
    }

    fn prefix(&self, environment_id: &str) -> Result<PathBuf> {
        let _guard = self.lock_catalog()?;
        if !environment_id.starts_with("env-")
            || environment_id.len() > 120
            || !environment_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(CellarError::new(
                "invalid_environment",
                "Invalid environment ID",
            ));
        }
        if !self
            .load()?
            .environments
            .iter()
            .any(|e| e.id == environment_id)
        {
            return Err(CellarError::new(
                "environment_not_found",
                "Unknown environment",
            ));
        }
        let mut path = self.root.canonicalize()?;
        #[cfg(target_os = "linux")]
        crate::deletion_linux::ensure_clear(&path, environment_id)?;
        for part in ["environments", environment_id, "prefix"] {
            path.push(part);
            match fs::create_dir(&path) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.into()),
            };
            let metadata = fs::symlink_metadata(&path)?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err(CellarError::new(
                    "unsafe_prefix",
                    "Prefix path contains a symlink or non-directory",
                ));
            }
        }
        Ok(path)
    }

    fn set_dxvk(
        &self,
        environment_id: &str,
        lock: Option<crate::components::LockedDxvk>,
    ) -> Result<Environment> {
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let env = catalog
            .environments
            .iter_mut()
            .find(|e| e.id == environment_id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        if env.vkd3d.is_some()
            && !lock
                .as_ref()
                .is_some_and(crate::components::dxvk_supports_vkd3d)
        {
            return Err(CellarError::new(
                "graphics_dependency",
                "Disable VKD3D-Proton first or select DXVK 2.1 or newer",
            ));
        }
        if env.nvapi.is_some()
            && !lock
                .as_ref()
                .is_some_and(crate::components::dxvk_supports_nvapi)
        {
            return Err(CellarError::new(
                "graphics_dependency",
                "Disable DXVK-NVAPI first or select DXVK 2.7 or newer",
            ));
        }
        env.dxvk = lock;
        let mut result = env.clone();
        self.save(&catalog)?;
        self.describe_binding(&mut result)?;
        Ok(result)
    }
    fn set_graphics(
        &self,
        environment_id: &str,
        dxvk: Option<crate::components::LockedDxvk>,
        vkd3d: Option<crate::components::LockedVkd3d>,
    ) -> Result<Environment> {
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let env = catalog
            .environments
            .iter_mut()
            .find(|e| e.id == environment_id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        if vkd3d.is_some()
            && !dxvk
                .as_ref()
                .is_some_and(crate::components::dxvk_supports_vkd3d)
        {
            return Err(CellarError::new(
                "graphics_dependency",
                "VKD3D-Proton requires DXVK 2.1 or newer",
            ));
        }
        if env.nvapi.is_some()
            && !dxvk
                .as_ref()
                .is_some_and(crate::components::dxvk_supports_nvapi)
        {
            return Err(CellarError::new(
                "graphics_dependency",
                "Disable DXVK-NVAPI first or select DXVK 2.7 or newer",
            ));
        }
        env.dxvk = dxvk;
        env.vkd3d = vkd3d;
        let mut result = env.clone();
        self.save(&catalog)?;
        self.describe_binding(&mut result)?;
        Ok(result)
    }
    fn set_vkd3d(
        &self,
        environment_id: &str,
        lock: Option<crate::components::LockedVkd3d>,
    ) -> Result<Environment> {
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let env = catalog
            .environments
            .iter_mut()
            .find(|e| e.id == environment_id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        if lock.is_some()
            && !env
                .dxvk
                .as_ref()
                .is_some_and(crate::components::dxvk_supports_vkd3d)
        {
            return Err(CellarError::new(
                "graphics_dependency",
                "VKD3D-Proton needs a selected DXVK version 2.1 or newer for DXGI",
            ));
        }
        env.vkd3d = lock;
        let mut result = env.clone();
        self.save(&catalog)?;
        self.describe_binding(&mut result)?;
        Ok(result)
    }
    fn set_graphics_stack(
        &self,
        environment_id: &str,
        dxvk: Option<crate::components::LockedDxvk>,
        vkd3d: Option<crate::components::LockedVkd3d>,
        nvapi: Option<crate::components::LockedNvapi>,
    ) -> Result<Environment> {
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let env = catalog
            .environments
            .iter_mut()
            .find(|e| e.id == environment_id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        if vkd3d.is_some()
            && !dxvk
                .as_ref()
                .is_some_and(crate::components::dxvk_supports_vkd3d)
        {
            return Err(CellarError::new(
                "graphics_dependency",
                "VKD3D-Proton requires DXVK 2.1 or newer",
            ));
        }
        if nvapi.is_some()
            && !dxvk
                .as_ref()
                .is_some_and(crate::components::dxvk_supports_nvapi)
        {
            return Err(CellarError::new(
                "graphics_dependency",
                "DXVK-NVAPI requires DXVK 2.7 or newer",
            ));
        }
        env.dxvk = dxvk;
        env.vkd3d = vkd3d;
        env.nvapi = nvapi;
        let mut result = env.clone();
        self.save(&catalog)?;
        self.describe_binding(&mut result)?;
        Ok(result)
    }
    fn set_nvapi(
        &self,
        environment_id: &str,
        lock: Option<crate::components::LockedNvapi>,
    ) -> Result<Environment> {
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let env = catalog
            .environments
            .iter_mut()
            .find(|e| e.id == environment_id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        if lock.is_some()
            && !env
                .dxvk
                .as_ref()
                .is_some_and(crate::components::dxvk_supports_nvapi)
        {
            return Err(CellarError::new(
                "graphics_dependency",
                "DXVK-NVAPI needs selected DXVK 2.7 or newer",
            ));
        }
        env.nvapi = lock;
        let mut result = env.clone();
        self.save(&catalog)?;
        self.describe_binding(&mut result)?;
        Ok(result)
    }
    fn set_launch_settings(
        &self,
        environment_id: &str,
        settings: crate::launch_settings::LaunchSettings,
        sync: crate::launch_settings::SyncPreference,
        default_runner: Option<DefaultRunnerPreference>,
    ) -> Result<Environment> {
        settings.validate()?;
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let env = catalog
            .environments
            .iter_mut()
            .find(|e| e.id == environment_id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        if let Some(preference) = default_runner {
            let mut described = env.clone();
            self.describe_binding(&mut described)?;
            if described.managed_runtime_id.is_some() {
                return Err(CellarError::new(
                    "runner_locked",
                    "Use Switch Wine runner for this bound prefix",
                ));
            }
            env.default_runtime_id = preference.runtime_id;
        }
        env.launch_settings = settings;
        env.sync = sync;
        let mut result = env.clone();
        self.save(&catalog)?;
        self.describe_binding(&mut result)?;
        Ok(result)
    }
    fn update_application_settings(
        &self,
        application_id: &str,
        settings: crate::launch_settings::LaunchSettings,
    ) -> Result<Application> {
        settings.validate()?;
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let app = catalog
            .applications
            .iter_mut()
            .find(|a| a.id == application_id)
            .ok_or_else(|| {
                CellarError::new("application_not_found", "Unknown application shortcut")
            })?;
        app.launch.launch_settings = settings;
        let result = app.clone();
        self.save(&catalog)?;
        Ok(result)
    }
    fn applications(&self) -> Result<Vec<Application>> {
        let _guard = self.lock_catalog()?;
        Ok(self.load()?.applications)
    }

    fn rename_environment(&self, id: &str, name: &str) -> Result<Environment> {
        let name = validate_name(name)?;
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        if catalog
            .environments
            .iter()
            .any(|e| e.id != id && e.name.eq_ignore_ascii_case(name))
        {
            return Err(CellarError::new(
                "duplicate_name",
                "An environment already has this name",
            ));
        }
        let env = catalog
            .environments
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| CellarError::new("environment_not_found", "Unknown environment"))?;
        env.name = name.into();
        let mut result = env.clone();
        self.describe_binding(&mut result)?;
        self.save(&catalog)?;
        Ok(result)
    }

    fn update_application(&self, id: &str, edit: ApplicationEdit) -> Result<Application> {
        let name = validate_name(&edit.name)?;
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let index = catalog
            .applications
            .iter()
            .position(|a| a.id == id)
            .ok_or_else(|| {
                CellarError::new("application_not_found", "Unknown application shortcut")
            })?;
        let old = &catalog.applications[index];
        if catalog.applications.iter().any(|a| {
            a.id != id
                && a.launch.environment_id == old.launch.environment_id
                && a.name.eq_ignore_ascii_case(name)
        }) {
            return Err(CellarError::new(
                "duplicate_name",
                "An application in this environment already has this name",
            ));
        }
        let mut result = old.clone();
        // Renaming or editing arguments must remain possible even when the
        // old executable was moved or is on a temporarily detached volume.
        // A changed executable follows the same validation as registration.
        if result.launch.executable != edit.executable {
            validate_executable(&edit.executable)?;
            // A shortcut's original icon is not automatically assigned to a
            // different executable. Use that program's own icon instead.
            result.icon_path = None;
            result.icon_index = None;
        }
        result.name = name.into();
        result.launch.executable = edit.executable;
        result.launch.arguments = edit.arguments;
        result.launch.wine_debug = edit.wine_debug;
        result.launch.display = edit.display;
        validate_saved_launch(&result.launch)?;
        catalog.applications[index] = result.clone();
        self.save(&catalog)?;
        Ok(result)
    }

    fn register_application(&self, name: &str, launch: LaunchRequest) -> Result<Application> {
        let name = validate_name(name)?;
        launch.launch_settings.validate()?;
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        if !catalog
            .environments
            .iter()
            .any(|e| e.id == launch.environment_id)
        {
            return Err(CellarError::new(
                "environment_not_found",
                "Unknown environment",
            ));
        }
        validate_executable(&launch.executable)?;
        validate_saved_launch(&launch)?;
        if catalog.applications.iter().any(|a| {
            a.launch.environment_id == launch.environment_id && a.name.eq_ignore_ascii_case(name)
        }) {
            return Err(CellarError::new(
                "duplicate_name",
                "An application in this environment already has this name",
            ));
        }
        let id = format!("app-{}-{}", std::process::id(), timestamp()?);
        let app = Application {
            id,
            name: name.to_owned(),
            launch,
            icon_path: None,
            icon_index: None,
        };
        catalog.applications.push(app.clone());
        self.save(&catalog)?;
        Ok(app)
    }

    fn remove_application(&self, id: &str) -> Result<()> {
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        let old = catalog.applications.len();
        catalog.applications.retain(|app| app.id != id);
        if old == catalog.applications.len() {
            return Err(CellarError::new(
                "application_not_found",
                "Unknown application shortcut",
            ));
        }
        self.save(&catalog)
    }

    fn create(&self, name: &str, template: Template) -> Result<Environment> {
        let name = validate_name(name)?;
        let _guard = self.lock_catalog()?;
        let mut catalog = self.load()?;
        if catalog
            .environments
            .iter()
            .any(|e| e.name.eq_ignore_ascii_case(name))
        {
            return Err(CellarError::new(
                "duplicate_name",
                "An environment already has this name",
            ));
        }
        let id = format!("env-{}-{}", std::process::id(), timestamp()?);
        if catalog.environments.iter().any(|e| e.id == id) {
            return Err(CellarError::new(
                "id_conflict",
                "Retry creating the environment",
            ));
        }
        let environment = Environment {
            id,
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
        catalog.environments.push(environment.clone());
        self.save(&catalog)?;
        Ok(environment)
    }
}

pub fn default_root() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return Ok(path.join("wine-cellar"));
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(Path::new(".local/share/wine-cellar")))
        .ok_or_else(|| CellarError::new("storage_unavailable", "No absolute HOME or XDG_DATA_HOME"))
}

/// Explicit alternate storage root for a separate manager window. This never
/// migrates, removes or merges data from the current root.
#[cfg(target_os = "linux")]
pub(crate) fn prepare_alternate_root(current: &Path, selected: &Path) -> Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    let invalid = |msg| CellarError::new("unsafe_storage_directory", msg);
    if !selected.is_absolute()
        || selected.file_name().is_none()
        || selected.components().any(|p| {
            !matches!(
                p,
                std::path::Component::RootDir | std::path::Component::Normal(_)
            )
        })
    {
        return Err(invalid("Choose an absolute local storage directory"));
    }
    if selected
        .join(".ipc/core.sock")
        .as_os_str()
        .as_encoded_bytes()
        .len()
        >= 108
    {
        return Err(invalid(
            "Choose a shorter directory path for the private Linux control socket",
        ));
    }
    let current = current.canonicalize()?;
    let parent = selected
        .parent()
        .ok_or_else(|| invalid("Storage needs an existing parent directory"))?;
    if parent.canonicalize()? != parent {
        return Err(invalid(
            "Storage directory must have a real, nonsymlink parent path",
        ));
    }
    if selected.starts_with(&current) || current.starts_with(selected) {
        return Err(invalid(
            "Choose a separate directory, not the current storage or its parent/child",
        ));
    }
    for ancestor in selected.ancestors().skip(1) {
        if ancestor.join("environments.json").exists()
            || ancestor.join(".cellar-storage-root").exists()
            || ancestor.join(".ipc/daemon.lock").exists()
        {
            return Err(invalid(
                "Do not open a directory inside another Wine Cellar storage root",
            ));
        }
    }
    match fs::symlink_metadata(selected) {
        Ok(_) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            fs::DirBuilder::new().mode(0o700).create(selected)?
        }
        Err(e) => return Err(e.into()),
    }
    let meta = fs::symlink_metadata(selected)?;
    if !meta.is_dir()
        || meta.uid() != unsafe { libc::geteuid() }
        || meta.mode() & 0o022 != 0
        || selected.canonicalize()? != selected
    {
        return Err(invalid(
            "Storage directory must be owned, non-shared, and not a symlink",
        ));
    }
    let marker = selected.join(".cellar-storage-root");
    let catalog = selected.join("environments.json");
    let owned_regular = |p: &Path| {
        fs::symlink_metadata(p).is_ok_and(|m| {
            m.is_file() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o022 == 0
        })
    };
    if owned_regular(&catalog) {
        // Validate the existing Cellar catalog without writing it.
        JsonStorage::new(selected.to_owned()).load()?;
    } else if owned_regular(&marker) {
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&marker)?;
        use std::io::Read;
        let mut bytes = Vec::new();
        (&mut file).take(64).read_to_end(&mut bytes)?;
        if bytes != b"wine-cellar-storage-v1\n" {
            return Err(invalid("Unrecognized storage marker"));
        }
        // A path with a marker and an absent catalog may be an empty library,
        // but a present unsafe catalog must never be interpreted as empty.
        if fs::symlink_metadata(&catalog).is_ok() {
            return Err(invalid("Existing catalog is not a safe owned regular file"));
        }
    } else {
        if fs::read_dir(selected)?.next().transpose()?.is_some() {
            return Err(invalid(
                "Choose an empty directory or an existing Wine Cellar library",
            ));
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&marker)?;
        file.write_all(b"wine-cellar-storage-v1\n")?;
        file.sync_all()?;
        File::open(selected)?.sync_all()?;
    }
    Ok(selected.to_owned())
}

#[cfg(test)]
mod graphics_selection_tests {
    use super::*;
    use crate::components::{ComponentKey, LockedGraphics};
    fn lock(id: &str, version: &str) -> LockedGraphics {
        LockedGraphics {
            key: ComponentKey {
                id: id.into(),
                version: version.into(),
                os: "linux".into(),
                arch: "x86_64".into(),
                abi: "windows-pe".into(),
            },
            artifact_sha256: "a".repeat(64),
        }
    }
    #[test]
    fn combined_graphics_selection_resolves_dxgi_dependency_without_snapshot() {
        let tmp = tempfile::tempdir().unwrap();
        let s = JsonStorage::new(tmp.path().to_path_buf());
        let e = s.create("Graphics", Template::Gaming).unwrap();
        let vk = lock("vkd3d-proton", "3.2");
        let dx = lock("dxvk", "3.1");
        assert_eq!(
            s.set_vkd3d(&e.id, Some(vk.clone())).unwrap_err().code,
            "graphics_dependency"
        );
        let e = s
            .set_graphics(&e.id, Some(dx.clone()), Some(vk.clone()))
            .unwrap();
        assert_eq!(e.dxvk, Some(dx));
        assert_eq!(e.vkd3d, Some(vk));
        assert_eq!(
            s.set_dxvk(&e.id, None).unwrap_err().code,
            "graphics_dependency"
        );
        let e = s.set_graphics(&e.id, None, None).unwrap();
        assert!(e.dxvk.is_none() && e.vkd3d.is_none());
        assert!(!tmp.path().join("snapshots").exists());
    }
}
