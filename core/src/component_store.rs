// SPDX-License-Identifier: GPL-3.0-only
//! Verified, immutable component staging. No downloaded program is executed,
//! no prefix DLLs are overwritten, and no component is auto-activated.
#[cfg(target_os = "linux")]
pub(crate) use crate::component_usage::shared as component_usage_shared;
use crate::{
    components::*,
    domain::{CellarError, Result},
};
use flate2::read::MultiGzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions, Permissions},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
};
use tempfile::Builder;
use url::{Host, Url};
use xz2::read::XzDecoder;

const MAX_ARCHIVE: u64 = 1024 * 1024 * 1024;
const MAX_UNPACKED: u64 = 3 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 65_536;
const MAX_CATALOG: usize = 8 * 1024 * 1024;

fn error(code: &str, msg: impl Into<String>) -> CellarError {
    CellarError::new(code, msg)
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}
fn metadata_string(s: &str) -> bool {
    !s.is_empty() && s.len() <= 200 && !s.chars().any(char::is_control)
}
fn https(value: &str) -> Result<Url> {
    if value.len() > 4096 {
        return Err(error("invalid_url", "URL exceeds length limit"));
    }
    let url = Url::parse(value).map_err(|e| error("invalid_url", e.to_string()))?;
    let Host::Domain(domain) = url
        .host()
        .ok_or_else(|| error("invalid_url", "URL requires a public DNS hostname"))?
    else {
        return Err(error(
            "invalid_url",
            "IP literal URLs are not allowed in catalogs",
        ));
    };
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !domain.contains('.')
        || domain == "localhost"
        || domain.ends_with(".localhost")
        || domain.ends_with(".local")
        || domain.ends_with(".internal")
    {
        return Err(error(
            "invalid_url",
            "Use a public HTTPS URL without embedded credentials or fragment",
        ));
    }
    Ok(url)
}
fn key_check(key: &ComponentKey) -> Result<()> {
    if [&key.id, &key.version, &key.os, &key.arch, &key.abi]
        .into_iter()
        .all(|s| token(s))
    {
        Ok(())
    } else {
        Err(error(
            "invalid_component_key",
            "Component key contains an invalid identifier",
        ))
    }
}
fn compatible(key: &ComponentKey) -> bool {
    key.os == std::env::consts::OS && (key.arch == std::env::consts::ARCH || key.arch == "any")
}
fn graphics_target(key: &ComponentKey) -> bool {
    key.arch == "x86_64" && key.abi == "windows-pe"
}
/// Keep install/catalog/update eligibility aligned with the actual provider
/// that can activate a staged component. A generic host arch match alone
/// does not make an unsupported DLL ABI usable.
fn manifest_compatible(manifest: &ComponentManifest) -> bool {
    compatible(&manifest.key)
        && if manifest.kind == ComponentKind::Runner {
            crate::runner_integrity::supported(manifest)
        } else if GraphicsLayer::from_kind(manifest.kind).is_some() {
            graphics_target(&manifest.key)
        } else {
            true
        }
}
fn validate(mut manifest: ComponentManifest) -> Result<ComponentManifest> {
    if manifest.schema_version != 1 {
        return Err(error(
            "unsupported_manifest",
            "Only component schema version 1 is supported",
        ));
    }
    key_check(&manifest.key)?;
    if ![&manifest.name, &manifest.provider, &manifest.license]
        .into_iter()
        .all(|s| metadata_string(s))
        || manifest.capabilities.len() > 64
        || !manifest.capabilities.iter().all(|s| token(s))
    {
        return Err(error(
            "invalid_manifest",
            "Missing or invalid descriptive metadata",
        ));
    }
    match manifest.artifact.source {
        ArtifactSource::Https => {
            https(
                manifest.source_url.as_deref().ok_or_else(|| {
                    error("invalid_manifest", "HTTPS manifest requires source_url")
                })?,
            )?;
            https(
                manifest
                    .artifact
                    .url
                    .as_deref()
                    .ok_or_else(|| error("invalid_manifest", "HTTPS artifact requires url"))?,
            )?;
        }
        ArtifactSource::Local => {
            if manifest.kind != ComponentKind::Runner
                || manifest.artifact.url.is_some()
                || manifest.source_url.is_some()
                || manifest.artifact.size_bytes.is_none()
            {
                return Err(error(
                    "invalid_manifest",
                    "Local artifacts must be pinned Wine runner archives without URLs",
                ));
            }
        }
    }
    let digest = &mut manifest.artifact.sha256;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(error(
            "invalid_manifest",
            "A complete SHA-256 digest is required",
        ));
    }
    digest.make_ascii_lowercase();
    if manifest
        .artifact
        .size_bytes
        .is_some_and(|n| n == 0 || n > MAX_ARCHIVE)
    {
        return Err(error(
            "invalid_manifest",
            "Artifact size is zero or exceeds the 1 GiB limit",
        ));
    }
    if manifest.dependencies.len() > 64 || manifest.conflicts.len() > 64 {
        return Err(error(
            "invalid_manifest",
            "Too many dependencies or conflicts",
        ));
    }
    for relation in manifest.dependencies.iter().chain(&manifest.conflicts) {
        key_check(relation)?;
        if relation == &manifest.key {
            return Err(error(
                "invalid_manifest",
                "Component cannot depend on or conflict with itself",
            ));
        }
    }
    if manifest
        .dependencies
        .iter()
        .any(|d| manifest.conflicts.contains(d))
    {
        return Err(error(
            "invalid_manifest",
            "A dependency also appears in conflicts",
        ));
    }
    Ok(manifest)
}

#[derive(Serialize, Deserialize)]
struct Catalog {
    schema_version: u32,
    manifests: Vec<ComponentManifest>,
}
fn builtin_catalog() -> Result<Vec<ComponentManifest>> {
    // Reviewed official release metadata only; no executable is embedded and
    // no network access occurs when the catalog is opened.
    let dx321 = serde_json::from_str(include_str!("../../catalog/dxvk-3.2.1-linux-x86_64.json"))?;
    let dx311 = serde_json::from_str(include_str!("../../catalog/dxvk-3.1.1-linux-x86_64.json"))?;
    let dx262 = serde_json::from_str(include_str!("../../catalog/dxvk-2.6.2-linux-x86_64.json"))?;
    let manifest = serde_json::from_str(include_str!("../../catalog/dxvk-3.1-linux-x86_64.json"))?;
    let older = serde_json::from_str(include_str!("../../catalog/dxvk-2.7.1-linux-x86_64.json"))?;
    let wine10 = serde_json::from_str(include_str!(
        "../../catalog/wine-10.0-linux-x86_64-wow64.json"
    ))?;
    let wine11 = serde_json::from_str(include_str!(
        "../../catalog/wine-11.0-linux-x86_64-wow64.json"
    ))?;
    let wine1123 = serde_json::from_str(include_str!(
        "../../catalog/wine-11.23-linux-x86_64-wow64.json"
    ))?;
    let staging = serde_json::from_str(include_str!(
        "../../catalog/wine-11.0-staging-linux-x86_64-wow64.json"
    ))?;
    let staging_tkg = serde_json::from_str(include_str!(
        "../../catalog/wine-11.0-staging-tkg-linux-x86_64-wow64.json"
    ))?;
    let caffe = serde_json::from_str(include_str!(
        "../../catalog/caffe-10.0-linux-x86_64-wow64.json"
    ))?;
    let soda = serde_json::from_str(include_str!(
        "../../catalog/soda-11.0-10-linux-x86_64-multilib.json"
    ))?;
    let vk32 = serde_json::from_str(include_str!(
        "../../catalog/vkd3d-proton-3.2-linux-x86_64.json"
    ))?;
    let vk31 = serde_json::from_str(include_str!(
        "../../catalog/vkd3d-proton-3.1-linux-x86_64.json"
    ))?;
    let vk30 = serde_json::from_str(include_str!(
        "../../catalog/vkd3d-proton-3.0.1-linux-x86_64.json"
    ))?;
    let nvapi = serde_json::from_str(include_str!(
        "../../catalog/dxvk-nvapi-0.9.3-linux-x86_64.json"
    ))?;
    Ok(vec![
        validate(nvapi)?,
        validate(vk32)?,
        validate(vk31)?,
        validate(vk30)?,
        validate(dx321)?,
        validate(dx311)?,
        validate(manifest)?,
        validate(older)?,
        validate(dx262)?,
        validate(wine10)?,
        validate(wine11)?,
        validate(wine1123)?,
        validate(staging)?,
        validate(staging_tkg)?,
        validate(caffe)?,
        validate(soda)?,
    ])
}
struct Store {
    data: PathBuf,
    downloader: Box<dyn ArtifactDownloader>,
}
fn plain_dir(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(error(
            "unsafe_store",
            "Non-directory or symlink in component storage",
        ));
    }
    Ok(())
}
impl Store {
    fn root(&self) -> Result<PathBuf> {
        fs::create_dir_all(&self.data)?;
        let root = self.data.canonicalize()?.join("components");
        plain_dir(&root)?;
        Ok(root)
    }
    fn lock(root: &Path) -> Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .mode(0o600)
            .open(root.join(".store.lock"))?;
        if !file.metadata()?.is_file() {
            return Err(error("unsafe_store", "Unsafe component lock"));
        }
        crate::file_lock::exclusive(&file)?;
        Ok(file)
    }
    fn load(root: &Path) -> Result<Catalog> {
        let mut file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(root.join("catalog.json"))
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Catalog {
                    schema_version: 1,
                    manifests: builtin_catalog()?,
                });
            }
            Err(e) => return Err(e.into()),
        };
        if !file.metadata()?.is_file() {
            return Err(error("unsafe_store", "Catalog is not a regular file"));
        }
        let mut bytes = Vec::new();
        (&mut file)
            .take(MAX_CATALOG as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_CATALOG {
            return Err(error("invalid_catalog", "Catalog too large"));
        }
        let mut catalog: Catalog = serde_json::from_slice(&bytes)?;
        if catalog.schema_version != 1 {
            return Err(error(
                "unsupported_catalog",
                "Unsupported component catalog version",
            ));
        }
        // Validate stored keys before ever using them as filesystem paths.
        for entry in &catalog.manifests {
            validate(entry.clone())?;
        }
        for builtin in builtin_catalog()? {
            if !catalog.manifests.iter().any(|m| m.key == builtin.key) {
                catalog.manifests.push(builtin);
            }
        }
        Ok(catalog)
    }
    fn save(root: &Path, catalog: &Catalog) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(catalog)?;
        if bytes.len() > MAX_CATALOG {
            return Err(error(
                "catalog_limit",
                "Component catalog size limit reached",
            ));
        }
        let mut temp = Builder::new().prefix(".catalog-").tempfile_in(root)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(root.join("catalog.json"))
            .map_err(|e| error("catalog_write_failed", e.to_string()))?;
        File::open(root)?.sync_all()?;
        Ok(())
    }
    fn installed(root: &Path, manifest: &ComponentManifest) -> Result<Option<InstalledComponent>> {
        let mut path = root.to_path_buf();
        for part in [
            "store",
            &manifest.key.id,
            &manifest.key.version,
            &manifest.key.os,
            &manifest.key.arch,
            &manifest.key.abi,
        ] {
            path.push(part);
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e.into()),
            };
            if !meta.is_dir() || meta.file_type().is_symlink() {
                return Err(error(
                    "corrupt_install",
                    "Component installation path contains a non-directory or symlink",
                ));
            }
        }
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path.join("manifest.json"))?;
        if !file.metadata()?.is_file() {
            return Err(error(
                "corrupt_install",
                "Installed manifest is not a regular file",
            ));
        }
        let mut bytes = Vec::new();
        (&mut file).take(256 * 1024 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > 256 * 1024 {
            return Err(error(
                "corrupt_install",
                "Installed manifest exceeds size limit",
            ));
        }
        let actual: ComponentManifest = serde_json::from_slice(&bytes)?;
        let payload = fs::symlink_metadata(path.join("payload"))?;
        if actual != *manifest || !payload.is_dir() || payload.file_type().is_symlink() {
            return Err(error(
                "corrupt_install",
                "Installed component metadata differs from catalog; no automatic replacement",
            ));
        }
        Ok(Some(InstalledComponent {
            manifest: manifest.clone(),
            payload_path: path.join("payload").to_string_lossy().into_owned(),
        }))
    }
    fn register(&self, manifest: ComponentManifest) -> Result<ComponentManifest> {
        let manifest = validate(manifest)?;
        let root = self.root()?;
        let _guard = Self::lock(&root)?;
        let mut catalog = Self::load(&root)?;
        if let Some(existing) = catalog.manifests.iter().find(|m| m.key == manifest.key) {
            if existing == &manifest {
                return Ok(manifest);
            }
            return Err(error(
                "immutable_version",
                "This component version already has a different manifest",
            ));
        }
        catalog.manifests.push(manifest.clone());
        Self::save(&root, &catalog)?;
        Ok(manifest)
    }
    fn entries(&self) -> Result<Vec<ComponentEntry>> {
        let root = self.root()?;
        let _guard = Self::lock(&root)?;
        let catalog = Self::load(&root)?;
        catalog
            .manifests
            .into_iter()
            .map(|m| {
                Ok(ComponentEntry {
                    host_compatible: manifest_compatible(&m),
                    host_dependency: crate::runner_integrity::RunnerProfile::for_manifest(&m)
                        .and_then(|p| p.host_readiness().err())
                        .map(|e| e.message),
                    installed: Self::installed(&root, &m)?.is_some(),
                    manifest: m,
                })
            })
            .collect()
    }
    fn catalog_updates(&self) -> Result<CatalogUpdateReport> {
        // Only order unambiguous dotted numeric versions. Edition/build tags
        // and arbitrary local version labels need a human choice.
        fn numeric(value: &str) -> Option<Vec<u64>> {
            let parts = value.split('.').collect::<Vec<_>>();
            if parts.is_empty() || parts.len() > 8 {
                return None;
            }
            let mut result = vec![];
            for part in parts {
                if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                result.push(part.parse().ok()?);
            }
            while result.len() > 1 && result.last() == Some(&0) {
                result.pop();
            }
            Some(result)
        }
        let root = self.root()?;
        let _guard = Self::lock(&root)?;
        let catalog = Self::load(&root)?;
        let mut groups: std::collections::BTreeMap<_, Vec<_>> = std::collections::BTreeMap::new();
        let mut report = CatalogUpdateReport::default();
        for m in &catalog.manifests {
            if !manifest_compatible(m) {
                continue;
            }
            // A numeric tag alone does not make a development build a
            // stable upgrade. Keep labelled development/prerelease choices
            // available for explicit selection without proposing them here.
            if m.capabilities
                .iter()
                .any(|v| v == "development" || v == "prerelease")
            {
                report.incomparable_versions += 1;
                continue;
            }
            let Some(version) = numeric(&m.key.version) else {
                report.incomparable_versions += 1;
                continue;
            };
            let installed = Self::installed(&root, m)?.is_some();
            let key = (
                &m.key.id,
                &m.key.os,
                &m.key.arch,
                &m.key.abi,
                &m.provider,
                m.kind as u8,
            );
            groups.entry(key).or_default().push((version, m, installed));
        }
        for group in groups.values() {
            let Some((installed_version, installed, _)) = group
                .iter()
                .filter(|(_, _, installed)| *installed)
                .max_by(|a, b| a.0.cmp(&b.0))
            else {
                continue;
            };
            let Some((_, available, _)) = group
                .iter()
                .filter(|(version, _, present)| !*present && version > installed_version)
                .max_by(|a, b| a.0.cmp(&b.0))
            else {
                continue;
            };
            let blocked = Self::relations(&root, &catalog, available)
                .err()
                .map(|e| e.message)
                .or_else(|| {
                    crate::runner_integrity::RunnerProfile::for_manifest(available)
                        .and_then(|p| p.host_readiness().err())
                        .map(|e| e.message)
                });
            report.updates.push(CatalogUpdate {
                installed: (*installed).clone(),
                available: (*available).clone(),
                blocked_reason: blocked,
            });
        }
        Ok(report)
    }
    #[cfg(target_os = "linux")]
    fn version_dir(root: &Path, key: &ComponentKey) -> PathBuf {
        // Key was validated and Store::installed verified every parent. Use
        // the native path, not InstalledComponent.payload_path's display text.
        root.join("store")
            .join(&key.id)
            .join(&key.version)
            .join(&key.os)
            .join(&key.arch)
            .join(&key.abi)
    }

    #[cfg(target_os = "linux")]
    fn storage_entries(&self) -> Result<Vec<ComponentStorageEntry>> {
        let root = self.root()?;
        let _guard = Self::lock(&root)?;
        let catalog = Self::load(&root)?;
        let mut entries = Vec::new();
        for manifest in catalog.manifests {
            if Self::installed(&root, &manifest)?.is_some() {
                let size =
                    crate::component_usage::measure(&Self::version_dir(&root, &manifest.key))?;
                entries.push(ComponentStorageEntry { manifest, size });
            }
        }
        Ok(entries)
    }

    #[cfg(target_os = "linux")]
    fn remove(&self, key: &ComponentKey) -> Result<ComponentRemoval> {
        key_check(key)?;
        let _usage = crate::component_usage::exclusive(&self.data)?;
        let (parents, _prefix_locks) = crate::component_usage::lock_environments(&self.data)?;
        let root = self.root()?;
        let _guard = Self::lock(&root)?;
        let catalog = Self::load(&root)?;
        let manifest = catalog
            .manifests
            .iter()
            .find(|m| &m.key == key)
            .ok_or_else(|| error("component_not_found", "Unknown component version"))?;
        Self::installed(&root, manifest)?
            .ok_or_else(|| error("component_not_installed", "This version is not installed"))?;
        // Preserve installed dependency relationships, even if this version is
        // not itself selected by a Wine environment.
        for other in &catalog.manifests {
            if other.dependencies.contains(key) && Self::installed(&root, other)?.is_some() {
                return Err(error(
                    "component_in_use",
                    format!(
                        "Installed {} {} depends on this version",
                        other.name, other.key.version
                    ),
                ));
            }
        }
        crate::component_usage::verify_unused(&self.data, manifest, &parents)?;
        let installed_dir = Self::version_dir(&root, key);
        let size = crate::component_usage::measure(&installed_dir)?;
        // Removing the complete immutable version from the store is the
        // atomic publication point. The original archive and catalog entry
        // are never altered. Private staging prevents any partial install
        // from being visible if physical cleanup fails.
        let stage = Builder::new().prefix(".remove-").tempdir_in(&root)?;
        fs::rename(&installed_dir, stage.path().join("version"))?;
        let parent = installed_dir.parent().unwrap();
        let mut warnings = Vec::new();
        if let Err(e) = File::open(stage.path()).and_then(|f| f.sync_all()) {
            warnings.push(format!("Could not sync the removal staging directory: {e}"));
        }
        if let Err(e) = File::open(parent).and_then(|f| f.sync_all()) {
            warnings.push(format!("Could not sync the removal directory: {e}"));
        }
        if let Err(e) = File::open(&root).and_then(|f| f.sync_all()) {
            warnings.push(format!("Could not sync the store directory: {e}"));
        }
        let stage_path = stage.path().to_path_buf();
        // std::fs::remove_dir_all (used by TempDir) never follows symlinks.
        // measure also rejected mount descendants or special files.
        if let Err(e) = stage.close() {
            warnings.push(format!("Version removed from the installed store, but residual files may remain at {}: {e}", stage_path.display()));
        }
        Ok(ComponentRemoval {
            key: key.clone(),
            size,
            cleanup_warning: (!warnings.is_empty()).then(|| warnings.join("; ")),
        })
    }
    fn relations(root: &Path, catalog: &Catalog, manifest: &ComponentManifest) -> Result<()> {
        for dep in &manifest.dependencies {
            let entry = catalog
                .manifests
                .iter()
                .find(|m| &m.key == dep)
                .ok_or_else(|| {
                    error(
                        "dependency_missing",
                        format!("Register dependency {} {}", dep.id, dep.version),
                    )
                })?;
            if Self::installed(root, entry)?.is_none() {
                return Err(error(
                    "dependency_missing",
                    format!("Install dependency {} {}", dep.id, dep.version),
                ));
            }
        }
        for other in &catalog.manifests {
            if (manifest.conflicts.contains(&other.key) || other.conflicts.contains(&manifest.key))
                && Self::installed(root, other)?.is_some()
            {
                return Err(error(
                    "component_conflict",
                    format!(
                        "Conflicts with installed {} {}",
                        other.key.id, other.key.version
                    ),
                ));
            }
        }
        Ok(())
    }
    fn manifest_for(&self, key: &ComponentKey) -> Result<ComponentManifest> {
        key_check(key)?;
        if !compatible(key) {
            return Err(error(
                "incompatible_component",
                "Component target does not match this host",
            ));
        }
        let root = self.root()?;
        let _guard = Self::lock(&root)?;
        let catalog = Self::load(&root)?;
        let manifest = catalog
            .manifests
            .iter()
            .find(|m| &m.key == key)
            .ok_or_else(|| {
                error(
                    "component_not_found",
                    "Register the component manifest first",
                )
            })?;
        if !manifest_compatible(manifest) {
            return Err(if manifest.kind == ComponentKind::Runner {
                error(
                    "unsupported_runner",
                    "Runner target is not supported by this platform adapter",
                )
            } else {
                error(
                    "unsupported_component",
                    "Graphics components require x86-64 Windows-PE ABI",
                )
            });
        }
        Self::relations(&root, &catalog, manifest)?;
        Ok(manifest.clone())
    }
    fn catalog_match(
        catalog: &Catalog,
        manifest: &ComponentManifest,
        allow_register: bool,
    ) -> Result<bool> {
        match catalog.manifests.iter().find(|m| m.key == manifest.key) {
            Some(existing) if existing == manifest => Ok(false),
            Some(_) => Err(error(
                "immutable_version",
                "This component version already has a different manifest",
            )),
            None if allow_register => Ok(true),
            None => Err(error(
                "component_not_found",
                "Register the component manifest first",
            )),
        }
    }
    fn check_local_identity(catalog: &Catalog, manifest: &ComponentManifest) -> Result<()> {
        for entry in &catalog.manifests {
            if entry.key.id == manifest.key.id
                && entry.key.version == manifest.key.version
                && entry.key.os == manifest.key.os
                && entry.key.arch == manifest.key.arch
            {
                let mut candidate = manifest.clone();
                candidate.key.abi = entry.key.abi.clone();
                if candidate != *entry {
                    return Err(error(
                        "immutable_version",
                        "This local runner ID/version already has a different manifest",
                    ));
                }
            }
        }
        Ok(())
    }
    fn perform(
        &self,
        manifest: &ComponentManifest,
        local: Option<File>,
        allow_register: bool,
        task: &SharedTask,
    ) -> Result<InstalledComponent> {
        let root = self.root()?;
        {
            let _guard = Self::lock(&root)?;
            let catalog = Self::load(&root)?;
            if allow_register {
                Self::check_local_identity(&catalog, manifest)?;
            } else {
                Self::catalog_match(&catalog, manifest, false)?;
            }
            // A caller explicitly supplying an archive expects that exact
            // archive to be verified, even if a payload already exists.
            if local.is_none()
                && let Some(installed) = Self::installed(&root, manifest)?
            {
                let payload = Path::new(&installed.payload_path);
                match manifest.kind {
                    ComponentKind::Dxvk | ComponentKind::Vkd3d | ComponentKind::Nvapi => {
                        let layer = GraphicsLayer::from_kind(manifest.kind).unwrap();
                        if crate::dxvk_integrity::graphics_index_path(payload, layer).exists() {
                            crate::dxvk_integrity::resolve(payload, manifest)?;
                            return Ok(installed);
                        }
                    }
                    ComponentKind::Runner => {
                        if crate::runner_integrity::index_path(payload).exists() {
                            crate::runner_integrity::describe(payload, manifest, true)?;
                            return Ok(installed);
                        }
                    }
                    _ => return Ok(installed),
                }
                // Legacy staging predates the per-DLL integrity index. Reverify
                // against the original pinned archive rather than trusting files.
            }
        }
        if manifest.kind == ComponentKind::Runner && !crate::runner_integrity::supported(manifest) {
            return Err(error(
                "unsupported_runner",
                "Runner target is not supported by this platform adapter",
            ));
        }
        task.check()?;
        let stage = Builder::new().prefix(".install-").tempdir_in(&root)?;
        let archive = stage.path().join("artifact");
        let max_size = manifest.artifact.size_bytes.unwrap_or(MAX_ARCHIVE);
        let mut buffer = [0u8; 64 * 1024];
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&archive)?;
        if let Some(mut source) = local {
            task.phase("copying");
            task.progress(0);
            source.seek(SeekFrom::Start(0))?;
            let mut count = 0u64;
            loop {
                task.check()?;
                let n = source.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                count += n as u64;
                if count > max_size {
                    return Err(error(
                        "archive_limit",
                        "Artifact exceeds declared or maximum size",
                    ));
                }
                output.write_all(&buffer[..n])?;
                task.progress(count);
            }
            output.sync_all()?;
            drop(output);
        } else {
            drop(output);
            if manifest.artifact.source == ArtifactSource::Local {
                return Err(error(
                    "local_archive_required",
                    "Select the original matching local archive; this runner has no download URL",
                ));
            }
            task.phase("downloading");
            self.downloader.fetch(&root, manifest, &archive, task)?;
            File::open(&archive)?.sync_all()?;
        }
        task.check()?;
        task.phase("verifying");
        let mut reader = File::open(&archive)?;
        let mut hash = Sha256::new();
        let mut count = 0u64;
        loop {
            task.check()?;
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            count += n as u64;
            if count > max_size {
                return Err(error(
                    "archive_limit",
                    "Artifact exceeds declared or maximum size",
                ));
            }
            hash.update(&buffer[..n]);
        }
        if count == 0
            || manifest
                .artifact
                .size_bytes
                .is_some_and(|size| count != size)
        {
            return Err(error(
                "size_mismatch",
                "Artifact size does not match manifest",
            ));
        }
        if format!("{:x}", hash.finalize()) != manifest.artifact.sha256 {
            return Err(error(
                "checksum_mismatch",
                "Artifact SHA-256 does not match manifest",
            ));
        }
        task.check()?;
        let result = stage.path().join("result");
        let payload = result.join("payload");
        fs::create_dir(&result)?;
        fs::create_dir(&payload)?;
        task.phase("extracting");
        extract(
            File::open(archive)?,
            manifest.artifact.format,
            &payload,
            task,
        )?;
        // A local import derives its exact ABI from the single verified staged
        // layout, never from the name or a user guess. No duplicate extraction.
        let mut detected_manifest = manifest.clone();
        if allow_register {
            let profile = crate::runner_integrity::detect_profile(&payload)?;
            detected_manifest.key.abi = profile.abi().into();
            task.state.lock().unwrap().key = detected_manifest.key.clone();
        }
        let manifest = &detected_manifest;
        let graphics_index = if let Some(layer) = GraphicsLayer::from_kind(manifest.kind) {
            let index = crate::dxvk_integrity::build_index(&payload, manifest)?;
            crate::dxvk_integrity::write_json(
                &crate::dxvk_integrity::graphics_index_path(&payload, layer),
                &index,
            )?;
            Some(index)
        } else {
            None
        };
        let runner_index = if manifest.kind == ComponentKind::Runner {
            task.phase("verifying_runner");
            let index = crate::runner_integrity::build_index(&payload, manifest)?;
            crate::runner_integrity::write_index(&payload, &index)?;
            Some(index)
        } else {
            None
        };
        let path = result.join("manifest.json");
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        serde_json::to_writer_pretty(&mut file, manifest)?;
        file.sync_all()?;
        File::open(&result)?.sync_all()?;
        // Only publish a complete, verified extraction. No operation follows
        // an archive-created symlink while extracting any file.
        let _guard = Self::lock(&root)?;
        let mut catalog = Self::load(&root)?;
        if allow_register {
            Self::check_local_identity(&catalog, manifest)?;
        }
        let register = Self::catalog_match(&catalog, manifest, allow_register)?;
        Self::relations(&root, &catalog, manifest)?;
        if let Some(installed) = Self::installed(&root, manifest)? {
            if register {
                return Err(error(
                    "immutable_version",
                    "Unregistered component destination already exists; refusing automatic adoption",
                ));
            }
            if let Some(index) = graphics_index {
                let layer = GraphicsLayer::from_kind(manifest.kind).unwrap();
                let existing = Path::new(&installed.payload_path);
                if crate::dxvk_integrity::build_index(existing, manifest)? != index {
                    return Err(error(
                        "component_modified",
                        "Existing graphics payload differs from verified archive",
                    ));
                }
                let path = crate::dxvk_integrity::graphics_index_path(existing, layer);
                if path.exists() {
                    crate::dxvk_integrity::resolve(existing, manifest)?;
                } else {
                    let mut state = task.state.lock().unwrap();
                    task.check()?;
                    state.phase = "publishing".into();
                    crate::dxvk_integrity::write_json(&path, &index)?;
                }
            }
            if let Some(index) = runner_index {
                let existing = Path::new(&installed.payload_path);
                if crate::runner_integrity::build_index(existing, manifest)? != index {
                    return Err(error(
                        "component_modified",
                        "Existing runner differs from verified archive",
                    ));
                }
                if crate::runner_integrity::index_path(existing).exists() {
                    crate::runner_integrity::describe(existing, manifest, true)?;
                } else {
                    let mut state = task.state.lock().unwrap();
                    task.check()?;
                    state.phase = "publishing".into();
                    crate::runner_integrity::write_index(existing, &index)?;
                }
            }
            return Ok(installed);
        }
        let mut destination = root.clone();
        for part in [
            "store",
            &manifest.key.id,
            &manifest.key.version,
            &manifest.key.os,
            &manifest.key.arch,
        ] {
            destination.push(part);
            plain_dir(&destination)?;
        }
        destination.push(&manifest.key.abi);
        // The task mutex serializes cancellation against the irreversible
        // publish step. Once renamed the task has succeeded, not cancelled.
        let mut state = task.state.lock().unwrap();
        task.check()?;
        state.phase = "publishing".into();
        if fs::symlink_metadata(&destination).is_ok() {
            return Err(error(
                "immutable_version",
                "Component destination already exists",
            ));
        }
        if register {
            // The complete archive and runner layout are already verified. A
            // crash between catalog save and directory rename merely leaves a
            // valid pinned-but-uninstalled record; retry the same archive.
            catalog.manifests.push(manifest.clone());
            Self::save(&root, &catalog)?;
        }
        #[cfg(target_os = "linux")]
        crate::snapshot_linux::rename_flags(&result, &destination, libc::RENAME_NOREPLACE)?;
        #[cfg(not(target_os = "linux"))]
        fs::rename(&result, &destination)?;
        File::open(destination.parent().unwrap())?.sync_all()?;
        let installed = InstalledComponent {
            manifest: manifest.clone(),
            payload_path: destination.join("payload").to_string_lossy().into_owned(),
        };
        // Keep the task nonterminal until the worker drops the shared usage
        // guard. The publishing phase is already beyond cancellation.
        Ok(installed)
    }
}

#[path = "component_download.rs"]
mod download;
use download::{ArtifactDownloader, LinuxCurl};

fn relative(path: &Path) -> Result<PathBuf> {
    let raw = path
        .to_str()
        .ok_or_else(|| error("unsafe_archive", "Archive path must be UTF-8"))?;
    if raw.len() > 4096 || raw.contains('\\') || raw.contains(':') || raw.contains('\0') {
        return Err(error("unsafe_archive", "Invalid archive path"));
    }
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(p) => out.push(p),
            Component::CurDir => (),
            _ => {
                return Err(error(
                    "unsafe_archive",
                    "Absolute path or traversal is not permitted",
                ));
            }
        }
    }
    if out.components().count() > 48 {
        return Err(error(
            "unsafe_archive",
            "Archive path nesting exceeds limit",
        ));
    }
    Ok(out)
}
fn safe_link(link: &Path, target: &Path) -> Result<()> {
    let raw = target
        .to_str()
        .ok_or_else(|| error("unsafe_archive", "Symlink must be UTF-8"))?;
    if raw.len() > 4096
        || raw.is_empty()
        || raw.contains('\\')
        || raw.contains(':')
        || raw.contains('\0')
    {
        return Err(error("unsafe_archive", "Invalid symbolic-link target"));
    }
    let mut normalized = link.parent().unwrap_or(Path::new("")).to_path_buf();
    for part in target.components() {
        match part {
            Component::Normal(p) => normalized.push(p),
            Component::CurDir => (),
            Component::ParentDir => {
                if !normalized.pop() {
                    return Err(error("unsafe_archive", "Symbolic link escapes payload"));
                }
            }
            _ => {
                return Err(error(
                    "unsafe_archive",
                    "Absolute symbolic link is not permitted",
                ));
            }
        }
    }
    Ok(())
}
struct BoundedRead {
    inner: Box<dyn Read>,
    remaining: u64,
}
impl Read for BoundedRead {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            return Err(std::io::Error::other(
                "Decompressed archive size limit reached",
            ));
        }
        let limit = buf.len().min(self.remaining as usize);
        let n = self.inner.read(&mut buf[..limit])?;
        self.remaining -= n as u64;
        Ok(n)
    }
}
fn ensure_payload_dirs(
    payload: &Path,
    relative: &Path,
    dirs: &mut HashSet<PathBuf>,
    file_count: usize,
) -> Result<()> {
    let mut rel = PathBuf::new();
    for component in relative.components() {
        rel.push(component.as_os_str());
        if dirs.insert(rel.clone()) {
            if dirs.len() + file_count > MAX_ENTRIES {
                return Err(error("archive_limit", "Too many payload objects"));
            }
            plain_dir(&payload.join(&rel))?;
        }
    }
    Ok(())
}
fn extract(file: File, format: ArchiveFormat, payload: &Path, task: &SharedTask) -> Result<()> {
    let read: Box<dyn Read> = match format {
        ArchiveFormat::Tar => Box::new(file),
        ArchiveFormat::TarGz => Box::new(MultiGzDecoder::new(file)),
        ArchiveFormat::TarZst => {
            let mut decoder = zstd::stream::read::Decoder::new(file)?;
            decoder.window_log_max(27)?;
            Box::new(decoder)
        }
        ArchiveFormat::TarXz => Box::new(XzDecoder::new_stream(
            file,
            xz2::stream::Stream::new_stream_decoder(128 * 1024 * 1024, xz2::stream::CONCATENATED)
                .map_err(|e| error("invalid_archive", e.to_string()))?,
        )),
    };
    let mut archive = tar::Archive::new(BoundedRead {
        inner: read,
        remaining: MAX_UNPACKED + (MAX_ENTRIES as u64) * 1024 + 1024,
    });
    let mut total = 0u64;
    let mut count = 0usize;
    let mut links = Vec::<(PathBuf, PathBuf, bool)>::new();
    let mut seen = HashSet::new();
    let mut directories = HashSet::new();
    // Raw iteration bounds metadata allocation. Support only a single GNU
    // long pathname/link record per member; PAX and other extensions stay rejected.
    let mut long_path: Option<PathBuf> = None;
    let mut long_link: Option<PathBuf> = None;
    for item in archive.entries()?.raw(true) {
        task.check()?;
        let mut entry = item?;
        count += 1;
        if count > MAX_ENTRIES {
            return Err(error("archive_limit", "Too many archive entries"));
        }
        let kind = entry.header().entry_type();
        if kind.is_gnu_longname() || kind.is_gnu_longlink() {
            let slot = if kind.is_gnu_longname() {
                &mut long_path
            } else {
                &mut long_link
            };
            if slot.is_some() || entry.size() < 2 || entry.size() > 4097 {
                return Err(error("unsafe_archive", "Invalid GNU long path record"));
            }
            let size = entry.size() as usize;
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            if bytes.len() != size || bytes.pop() != Some(0) || bytes.contains(&0) {
                return Err(error("unsafe_archive", "Invalid GNU path terminator"));
            }
            let value = String::from_utf8(bytes)
                .map_err(|_| error("unsafe_archive", "GNU path must be UTF-8"))?;
            *slot = Some(PathBuf::from(value));
            continue;
        }
        let rel = match long_path.take() {
            Some(path) => relative(&path)?,
            None => relative(&entry.path()?)?,
        };
        let extended_link = long_link.take();
        if extended_link.is_some() && !kind.is_symlink() && !kind.is_hard_link() {
            return Err(error("unsafe_archive", "GNU link metadata without a link"));
        }
        // Even a "." directory may not declare data. Checking this before
        // the empty-root shortcut prevents tar iteration silently skipping it.
        if kind.is_dir() && entry.size() != 0 {
            return Err(error("invalid_archive", "Directory has a data payload"));
        }
        if rel.as_os_str().is_empty() {
            if kind.is_dir() {
                continue;
            } else {
                return Err(error("unsafe_archive", "Empty archive path"));
            }
        }
        let dest = payload.join(&rel);
        if kind.is_dir() {
            ensure_payload_dirs(payload, &rel, &mut directories, seen.len())?;
            continue;
        }
        if !seen.insert(rel.clone()) {
            return Err(error("unsafe_archive", "Duplicate archive file or link"));
        }
        ensure_payload_dirs(payload, rel.parent().unwrap(), &mut directories, seen.len())?;
        if seen.len() + directories.len() > MAX_ENTRIES {
            return Err(error("archive_limit", "Too many payload objects"));
        }
        if kind.is_file() {
            let size = entry.size();
            total = total
                .checked_add(size)
                .ok_or_else(|| error("archive_limit", "Unpacked size overflow"))?;
            if total > MAX_UNPACKED || size > MAX_ARCHIVE {
                return Err(error("archive_limit", "Unpacked size exceeds limits"));
            }
            let mode = if entry.header().mode()? & 0o111 != 0 {
                0o755
            } else {
                0o644
            };
            let mut out = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(mode)
                .open(&dest)?;
            out.set_permissions(Permissions::from_mode(mode))?;
            let mut remaining = size;
            let mut buf = [0u8; 64 * 1024];
            while remaining > 0 {
                task.check()?;
                let n = entry.read(&mut buf)?;
                if n == 0 || n as u64 > remaining {
                    return Err(error(
                        "invalid_archive",
                        "Truncated or invalid archive member",
                    ));
                }
                out.write_all(&buf[..n])?;
                remaining -= n as u64;
            }
            out.sync_all()?;
        } else if kind.is_symlink() || kind.is_hard_link() {
            if entry.size() != 0 {
                return Err(error("invalid_archive", "Link has a data payload"));
            }
            let target = match extended_link {
                Some(target) => target,
                None => entry
                    .link_name()?
                    .ok_or_else(|| error("unsafe_archive", "Missing link target"))?
                    .into_owned(),
            };
            if kind.is_symlink() {
                safe_link(&rel, &target)?;
            } else {
                relative(&target)?;
            }
            links.push((rel, target, kind.is_symlink()));
        } else {
            return Err(error(
                "unsafe_archive",
                "Special archive entry types are not permitted",
            ));
        }
    }
    // tar stops on the first zero header, before a compressed stream has
    // necessarily consumed its integrity trailer. Drain the SAME bounded
    // reader to EOF so gzip/xz/zstd can check their complete streams. Only
    // zero tar padding after the terminator is allowed; a second archive
    // or hidden nonzero suffix is not part of the verified extraction.
    let mut tail = archive.into_inner();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        task.check()?;
        let n = tail.read(&mut buffer).map_err(|e| {
            error(
                "invalid_archive",
                format!("Archive stream did not finish cleanly: {e}"),
            )
        })?;
        if n == 0 {
            break;
        }
        if buffer[..n].iter().any(|byte| *byte != 0) {
            return Err(error("invalid_archive", "Nonzero data after tar end"));
        }
    }
    if long_path.is_some() || long_link.is_some() {
        return Err(error("unsafe_archive", "Orphaned GNU long path metadata"));
    }
    if seen.is_empty() {
        return Err(error(
            "invalid_archive",
            "Archive contains no payload files",
        ));
    }
    for (path, target, is_symlink) in &links {
        task.check()?;
        if *is_symlink {
            continue;
        }
        let source = payload.join(relative(target)?);
        let meta = fs::symlink_metadata(&source)?;
        if !meta.is_file() || meta.file_type().is_symlink() {
            return Err(error(
                "unsafe_archive",
                "Hardlink target must be a regular payload file",
            ));
        }
        fs::hard_link(source, payload.join(path))?;
    }
    for (path, target, is_symlink) in &links {
        task.check()?;
        if *is_symlink {
            symlink(target, payload.join(path))?;
        }
    }
    let canonical = payload.canonicalize()?;
    for (path, _, is_symlink) in &links {
        if *is_symlink {
            let resolved = payload
                .join(path)
                .canonicalize()
                .map_err(|_| error("unsafe_archive", "Dangling or cyclic symbolic link"))?;
            if !resolved.starts_with(&canonical) {
                return Err(error("unsafe_archive", "Symbolic link escaped the payload"));
            }
        }
    }
    let mut dirs = vec![payload.to_path_buf()];
    let mut index = 0;
    while index < dirs.len() {
        for entry in fs::read_dir(&dirs[index])? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                dirs.push(entry.path());
            }
        }
        index += 1;
    }
    for dir in dirs.iter().rev() {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

struct SharedTask {
    state: Mutex<InstallTask>,
    cancel: AtomicBool,
    pause: AtomicBool,
}
impl SharedTask {
    fn check(&self) -> Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            Err(error("cancelled", "Installation cancelled"))
        } else if self.pause.load(Ordering::Acquire) {
            Err(error(
                "paused",
                "Download paused; resume explicitly from the pinned catalog",
            ))
        } else {
            Ok(())
        }
    }
    fn phase(&self, phase: &str) {
        let mut state = self.state.lock().unwrap();
        state.status = TaskStatus::Running;
        state.phase = phase.into();
    }
    fn progress(&self, bytes: u64) {
        self.state.lock().unwrap().bytes_processed = bytes;
    }
    fn finish(&self, result: Result<InstalledComponent>) {
        let mut state = self.state.lock().unwrap();
        if state.status == TaskStatus::Succeeded {
            return;
        }
        match result {
            Ok(installed) => {
                state.status = TaskStatus::Succeeded;
                state.phase = "complete".into();
                state.installed = Some(installed);
            }
            Err(e) => {
                state.status = if e.code == "cancelled" || self.cancel.load(Ordering::Acquire) {
                    TaskStatus::Cancelled
                } else if e.code == "paused" {
                    TaskStatus::Paused
                } else {
                    TaskStatus::Failed
                };
                state.phase = if state.status == TaskStatus::Cancelled {
                    "cancelled"
                } else if state.status == TaskStatus::Paused {
                    "paused"
                } else {
                    "failed"
                }
                .into();
                state.error = Some(e);
            }
        }
    }
}
struct Entry {
    task: Arc<SharedTask>,
    worker: JoinHandle<()>,
}
pub struct ComponentManager {
    store: Arc<Store>,
    tasks: Mutex<Vec<Entry>>,
    next: AtomicU64,
}
impl ComponentManager {
    pub fn new(root: PathBuf) -> Self {
        Self {
            store: Arc::new(Store {
                data: root,
                downloader: Box::new(LinuxCurl::default()),
            }),
            tasks: Mutex::new(vec![]),
            next: AtomicU64::new(0),
        }
    }
}
impl ComponentManager {
    fn resolve_layer(&self, key: &ComponentKey, layer: GraphicsLayer) -> Result<GraphicsBundle> {
        let manifest = self.store.manifest_for(key)?;
        if GraphicsLayer::from_kind(manifest.kind) != Some(layer) || !graphics_target(key) {
            return Err(error(
                "unsupported_component",
                format!("Select an x86-64 Windows-PE {} component", layer.name()),
            ));
        }
        let root = self.store.root()?;
        let _guard = Store::lock(&root)?;
        let installed = Store::installed(&root, &manifest)?.ok_or_else(|| {
            error(
                "component_not_installed",
                format!("Install this {} version first", layer.name()),
            )
        })?;
        crate::dxvk_integrity::resolve(Path::new(&installed.payload_path), &manifest)
    }
}

fn local_archive(path: &str) -> Result<File> {
    let path = Path::new(path);
    if !path.is_absolute()
        || path.as_os_str().len() > 4096
        || !path
            .components()
            .all(|part| matches!(part, Component::RootDir | Component::Normal(_)))
    {
        return Err(error(
            "invalid_archive",
            "Select a bounded absolute archive file path",
        ));
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| {
            error(
                "invalid_archive",
                format!("Cannot open a plain local archive: {e}"),
            )
        })?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ARCHIVE {
        return Err(error(
            "invalid_archive",
            "Local archive must be a nonempty regular file of at most 1 GiB",
        ));
    }
    Ok(file)
}
fn local_format(path: &str) -> Result<ArchiveFormat> {
    let filename = Path::new(path)
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or_else(|| error("invalid_archive", "Archive filename must be UTF-8"))?
        .to_ascii_lowercase();
    if filename.ends_with(".tar.xz") {
        Ok(ArchiveFormat::TarXz)
    } else if filename.ends_with(".tar.gz") {
        Ok(ArchiveFormat::TarGz)
    } else if filename.ends_with(".tar.zst") {
        Ok(ArchiveFormat::TarZst)
    } else if filename.ends_with(".tar") {
        Ok(ArchiveFormat::Tar)
    } else {
        Err(error(
            "invalid_archive",
            "Use .tar, .tar.xz, .tar.gz or .tar.zst",
        ))
    }
}
fn pin_local_runner(
    source: &mut File,
    key: ComponentKey,
    name: String,
    format: ArchiveFormat,
    task: &SharedTask,
) -> Result<ComponentManifest> {
    task.phase("hashing_local_archive");
    let before = source.metadata()?;
    let mut hash = Sha256::new();
    let mut count = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        task.check()?;
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > MAX_ARCHIVE || count > before.len() {
            return Err(error("archive_changed", "Local archive grew while hashing"));
        }
        hash.update(&buffer[..n]);
        task.progress(count);
    }
    let after = source.metadata()?;
    if count == 0
        || count != before.len()
        || before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err(error(
            "archive_changed",
            "Local archive changed while hashing",
        ));
    }
    source.seek(SeekFrom::Start(0))?;
    validate(ComponentManifest {
        schema_version: 1,
        key,
        name,
        kind: ComponentKind::Runner,
        provider: "Local archive".into(),
        license: "Unspecified (local archive)".into(),
        source_url: None,
        dependencies: vec![],
        conflicts: vec![],
        capabilities: vec!["wine".into(), "wow64".into()],
        artifact: Artifact {
            source: ArtifactSource::Local,
            url: None,
            sha256: format!("{:x}", hash.finalize()),
            size_bytes: Some(count),
            format,
        },
    })
}
impl ComponentManager {
    fn start_install(
        &self,
        request: InstallRequest,
        expected: Option<&str>,
    ) -> Result<InstallTask> {
        let usage_guard = self.usage_guard()?;
        let manifest = self.store.manifest_for(&request.key)?;
        if expected.is_some_and(|sha| sha != manifest.artifact.sha256) {
            return Err(error(
                "artifact_changed",
                "Pinned artifact digest changed; check catalog and confirm again",
            ));
        }
        if manifest.artifact.source == ArtifactSource::Local && request.local_archive.is_none() {
            return Err(error(
                "local_archive_required",
                "This version has no download URL; select the matching local archive",
            ));
        }
        let local = request
            .local_archive
            .as_deref()
            .map(local_archive)
            .transpose()?;
        self.start_task(
            manifest.key.clone(),
            manifest.artifact.size_bytes,
            usage_guard,
            move |store, task| store.perform(&manifest, local, false, task),
        )
    }
    fn start_task(
        &self,
        key: ComponentKey,
        total_bytes: Option<u64>,
        usage_guard: Box<dyn Send>,
        job: impl FnOnce(&Store, &SharedTask) -> Result<InstalledComponent> + Send + 'static,
    ) -> Result<InstallTask> {
        let mut tasks = self.tasks.lock().unwrap();
        if tasks
            .iter()
            .filter(|e| !e.task.state.lock().unwrap().status.terminal())
            .count()
            >= 2
        {
            return Err(error(
                "task_limit",
                "At most two concurrent component installs",
            ));
        }
        if tasks.iter().any(|e| {
            let s = e.task.state.lock().unwrap();
            s.key == key && !s.status.terminal()
        }) {
            return Err(error("task_busy", "This version is already installing"));
        }
        while tasks.len() >= 32 {
            if let Some(i) = tasks.iter().position(|e| e.worker.is_finished()) {
                let _ = tasks.remove(i).worker.join();
            } else {
                return Err(error("task_limit", "Too many retained tasks"));
            }
        }
        let state = InstallTask {
            id: format!(
                "install-{}-{}",
                std::process::id(),
                self.next.fetch_add(1, Ordering::Relaxed)
            ),
            key,
            status: TaskStatus::Queued,
            phase: "queued".into(),
            bytes_processed: 0,
            total_bytes,
            error: None,
            installed: None,
        };
        let task = Arc::new(SharedTask {
            state: Mutex::new(state.clone()),
            cancel: AtomicBool::new(false),
            pause: AtomicBool::new(false),
        });
        let store = self.store.clone();
        let handle = task.clone();
        let worker = thread::Builder::new()
            .name("component-install".into())
            .spawn(move || {
                let result = job(&store, &handle);
                // Shared gate covers the whole install, catalog publication
                // and staging cleanup; release it before terminal visibility.
                drop(usage_guard);
                handle.finish(result);
            })?;
        tasks.push(Entry { task, worker });
        Ok(state)
    }
}
impl ComponentService for ComponentManager {
    fn catalog(&self) -> Result<Vec<ComponentEntry>> {
        self.store.entries()
    }
    #[cfg(target_os = "linux")]
    fn storage(&self) -> Result<Vec<ComponentStorageEntry>> {
        self.store.storage_entries()
    }
    #[cfg(target_os = "linux")]
    fn remove(&self, key: &ComponentKey) -> Result<ComponentRemoval> {
        self.store.remove(key)
    }
    #[cfg(target_os = "linux")]
    fn usage_guard(&self) -> Result<Box<dyn Send>> {
        Ok(Box::new(component_usage_shared(&self.store.data)?))
    }
    fn import(&self, manifest_path: &str) -> Result<ComponentManifest> {
        let path = Path::new(manifest_path);
        if !path.is_absolute() {
            return Err(error(
                "invalid_manifest_path",
                "Select an absolute local manifest path",
            ));
        }
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        if !file.metadata()?.is_file() {
            return Err(error(
                "invalid_manifest_path",
                "Manifest must be a regular file",
            ));
        }
        let mut bytes = Vec::new();
        (&mut file).take(256 * 1024 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > 256 * 1024 {
            return Err(error("invalid_manifest", "Manifest exceeds 256 KiB"));
        }
        self.store.register(serde_json::from_slice(&bytes)?)
    }
    fn register(&self, manifest: ComponentManifest) -> Result<ComponentManifest> {
        self.store.register(manifest)
    }
    fn resolve_dxvk(&self, key: &ComponentKey) -> Result<DxvkBundle> {
        self.resolve_layer(key, GraphicsLayer::Dxvk)
    }
    fn resolve_vkd3d(&self, key: &ComponentKey) -> Result<Vkd3dBundle> {
        self.resolve_layer(key, GraphicsLayer::Vkd3d)
    }
    fn resolve_nvapi(&self, key: &ComponentKey) -> Result<NvapiBundle> {
        self.resolve_layer(key, GraphicsLayer::Nvapi)
    }
    fn managed_runtimes(&self) -> Result<Vec<crate::domain::Runtime>> {
        let root = self.store.root()?;
        let _guard = Store::lock(&root)?;
        let catalog = Store::load(&root)?;
        let mut result = vec![];
        for manifest in &catalog.manifests {
            if !crate::runner_integrity::supported(manifest)
                || crate::runner_integrity::RunnerProfile::for_manifest(manifest)
                    .is_some_and(|p| p.host_readiness().is_err())
            {
                continue;
            }
            if let Some(installed) = Store::installed(&root, manifest)?
                && let Ok(runtime) = crate::runner_integrity::describe(
                    Path::new(&installed.payload_path),
                    manifest,
                    false,
                )
            {
                result.push(runtime);
            }
        }
        Ok(result)
    }
    fn resolve_runner(&self, id: &str) -> Result<crate::domain::Runtime> {
        let root = self.store.root()?;
        let _guard = Store::lock(&root)?;
        let catalog = Store::load(&root)?;
        let manifest = catalog
            .manifests
            .iter()
            .find(|m| {
                crate::runner_integrity::supported(m)
                    && crate::runner_integrity::runtime_id(m).is_ok_and(|v| v == id)
            })
            .ok_or_else(|| error("runtime_not_found", "Unknown managed runner"))?;
        Store::relations(&root, &catalog, manifest)?;
        let installed = Store::installed(&root, manifest)?.ok_or_else(|| {
            error(
                "component_not_installed",
                "Install the selected runner first",
            )
        })?;
        crate::runner_integrity::RunnerProfile::for_manifest(manifest)
            .unwrap()
            .host_readiness()?;
        crate::runner_integrity::describe(Path::new(&installed.payload_path), manifest, true)
    }
    fn has_active(&self) -> bool {
        self.tasks
            .lock()
            .unwrap()
            .iter()
            .any(|e| !e.task.state.lock().unwrap().status.terminal())
    }
    fn tasks(&self) -> Result<Vec<InstallTask>> {
        Ok(self
            .tasks
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.task.state.lock().unwrap().clone())
            .collect())
    }
    fn install(&self, request: InstallRequest) -> Result<InstallTask> {
        self.start_install(request, None)
    }
    fn install_pinned(
        &self,
        request: InstallRequest,
        expected_sha256: &str,
    ) -> Result<InstallTask> {
        self.start_install(request, Some(expected_sha256))
    }
    fn import_local_runner(&self, request: ImportLocalRunnerRequest) -> Result<InstallTask> {
        let usage_guard = self.usage_guard()?;
        let key = ComponentKey {
            id: request.id,
            version: request.version,
            os: "linux".into(),
            arch: "x86_64".into(),
            abi: "glibc-wow64".into(),
        };
        key_check(&key)?;
        let name = crate::storage::validate_name(&request.name)?.to_owned();
        if !compatible(&key)
            || !cfg!(all(
                target_os = "linux",
                target_arch = "x86_64",
                target_env = "gnu"
            ))
        {
            return Err(error(
                "unsupported_runner",
                "This host does not support the generic Linux x86-64 glibc WoW64 runner",
            ));
        }
        let format = local_format(&request.path)?;
        let mut source = local_archive(&request.path)?;
        let size = source.metadata()?.len();
        let task_key = key.clone();
        self.start_task(task_key, Some(size), usage_guard, move |store, task| {
            let manifest = pin_local_runner(&mut source, key, name, format, task)?;
            store.perform(&manifest, Some(source), true, task)
        })
    }
    fn pause(&self, id: &str) -> Result<InstallTask> {
        let tasks = self.tasks.lock().unwrap();
        let entry = tasks
            .iter()
            .find(|e| e.task.state.lock().unwrap().id == id)
            .ok_or_else(|| error("task_not_found", "Unknown install task"))?;
        let mut state = entry.task.state.lock().unwrap();
        if state.status.terminal() {
            return Ok(state.clone());
        }
        if state.phase != "downloading" || state.total_bytes.is_none() {
            return Err(error(
                "task_not_pausable",
                "Only a pinned HTTPS artifact download can be paused",
            ));
        }
        entry.task.pause.store(true, Ordering::Release);
        state.phase = "pausing".into();
        Ok(state.clone())
    }
    fn download_cache(&self) -> Result<Vec<DownloadCacheEntry>> {
        download::list(&self.store.root()?)
    }
    fn discard_download(&self, id: &str) -> Result<()> {
        download::discard(&self.store.root()?, id)
    }
    #[cfg(target_os = "linux")]
    fn check_upstream_release(&self, provider: UpstreamProvider) -> Result<UpstreamRelease> {
        Ok(crate::component_upstream::lookup(provider))
    }
    fn check_catalog_updates(&self) -> Result<CatalogUpdateReport> {
        self.store.catalog_updates()
    }
    fn cancel(&self, id: &str) -> Result<InstallTask> {
        let tasks = self.tasks.lock().unwrap();
        let entry = tasks
            .iter()
            .find(|e| e.task.state.lock().unwrap().id == id)
            .ok_or_else(|| error("task_not_found", "Unknown install task"))?;
        let mut state = entry.task.state.lock().unwrap();
        if state.phase == "pausing" {
            return Err(error(
                "task_pausing",
                "Wait for pause to finish, then explicitly discard the cached download if desired",
            ));
        }
        if !state.status.terminal() && state.phase != "publishing" {
            entry.task.cancel.store(true, Ordering::Release);
            state.phase = "cancelling".into();
        }
        Ok(state.clone())
    }
}
impl Drop for ComponentManager {
    fn drop(&mut self) {
        for entry in self.tasks.get_mut().unwrap().drain(..) {
            let _ = entry.worker.join();
        }
    }
}
