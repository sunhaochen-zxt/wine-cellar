// SPDX-License-Identifier: GPL-3.0-only
//! Restricted Bottles-format manifest reader. The provider interprets data,
//! never downloads or executes a YAML manifest as code. Alpha installation is
//! deliberately scoped to individually approved, SHA-256-pinned local EXEs/MSIs
//! and validated Wine DLL overrides.
use crate::domain::{CellarError, Result};
use md5::Md5;
use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_MANIFEST: usize = 256 * 1024;
const MAX_ARTIFACT: u64 = 2 * 1024 * 1024 * 1024;

fn invalid(message: impl Into<String>) -> CellarError {
    CellarError::new("invalid_dependency_manifest", message)
}

#[derive(Clone, Debug, Serialize)]
pub struct DependencyManifest {
    pub name: String,
    pub description: String,
    pub provider: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
    pub dependencies: Vec<String>,
    pub steps: Vec<DependencyStep>,
    /// Full recipe support, not the ability to launch a single step.
    pub supported: bool,
    pub notices: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DependencyStep {
    pub index: usize,
    pub kind: String,
    pub filename: Option<String>,
    pub url: Option<String>,
    pub checksum: Option<String>,
    pub arguments: Vec<String>,
    pub architecture: Vec<String>,
    pub supported: bool,
    pub reason: Option<String>,
    pub file_size: Option<u64>,
    pub dll_name: Option<String>,
    pub dll_mode: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawManifest {
    name: String,
    #[serde(default)]
    description: String,
    provider: Option<String>,
    license: Option<String>,
    #[serde(rename = "License_url")]
    license_url: Option<String>,
    #[serde(default)]
    dependencies: Vec<String>,
    steps: Vec<Mapping>,
    arch: Option<String>,
    parameters: Option<Value>,
    executable: Option<Value>,
    checks: Option<Value>,
}

fn field<'a>(step: &'a Mapping, key: &str) -> Option<&'a Value> {
    step.get(Value::String(key.into()))
}
fn string_field(step: &Mapping, key: &str) -> Option<String> {
    field(step, key).and_then(Value::as_str).map(str::to_owned)
}
fn safe_name(name: &str, kind: &str) -> bool {
    !name.is_empty()
        && name.len() <= 160
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._+-".contains(&b))
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name
            .to_ascii_lowercase()
            .ends_with(if kind == "install_msi" {
                ".msi"
            } else {
                ".exe"
            })
}
pub(crate) fn valid_dll_override(name: &str, mode: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_+-.".contains(&b))
        && matches!(
            mode,
            "native,builtin" | "builtin,native" | "native" | "builtin"
        )
}
pub(crate) fn valid_msi_arguments(args: &[String]) -> bool {
    args.len() <= 8
        && args.iter().all(|arg| {
            matches!(
                arg.to_ascii_lowercase().as_str(),
                "/quiet"
                    | "/qn"
                    | "/passive"
                    | "/qb"
                    | "/q"
                    | "/norestart"
                    | "reboot=reallysuppress"
            )
        })
}
fn digest_string(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|c| c.is_ascii_hexdigit())
}

/// The alpha accepts whitespace-separated literal installer flags, not shell
/// syntax or complex quoted Windows argument fragments with unknown semantics.
fn arguments(input: &str) -> Result<Vec<String>> {
    if input.len() > 4096 {
        return Err(invalid("Installer arguments exceed the size limit"));
    }
    let args: Vec<String> = input.split_ascii_whitespace().map(str::to_owned).collect();
    if args.len() > 32
        || input.chars().any(|c| c.is_control() && c != '\t')
        || args.iter().any(|arg| {
            !arg.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/_+-.:=".contains(&b))
        })
    {
        return Err(invalid(
            "Installer uses complex arguments; only literal flags are supported",
        ));
    }
    Ok(args)
}

pub fn inspect(yaml: &str) -> Result<DependencyManifest> {
    if yaml.len() > MAX_MANIFEST {
        return Err(invalid("Dependency manifest exceeds 256 KiB"));
    }
    let raw: RawManifest = serde_yaml_ng::from_str(yaml).map_err(|e| invalid(e.to_string()))?;
    if raw.name.trim().is_empty()
        || raw.name.len() > 200
        || raw.steps.is_empty()
        || raw.steps.len() > 128
        || raw.dependencies.len() > 128
    {
        return Err(invalid(
            "Invalid manifest name, dependency count or step count",
        ));
    }
    let mut notices = vec![
        "Choose and verify each Windows installer locally. A launched step is not proof that the entire recipe is installed.".into(),
        "Only explicit local EXE/MSI and DLL override steps run; dependency resolution, automatic downloads and other actions are not executed.".into(),
    ];
    if raw.arch.is_some()
        || raw.parameters.is_some()
        || raw.executable.is_some()
        || raw.checks.is_some()
    {
        notices.push("Program recipe architecture, suggested settings, shortcut and post-install checks require manual review.".into());
    }
    let manifest_arch = raw.arch.as_ref();
    let mut steps = Vec::new();
    for (index, step) in raw.steps.iter().enumerate() {
        let kind = string_field(step, "action")
            .ok_or_else(|| invalid(format!("Step {} lacks action", index + 1)))?;
        let filename = string_field(step, "file_name");
        let url = string_field(step, "url");
        let checksum = string_field(step, "file_checksum");
        let file_size = field(step, "file_size").and_then(Value::as_u64);
        let arch: Option<Vec<String>> = match field(step, "for") {
            None => Some(manifest_arch.into_iter().cloned().collect()),
            Some(value) => serde_yaml_ng::from_value(value.clone()).ok(),
        };
        let arch_valid = arch
            .as_ref()
            .is_some_and(|a| a.iter().all(|s| s == "win32" || s == "win64") && a.len() <= 2)
            && manifest_arch
                .is_none_or(|outer| arch.as_ref().is_some_and(|a| a.iter().all(|v| v == outer)));
        let args = match field(step, "arguments") {
            None => Ok(Vec::new()),
            Some(v) => v
                .as_str()
                .ok_or_else(|| invalid("Installer arguments must be a scalar string"))
                .and_then(arguments),
        };
        let known = [
            "action",
            "file_name",
            "url",
            "rename",
            "file_checksum",
            "file_size",
            "arguments",
            "for",
        ];
        let unexpected = step
            .keys()
            .any(|key| key.as_str().is_none_or(|name| !known.contains(&name)));
        let dll_name = string_field(step, "dll");
        let dll_mode = string_field(step, "type");
        let reason = if kind == "override_dll" {
            let known = ["action", "dll", "type", "for"];
            if step
                .keys()
                .any(|key| key.as_str().is_none_or(|name| !known.contains(&name)))
            {
                Some("Unsupported DLL override options".into())
            } else if !arch_valid {
                Some("Unsupported or conflicting architecture condition".into())
            } else if !dll_name
                .as_deref()
                .zip(dll_mode.as_deref())
                .is_some_and(|(n, m)| valid_dll_override(n, m))
            {
                Some("Invalid DLL override name or load order".into())
            } else {
                None
            }
        } else if !matches!(kind.as_str(), "install_exe" | "install_msi") {
            Some(format!("Unsupported recipe action: {kind}"))
        } else if unexpected {
            Some("Unsupported installer options; review the original manifest".into())
        } else if !filename.as_deref().is_some_and(|n| safe_name(n, &kind))
            || field(step, "rename")
                .is_some_and(|v| !v.as_str().is_some_and(|n| safe_name(n, &kind)))
        {
            Some("Expected a plain installer filename (.exe or .msi), not a path".into())
        } else if !url
            .as_ref()
            .and_then(|u| url::Url::parse(u).ok())
            .is_some_and(|u| {
                u.scheme() == "https"
                    && u.host_str().is_some()
                    && u.username().is_empty()
                    && u.password().is_none()
            })
        {
            Some("Installer source must be an HTTPS URL".into())
        } else if !arch_valid {
            Some("Unsupported or conflicting architecture condition".into())
        } else if field(step, "file_size").is_some()
            && !file_size.is_some_and(|size| size > 0 && size <= MAX_ARTIFACT)
        {
            Some("Invalid or oversized installer size".into())
        } else if kind == "install_msi" && args.as_ref().is_ok_and(|a| !valid_msi_arguments(a)) {
            Some("Unsupported MSI installer options".into())
        } else {
            args.as_ref().err().map(|e| e.message.clone())
        };
        steps.push(DependencyStep {
            index,
            kind,
            filename,
            url,
            checksum,
            arguments: args.unwrap_or_default(),
            architecture: arch.unwrap_or_default(),
            supported: reason.is_none(),
            reason,
            file_size,
            dll_name,
            dll_mode,
        });
    }
    let supported = raw.dependencies.is_empty()
        && raw.parameters.is_none()
        && raw.executable.is_none()
        && raw.checks.is_none()
        && steps.iter().all(|s| s.supported);
    Ok(DependencyManifest {
        name: raw.name,
        description: raw.description,
        provider: raw.provider,
        license: raw.license,
        license_url: raw.license_url,
        dependencies: raw.dependencies,
        steps,
        supported,
        notices,
    })
}

/// Copy the selected artifact before launching to remove the verification vs
/// launch race against changes to the user's source file. The staged file is
/// retained with this bottle for diagnostics; normal bottle deletion removes it.
pub fn stage(
    step: &DependencyStep,
    prefix: &Path,
    local_path: &str,
    sha256: &str,
) -> Result<PathBuf> {
    if !step.supported || !matches!(step.kind.as_str(), "install_exe" | "install_msi") {
        return Err(CellarError::new(
            "unsupported_dependency_step",
            step.reason.clone().unwrap_or_default(),
        ));
    }
    if !digest_string(sha256) {
        return Err(CellarError::new(
            "invalid_checksum",
            "Enter an independently verified 64-character SHA-256 digest",
        ));
    }
    if let Some(published) = &step.checksum {
        if digest_string(published) && !published.eq_ignore_ascii_case(sha256) {
            return Err(CellarError::new(
                "checksum_mismatch",
                "SHA-256 pin differs from the recipe",
            ));
        }
    }
    check_architecture(step, prefix)?;
    let source = Path::new(local_path);
    if !source.is_absolute() || !source.is_file() || local_path.len() > 8192 {
        return Err(CellarError::new(
            "invalid_dependency_artifact",
            "Select an existing local installer file",
        ));
    }
    let mut file = {
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
        }
        options.open(source.canonicalize()?)?
    };
    if !file.metadata()?.is_file() || file.metadata()?.len() > MAX_ARTIFACT {
        return Err(CellarError::new(
            "invalid_dependency_artifact",
            "Installer is not a regular file or exceeds 2 GiB",
        ));
    }
    let directory = prefix
        .parent()
        .ok_or_else(|| invalid("Invalid prefix location"))?;
    // Each staging directory is unique and private; no attacker-supplied
    // manifest path is joined to the bottle's filesystem.
    let temp = tempfile::Builder::new()
        .prefix("dependency-")
        .tempdir_in(directory)?;
    let dest = temp.path().join(
        step.filename
            .as_ref()
            .filter(|n| safe_name(n, &step.kind))
            .ok_or_else(|| invalid("Missing safe installer filename"))?,
    );
    let mut out = File::create(&dest)?;
    let mut hash = Sha256::new();
    let mut legacy_hash = Md5::new();
    let mut bytes = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buf)?;
        if count == 0 {
            break;
        }
        bytes += count as u64;
        if bytes > MAX_ARTIFACT {
            return Err(CellarError::new(
                "invalid_dependency_artifact",
                "Installer exceeds 2 GiB",
            ));
        }
        hash.update(&buf[..count]);
        legacy_hash.update(&buf[..count]);
        out.write_all(&buf[..count])?;
    }
    if !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(sha256)
        || step.file_size.is_some_and(|size| size != bytes)
        || step.checksum.as_ref().is_some_and(|published| {
            published.len() == 32
                && published.bytes().all(|c| c.is_ascii_hexdigit())
                && !format!("{:x}", legacy_hash.finalize()).eq_ignore_ascii_case(published)
        })
    {
        return Err(CellarError::new(
            "checksum_mismatch",
            "Selected installer size or SHA-256 does not match the expected artifact",
        ));
    }
    out.sync_all()?;
    drop(out);
    let mut permissions = fs::metadata(&dest)?.permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&dest, permissions)?;
    let _ = temp.keep();
    Ok(dest)
}

pub fn check_architecture(step: &DependencyStep, prefix: &Path) -> Result<()> {
    // The initial architecture condition is checked against Wine's registry.
    // Uninitialized bottles are allowed only for architecture-independent steps.
    if !step.architecture.is_empty() {
        let registry = File::open(prefix.join("system.reg")).map_err(|_| {
            CellarError::new(
                "unknown_prefix_arch",
                "Initialize the bottle first to verify its Windows architecture",
            )
        })?;
        let mut header = Vec::new();
        std::io::BufReader::new(registry)
            .take(4096)
            .read_to_end(&mut header)
            .map_err(|_| {
                CellarError::new(
                    "unknown_prefix_arch",
                    "Cannot read Wine registry architecture",
                )
            })?;
        let header = String::from_utf8_lossy(&header);
        let detected = header
            .lines()
            .find_map(|line| line.strip_prefix("#arch="))
            .ok_or_else(|| {
                CellarError::new(
                    "unknown_prefix_arch",
                    "Wine prefix architecture is not recorded",
                )
            })?;
        if !step.architecture.iter().any(|arch| arch == detected) {
            return Err(CellarError::new(
                "dependency_arch_mismatch",
                format!(
                    "Installer step requires {:?}, bottle is {detected}",
                    step.architecture
                ),
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub manifest_path: String,
    pub architecture: Option<String>,
    pub grade: Option<String>,
}

fn safe_segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

pub fn inspect_catalog(yaml: &str, catalog_kind: &str) -> Result<Vec<CatalogEntry>> {
    if !matches!(catalog_kind, "dependencies" | "programs") {
        return Err(invalid("Unknown dependency catalog"));
    }
    if yaml.len() > MAX_MANIFEST {
        return Err(invalid("Catalog exceeds 256 KiB"));
    }
    let index: Mapping = serde_yaml_ng::from_str(yaml).map_err(|e| invalid(e.to_string()))?;
    if index.len() > 2000 {
        return Err(invalid("Catalog exceeds 2000 entries"));
    }
    let mut entries = Vec::new();
    for (key, value) in index {
        let id = key
            .as_str()
            .filter(|s| safe_segment(s))
            .ok_or_else(|| invalid("Invalid catalog identifier"))?;
        let item = value
            .as_mapping()
            .ok_or_else(|| invalid("Invalid catalog entry"))?;
        let category = string_field(item, "Category")
            .filter(|s| safe_segment(s))
            .ok_or_else(|| invalid("Invalid catalog category"))?;
        let name = string_field(item, "Name").unwrap_or_else(|| id.into());
        let description = string_field(item, "Description").unwrap_or_default();
        if name.len() > 256 || description.len() > 4096 {
            return Err(invalid(
                "Catalog entry name or description exceeds the size limit",
            ));
        }
        let architecture = string_field(item, "Arch");
        let grade = string_field(item, "Grade");
        entries.push(CatalogEntry {
            id: id.into(),
            name,
            description,
            manifest_path: format!("{category}/{id}.yml"),
            category,
            architecture,
            grade,
        });
    }
    entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(entries)
}

// Preserve the provider extension contract for future multi-step task managers;
// manifest inspection and staged local steps do not instantiate a provider yet.
#[derive(Clone, Debug)]
pub struct DependencyInstallRequest {
    pub environment_id: String,
    pub runtime_id: String,
    pub dependency_id: String,
}
#[derive(Clone, Debug)]
pub enum DependencyInstallPlan {
    Executable(crate::domain::LaunchRequest),
    NativeInstaller(crate::native_tools::NativeToolRequest),
}
pub trait DependencyInstaller: Send + Sync {
    fn prepare(&self, request: &DependencyInstallRequest) -> Result<DependencyInstallPlan>;
}
