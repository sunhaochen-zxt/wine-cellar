// SPDX-License-Identifier: GPL-3.0-only
//! Private resumable artifact cache. A response is never appended until its
//! HTTP range and strong validator have been checked; every complete artifact
//! is SHA-256 verified against the immutable manifest before staging.
use super::{MAX_ARCHIVE, SharedTask, error, https, validate};
use crate::{
    components::{ComponentManifest, DownloadCacheEntry},
    domain::{CellarError, Result},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::Builder;
use url::Url;

const CACHE_BYTES: u64 = MAX_ARCHIVE;
const CACHE_ENTRIES: usize = 16;
const HEADERS_LIMIT: u64 = 64 * 1024;
const CACHE_DIR: &str = "download-cache";

fn identity(manifest: &ComponentManifest) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(manifest)?)
    ))
}
fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn owned_dir(path: &Path, create: bool) -> Result<()> {
    if create {
        match DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
        return Err(error(
            "unsafe_download_cache",
            "Cache directory must be privately owned (0700), not a symlink",
        ));
    }
    Ok(())
}
fn regular(path: &Path, create: bool) -> Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(create)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = f.metadata()?;
    if !m.is_file()
        || m.uid() != unsafe { libc::geteuid() }
        || m.nlink() != 1
        || m.mode() & 0o077 != 0
    {
        return Err(error(
            "unsafe_download_cache",
            "Cache object must be a private owned regular file",
        ));
    }
    Ok(f)
}
fn sync_dir(path: &Path) -> Result<()> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?
        .sync_all()?;
    Ok(())
}
fn global_lock(root: &Path) -> Result<File> {
    let f = regular(&root.join(".download-cache.lock"), true)?;
    crate::file_lock::exclusive(&f)?;
    Ok(f)
}
fn entry_lock(dir: &Path) -> Result<File> {
    owned_dir(dir, false)?;
    let f = regular(&dir.join(".lock"), true)?;
    crate::file_lock::try_exclusive(&f).map_err(|_| {
        error(
            "download_busy",
            "This pinned download is active in another manager",
        )
    })?;
    Ok(f)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    schema_version: u32,
    manifest: ComponentManifest,
    committed_bytes: u64,
    etag: Option<String>,
}
fn strong_etag(value: &str) -> bool {
    value.len() >= 2
        && value.len() <= 256
        && value.starts_with('"')
        && value.ends_with('"')
        && value[1..value.len() - 1]
            .bytes()
            .all(|b| b == 0x21 || (0x23..=0x7e).contains(&b))
}
fn read_state(dir: &Path, id: &str) -> Result<State> {
    let file = regular(&dir.join("state.json"), false)?;
    let mut bytes = Vec::new();
    file.take(256 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 256 * 1024 {
        return Err(error(
            "download_cache_corrupt",
            "Cached state exceeds metadata limit",
        ));
    }
    let state: State = serde_json::from_slice(&bytes)?;
    let size = state.manifest.artifact.size_bytes.ok_or_else(|| {
        error(
            "download_cache_corrupt",
            "Cached manifest has no pinned size",
        )
    })?;
    if state.schema_version != 1
        || validate(state.manifest.clone())? != state.manifest
        || state.manifest.artifact.url.is_none()
        || identity(&state.manifest)? != id
        || state.committed_bytes > size
        || state.etag.as_deref().is_some_and(|e| !strong_etag(e))
        || (state.committed_bytes > 0 && state.committed_bytes < size && state.etag.is_none())
    {
        return Err(error(
            "download_cache_corrupt",
            "Cached identity or saved range is invalid; discard this cache entry explicitly",
        ));
    }
    Ok(state)
}
fn write_state(dir: &Path, state: &State) -> Result<()> {
    crate::dxvk_integrity::write_json(&dir.join("state.json"), state)
}
fn ids(base: &Path) -> Result<Vec<String>> {
    let mut result = vec![];
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        let id = entry
            .file_name()
            .to_str()
            .filter(|n| valid_id(n))
            .map(str::to_owned)
            .ok_or_else(|| {
                error(
                    "unsafe_download_cache",
                    "Unexpected directory in download cache",
                )
            })?;
        result.push(id);
        if result.len() > CACHE_ENTRIES {
            return Err(error(
                "download_cache_limit",
                "Download cache has too many entries",
            ));
        }
    }
    result.sort();
    Ok(result)
}

struct Cache {
    root: PathBuf,
    base: PathBuf,
    dir: PathBuf,
    state: State,
    _lease: File,
}
impl Cache {
    fn open(root: &Path, manifest: &ComponentManifest) -> Result<Self> {
        let _global = global_lock(root)?;
        let base = root.join(CACHE_DIR);
        owned_dir(&base, true)?;
        sync_dir(root)?;
        let id = identity(manifest)?;
        let dir = base.join(&id);
        let entries = ids(&base)?;
        if !entries.contains(&id) {
            let mut reserved = 0u64;
            for other in &entries {
                let other_dir = base.join(other);
                owned_dir(&other_dir, false)?;
                let state = read_state(&other_dir, other)?;
                reserved = reserved
                    .checked_add(state.manifest.artifact.size_bytes.unwrap())
                    .ok_or_else(|| error("download_cache_limit", "Cache reservation overflow"))?;
            }
            if entries.len() >= CACHE_ENTRIES
                || reserved.saturating_add(manifest.artifact.size_bytes.unwrap()) > CACHE_BYTES
            {
                return Err(error(
                    "download_cache_limit",
                    "Download cache limit reached; discard an unused partial download",
                ));
            }
            DirBuilder::new().mode(0o700).create(&dir)?;
            write_state(
                &dir,
                &State {
                    schema_version: 1,
                    manifest: manifest.clone(),
                    committed_bytes: 0,
                    etag: None,
                },
            )?;
            sync_dir(&base)?;
        }
        let lease = entry_lock(&dir)?;
        let mut state = read_state(&dir, &id)?;
        if state.manifest != *manifest {
            return Err(error(
                "download_cache_corrupt",
                "Cache manifest does not match the requested immutable artifact",
            ));
        }
        // Only uncommitted private response staging is cleaned on restart;
        // never evict a user's validated partial or another cache entry.
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(".response-"))
            {
                owned_dir(&entry.path(), false)?;
                #[cfg(target_os = "linux")]
                crate::snapshot_tree::no_nested_mounts(&entry.path())?;
                fs::remove_dir_all(entry.path())?;
            }
        }
        let f = regular(&dir.join("partial"), true)?;
        let len = f.metadata()?.len();
        if len < state.committed_bytes {
            state.committed_bytes = 0;
            state.etag = None;
            write_state(&dir, &state)?;
        }
        if len != state.committed_bytes {
            f.set_len(state.committed_bytes)?;
            f.sync_all()?;
        }
        Ok(Self {
            root: root.into(),
            base,
            dir,
            state,
            _lease: lease,
        })
    }
    fn partial(&self) -> PathBuf {
        self.dir.join("partial")
    }
    fn total(&self) -> u64 {
        self.state.manifest.artifact.size_bytes.unwrap()
    }
    fn bytes(&self) -> u64 {
        self.state.committed_bytes
    }
    fn replace(&mut self, body: &Path, len: u64, etag: Option<String>) -> Result<()> {
        let file = regular(body, false)?;
        if file.metadata()?.len() != len {
            return Err(error("download_failed", "Response body changed"));
        }
        file.sync_all()?;
        // Reset the committed record before replacing an older representation.
        // A crash here leaves zero committed bytes rather than an old ETag
        // pointing into a different response.
        self.state.committed_bytes = 0;
        self.state.etag = None;
        write_state(&self.dir, &self.state)?;
        fs::rename(body, self.partial())?;
        sync_dir(&self.dir)?;
        self.state.committed_bytes = len;
        self.state.etag = etag;
        write_state(&self.dir, &self.state)
    }
    fn append(&mut self, body: &Path, len: u64) -> Result<()> {
        let mut source = regular(body, false)?;
        if source.metadata()?.len() != len {
            return Err(error("download_failed", "Response body changed"));
        }
        let old = self.bytes();
        let mut file = regular(&self.partial(), false)?;
        if file.metadata()?.len() != old {
            return Err(error(
                "download_cache_corrupt",
                "Committed partial length changed",
            ));
        }
        file.seek(SeekFrom::End(0))?;
        if std::io::copy(&mut source, &mut file)? != len {
            return Err(error(
                "download_failed",
                "Response body changed during copy",
            ));
        }
        file.sync_all()?;
        self.state.committed_bytes = old + len;
        write_state(&self.dir, &self.state)
    }
    fn clear(self) -> Result<()> {
        let _global = global_lock(&self.root)?;
        remove_owned_entry(&self.base, &self.dir)
    }
}
fn remove_owned_entry(base: &Path, dir: &Path) -> Result<()> {
    owned_dir(dir, false)?;
    #[cfg(target_os = "linux")]
    crate::snapshot_tree::no_nested_mounts(dir)?;
    fs::remove_dir_all(dir)?;
    sync_dir(base)
}

pub(super) fn list(root: &Path) -> Result<Vec<DownloadCacheEntry>> {
    let _global = global_lock(root)?;
    let base = root.join(CACHE_DIR);
    if !base.exists() {
        return Ok(vec![]);
    }
    owned_dir(&base, false)?;
    let mut result = vec![];
    for id in ids(&base)? {
        let dir = base.join(&id);
        let active = match entry_lock(&dir) {
            Ok(_) => false,
            Err(e) if e.code == "download_busy" => true,
            Err(e) => {
                result.push(DownloadCacheEntry {
                    id,
                    manifest: None,
                    committed_bytes: 0,
                    active: false,
                    error: Some(e.message),
                });
                continue;
            }
        };
        match read_state(&dir, &id) {
            Ok(state) => result.push(DownloadCacheEntry {
                id,
                manifest: Some(state.manifest),
                committed_bytes: state.committed_bytes,
                active,
                error: None,
            }),
            Err(e) => result.push(DownloadCacheEntry {
                id,
                manifest: None,
                committed_bytes: 0,
                active,
                error: Some(e.message),
            }),
        }
    }
    Ok(result)
}
pub(super) fn discard(root: &Path, id: &str) -> Result<()> {
    if !valid_id(id) {
        return Err(error(
            "invalid_download_cache",
            "Invalid cached artifact ID",
        ));
    }
    let _global = global_lock(root)?;
    let base = root.join(CACHE_DIR);
    owned_dir(&base, false)?;
    let dir = base.join(id);
    let _lease = entry_lock(&dir)?;
    remove_owned_entry(&base, &dir)
}

#[derive(Debug)]
struct Response {
    code: u16,
    length: Option<u64>,
    range: Option<(u64, u64, u64)>,
    etag: Option<String>,
    identity_encoding: bool,
    location: Option<String>,
}
fn parse_range(value: &str) -> Option<(u64, u64, u64)> {
    let (span, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = span.split_once('-')?;
    Some((first.parse().ok()?, last.parse().ok()?, total.parse().ok()?))
}
fn headers(path: &Path) -> Result<Response> {
    let file = regular(path, false)?;
    let mut bytes = vec![];
    file.take(HEADERS_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() > HEADERS_LIMIT as usize {
        return Err(error(
            "download_failed",
            "HTTPS response headers exceeded limit",
        ));
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| error("download_failed", "Invalid HTTPS response headers"))?;
    // curl may write proxy CONNECT and informational blocks before the
    // final response. Only the last complete HTTP header block is usable.
    let block = text
        .split_terminator("\r\n\r\n")
        .filter(|b| b.starts_with("HTTP/"))
        .last()
        .filter(|_| text.ends_with("\r\n\r\n"))
        .ok_or_else(|| error("download_failed", "Incomplete HTTPS response headers"))?;
    let mut lines = block.split("\r\n");
    let code = lines
        .next()
        .and_then(|l| l.split_ascii_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| error("download_failed", "Invalid HTTPS status"))?;
    let mut values = std::collections::HashMap::<String, String>::new();
    for line in lines {
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| error("download_failed", "Invalid HTTPS header"))?;
        let key = name.to_ascii_lowercase();
        if [
            "content-length",
            "content-range",
            "etag",
            "content-encoding",
            "location",
        ]
        .contains(&key.as_str())
            && values.insert(key, value.trim().into()).is_some()
        {
            return Err(error("download_failed", "Duplicate transfer header"));
        }
    }
    Ok(Response {
        code,
        length: values.get("content-length").and_then(|v| v.parse().ok()),
        range: values.get("content-range").and_then(|v| parse_range(v)),
        etag: values.get("etag").filter(|v| strong_etag(v)).cloned(),
        identity_encoding: values
            .get("content-encoding")
            .is_none_or(|v| v.eq_ignore_ascii_case("identity")),
        location: values.remove("location"),
    })
}

struct Outcome {
    response: Option<Response>,
    error: Option<CellarError>,
}
pub(super) trait ArtifactDownloader: Send + Sync {
    fn fetch(
        &self,
        root: &Path,
        manifest: &ComponentManifest,
        destination: &Path,
        task: &SharedTask,
    ) -> Result<()>;
}
#[derive(Default)]
pub(super) struct LinuxCurl {
    // Only unit tests may redirect a validated public-HTTPS manifest to
    // a controlled loopback HTTP fixture. Never compiled into production.
    #[cfg(test)]
    pub(super) loopback: Option<Url>,
}
impl LinuxCurl {
    fn url(&self, value: &str) -> Result<Url> {
        let verified = https(value)?;
        #[cfg(test)]
        if let Some(url) = &self.loopback {
            assert_eq!(url.scheme(), "http");
            assert_eq!(url.host_str(), Some("127.0.0.1"));
            return Ok(url.clone());
        }
        Ok(verified)
    }
    fn allowed_redirect(&self, current: &Url, next: &str) -> Result<Url> {
        let next = current
            .join(next)
            .map_err(|e| error("invalid_url", e.to_string()))?;
        #[cfg(test)]
        if let Some(loopback) = &self.loopback {
            if next.scheme() == "http"
                && next.host_str() == Some("127.0.0.1")
                && next.port() == loopback.port()
            {
                return Ok(next);
            }
            return Err(error(
                "invalid_url",
                "Test redirect escaped its loopback fixture",
            ));
        }
        https(next.as_str())
    }
    fn transfer(
        &self,
        value: &str,
        directory: &Path,
        max: u64,
        offset: u64,
        etag: Option<&str>,
        task: &SharedTask,
    ) -> Result<Outcome> {
        let body = &directory.join("body");
        let header = &directory.join("headers");
        let mut url = self.url(value)?;
        let deadline = Instant::now() + Duration::from_secs(300);
        for _ in 0..=5 {
            task.check()?;
            let remaining = deadline.saturating_duration_since(Instant::now()).as_secs();
            if remaining == 0 {
                return Err(error("download_timeout", "Component download timed out"));
            }
            // New files for each redirect: never append an unvalidated body.
            for path in [body, header] {
                match fs::remove_file(path) {
                    Ok(()) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    Err(e) => return Err(e.into()),
                }
                // curl truncates these private, pre-created regular files
                // rather than opening a pathname with ambient umask.
                regular(path, true)?;
            }
            let protocol = "=https";
            #[cfg(test)]
            let protocol = if self.loopback.is_some() {
                "=http"
            } else {
                protocol
            };
            let mut command = Command::new("curl");
            command
                .args([
                    "--disable",
                    "--silent",
                    "--show-error",
                    "--fail",
                    "--proto",
                    protocol,
                    "--proto-redir",
                    protocol,
                    "--connect-timeout",
                    "20",
                    "--max-time",
                    &remaining.to_string(),
                    "--max-filesize",
                    &max.to_string(),
                    "--header",
                    "Accept-Encoding: identity",
                    "--dump-header",
                ])
                .arg(header)
                .arg("--output")
                .arg(body);
            if offset > 0 {
                let etag = etag.filter(|v| strong_etag(v)).ok_or_else(|| {
                    error(
                        "download_failed",
                        "Range request requires a strong validator",
                    )
                })?;
                command
                    .arg("--header")
                    .arg(format!("Range: bytes={offset}-"))
                    .arg("--header")
                    .arg(format!("If-Range: {etag}"));
            }
            #[cfg(test)]
            if self.loopback.is_some() {
                command.args(["--noproxy", "*"]);
            }
            // Do not leave a curl child writing a private response file
            // after its installing manager/worker is abruptly terminated.
            #[cfg(target_os = "linux")]
            {
                use std::os::unix::process::CommandExt;
                let parent = std::process::id() as libc::pid_t;
                unsafe {
                    command.pre_exec(move || {
                        if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                        if libc::getppid() != parent {
                            return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
                        }
                        Ok(())
                    });
                }
            }
            let mut child = command
                .args(["--url", url.as_str()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| {
                    error(
                        "download_unavailable",
                        format!("Linux curl transfer provider: {e}"),
                    )
                })?;
            let fail = loop {
                let stop = task.check().err().or_else(|| {
                    if Instant::now() >= deadline {
                        Some(error("download_timeout", "Component download timed out"))
                    } else if fs::metadata(header).is_ok_and(|m| m.len() > HEADERS_LIMIT) {
                        Some(error(
                            "download_failed",
                            "Transfer response headers exceeded limit",
                        ))
                    } else if fs::metadata(body).is_ok_and(|m| m.len() > max) {
                        Some(error(
                            "archive_limit",
                            "Downloaded artifact exceeds size limit",
                        ))
                    } else {
                        None
                    }
                });
                if let Some(e) = stop {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Some(e);
                }
                if let Ok(meta) = fs::metadata(body) {
                    task.progress(offset.saturating_add(meta.len()).min(max));
                }
                match child.try_wait() {
                    Ok(Some(status)) => {
                        break if status.success() {
                            None
                        } else {
                            Some(error(
                                if status.code() == Some(63) {
                                    "archive_limit"
                                } else {
                                    "download_failed"
                                },
                                format!("HTTPS transfer failed: {status}"),
                            ))
                        };
                    }
                    Ok(None) => thread::sleep(Duration::from_millis(100)),
                    Err(e) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Some(e.into());
                    }
                }
            };
            let response = headers(header).ok();
            if fail.is_none()
                && response
                    .as_ref()
                    .is_some_and(|r| matches!(r.code, 301 | 302 | 303 | 307 | 308))
            {
                let next = response
                    .as_ref()
                    .and_then(|r| r.location.as_deref())
                    .ok_or_else(|| error("download_failed", "Missing redirect location"))?;
                url = self.allowed_redirect(&url, next)?;
                continue;
            }
            return Ok(Outcome {
                response,
                error: fail,
            });
        }
        Err(error("download_failed", "Too many HTTPS redirects"))
    }
    fn fill(&self, cache: &mut Cache, task: &SharedTask) -> Result<()> {
        let url = cache.state.manifest.artifact.url.clone().unwrap();
        let total = cache.total();
        if cache.bytes() == total {
            task.progress(total);
            return Ok(());
        }
        let mut force_full = false;
        for attempt in 0..2 {
            let offset = if force_full { 0 } else { cache.bytes() };
            let etag = cache.state.etag.clone();
            task.progress(offset);
            let temp = Builder::new().prefix(".response-").tempdir_in(&cache.dir)?;
            let body = temp.path().join("body");
            let Outcome {
                response,
                error: failure,
            } = self.transfer(&url, temp.path(), total, offset, etag.as_deref(), task)?;
            if failure.as_ref().is_some_and(|e| e.code == "cancelled") {
                return Err(failure.unwrap());
            }
            let len = fs::metadata(&body).map_or(0, |m| m.len());
            let response_code = response.as_ref().map(|r| r.code);
            let mut accepted = false;
            if let Some(response) = response.filter(|r| r.identity_encoding) {
                match response.code {
                    200 if len <= total && response.length.is_none_or(|n| n == total) => {
                        // A server ignoring Range starts a new representation,
                        // never concatenation. A partial 200 requires both the
                        // exact pinned length and strong ETag.
                        if len == total
                            || (len > 0
                                && response.length == Some(total)
                                && response.etag.is_some())
                        {
                            cache.replace(&body, len, response.etag)?;
                            accepted = true;
                        }
                    }
                    206 if offset > 0
                        && response.range == Some((offset, total - 1, total))
                        && response.length == Some(total - offset)
                        && response.etag == etag
                        && etag.is_some()
                        && len <= total - offset
                        && len > 0 =>
                    {
                        cache.append(&body, len)?;
                        accepted = true;
                    }
                    _ => (),
                }
            }
            task.progress(cache.bytes());
            if let Some(e) = failure {
                if attempt == 0
                    && offset > 0
                    && e.code == "download_failed"
                    && response_code.is_some_and(|code| matches!(code, 400 | 405 | 412 | 416 | 501))
                {
                    // A server that rejects range requests outright gets one
                    // fresh full transfer; never append an error response.
                    force_full = true;
                    continue;
                }
                // A paused/down connection can retain only checked bytes;
                // an unsupported Range can be retried by a later explicit resume.
                return Err(e);
            }
            if accepted && cache.bytes() == total {
                return Ok(());
            }
            if attempt == 0 && offset > 0 {
                force_full = true;
                continue;
            }
            return Err(error(
                "download_failed",
                "HTTPS response did not match the pinned size or requested range",
            ));
        }
        Err(error(
            "download_failed",
            "HTTPS download could not be resumed",
        ))
    }
}
impl ArtifactDownloader for LinuxCurl {
    fn fetch(
        &self,
        root: &Path,
        manifest: &ComponentManifest,
        destination: &Path,
        task: &SharedTask,
    ) -> Result<()> {
        let url = manifest
            .artifact
            .url
            .as_deref()
            .ok_or_else(|| error("invalid_manifest", "Missing HTTPS artifact URL"))?;
        // Unpinned-size artifacts preserve the old full-transfer semantics;
        // no unsafe partial is retained or promised as resumable.
        let Some(size) = manifest.artifact.size_bytes else {
            let temp = Builder::new()
                .prefix(".response-")
                .tempdir_in(destination.parent().unwrap())?;
            let body = temp.path().join("body");
            let result = self.transfer(url, temp.path(), MAX_ARCHIVE, 0, None, task)?;
            if let Some(e) = result.error {
                return Err(e);
            }
            if !result
                .response
                .is_some_and(|r| r.code == 200 && r.identity_encoding)
            {
                return Err(error(
                    "download_failed",
                    "Expected a full HTTPS artifact response",
                ));
            }
            fs::rename(body, destination)?;
            return Ok(());
        };
        let mut cache = Cache::open(root, manifest)?;
        let result = self.fill(&mut cache, task).and_then(|_| {
            task.phase("verifying");
            task.check()?;
            // Verify the complete cached representation BEFORE copying to
            // extraction staging, with pause/cancel checked between reads.
            let mut file = regular(&cache.partial(), false)?;
            let mut hash = Sha256::new();
            let mut count = 0;
            let mut buffer = [0u8; 64 * 1024];
            loop {
                task.check()?;
                let n = file.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                count += n as u64;
                if count > size {
                    return Err(error(
                        "size_mismatch",
                        "Cached artifact exceeds pinned size",
                    ));
                }
                hash.update(&buffer[..n]);
            }
            if count != size {
                return Err(error(
                    "size_mismatch",
                    "Cached artifact length differs from manifest",
                ));
            }
            if format!("{:x}", hash.finalize()) != manifest.artifact.sha256 {
                return Err(error(
                    "checksum_mismatch",
                    "Cached artifact SHA-256 differs from manifest; retry downloads from scratch",
                ));
            }
            task.check()?;
            // Transfer the verified file atomically within the component
            // store: no duplicate full archive and no partial publication.
            fs::rename(cache.partial(), destination)?;
            Ok(())
        });
        match result {
            Ok(()) => cache.clear(),
            Err(e)
                if matches!(
                    e.code.as_str(),
                    "cancelled" | "checksum_mismatch" | "size_mismatch"
                ) =>
            {
                cache.clear()?;
                Err(e)
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{components::*, protocol::Core};
    use serde_json::{Value, json};
    use std::{
        io::{BufRead, BufReader, Cursor, Write},
        net::{TcpListener, TcpStream},
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        },
    };

    struct Server {
        url: Url,
        seen: Arc<Mutex<Vec<Option<u64>>>>,
        stop: Arc<AtomicBool>,
        worker: Option<thread::JoinHandle<()>>,
    }
    impl Server {
        fn new(bytes: Vec<u8>, ignore_range: bool, break_first: bool) -> Self {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let url = Url::parse(&format!(
                "http://{}/archive",
                listener.local_addr().unwrap()
            ))
            .unwrap();
            let seen = Arc::new(Mutex::new(vec![]));
            let stop = Arc::new(AtomicBool::new(false));
            let (record, quit) = (seen.clone(), stop.clone());
            let worker = thread::spawn(move || {
                while !quit.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((socket, _)) => {
                            serve(socket, &bytes, ignore_range, break_first, &record)
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("{e}"),
                    }
                }
            });
            Self {
                url,
                seen,
                stop,
                worker: Some(worker),
            }
        }
    }
    impl Drop for Server {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            self.worker.take().unwrap().join().unwrap();
        }
    }
    fn serve(
        mut socket: TcpStream,
        bytes: &[u8],
        ignore_range: bool,
        break_first: bool,
        seen: &Mutex<Vec<Option<u64>>>,
    ) {
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(socket.try_clone().unwrap());
        let mut offset = None;
        let mut validator = false;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            if line == "\r\n" {
                break;
            }
            let lower = line.to_ascii_lowercase();
            if let Some(text) = lower.strip_prefix("range: bytes=") {
                offset = text.trim().trim_end_matches('-').parse::<u64>().ok();
            }
            if lower.starts_with("if-range:") {
                validator = line.trim_end().ends_with("\"fixture-v1\"");
            }
        }
        let first = {
            let mut seen = seen.lock().unwrap();
            seen.push(offset);
            seen.len() == 1
        };
        if offset.is_some() {
            assert!(validator, "Resume omitted strong If-Range validator");
        }
        let start = if ignore_range {
            0
        } else {
            offset.unwrap_or(0) as usize
        };
        let len = bytes.len() - start;
        let mut response = if start == 0 {
            format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n")
        } else {
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{}\r\nContent-Length: {len}\r\n",
                bytes.len() - 1,
                bytes.len()
            )
        };
        response.push_str("ETag: \"fixture-v1\"\r\nConnection: close\r\n\r\n");
        if socket.write_all(response.as_bytes()).is_err() {
            return;
        }
        for (i, chunk) in bytes[start..].chunks(4096).enumerate() {
            if first && break_first && i >= 16 {
                return;
            }
            if socket.write_all(chunk).is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
    fn archive() -> Vec<u8> {
        let mut bytes = vec![];
        let mut tar = tar::Builder::new(&mut bytes);
        let data = vec![0x42; 256 * 1024];
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        tar.append_data(&mut header, "fixture/file", Cursor::new(data))
            .unwrap();
        tar.finish().unwrap();
        drop(tar);
        bytes
    }
    fn manifest(bytes: &[u8], id: &str) -> ComponentManifest {
        ComponentManifest {
            schema_version: 1,
            key: ComponentKey {
                id: id.into(),
                version: "1.0".into(),
                os: std::env::consts::OS.into(),
                arch: std::env::consts::ARCH.into(),
                abi: "test".into(),
            },
            name: id.into(),
            kind: ComponentKind::Other,
            provider: "Fixture".into(),
            license: "GPL-3.0-only".into(),
            source_url: Some("https://example.com/source".into()),
            dependencies: vec![],
            conflicts: vec![],
            capabilities: vec![],
            artifact: Artifact {
                source: ArtifactSource::Https,
                url: Some("https://example.com/artifact".into()),
                sha256: format!("{:x}", Sha256::digest(bytes)),
                size_bytes: Some(bytes.len() as u64),
                format: ArchiveFormat::Tar,
            },
        }
    }
    fn core(data: &Path, server: &Server) -> Core {
        use super::super::{ComponentManager, Store};
        let mut services = crate::platform_linux::services(data.into());
        services.components = Box::new(ComponentManager {
            store: Arc::new(Store {
                data: data.into(),
                downloader: Box::new(LinuxCurl {
                    loopback: Some(server.url.clone()),
                }),
            }),
            tasks: Mutex::new(vec![]),
            next: Default::default(),
        });
        Core::new(services)
    }
    fn call(c: &Core, method: &str, params: Value) -> Value {
        serde_json::to_value(
            c.handle(&json!({"api_version":1,"id":1,"method":method,"params":params}).to_string()),
        )
        .unwrap()
    }
    fn ok(c: &Core, method: &str, params: Value) -> Value {
        let v = call(c, method, params);
        assert_eq!(v["status"], "ok", "{v}");
        v["result"].clone()
    }
    fn install(c: &Core, m: &ComponentManifest) -> String {
        ok(
            c,
            "install_pinned_component",
            json!({"key":m.key,"expected_sha256":m.artifact.sha256,"local_archive":null}),
        )["id"]
            .as_str()
            .unwrap()
            .into()
    }
    fn wait(c: &Core, id: &str, predicate: impl Fn(&Value) -> bool) -> Value {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let list = ok(c, "list_install_tasks", Value::Null);
            let t = list
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == id)
                .unwrap();
            if predicate(t) {
                return t.clone();
            }
            assert!(Instant::now() < until, "Task timeout: {t}");
            thread::sleep(Duration::from_millis(20));
        }
    }
    fn terminal(t: &Value) -> bool {
        ["succeeded", "failed", "cancelled", "paused"]
            .iter()
            .any(|v| t["status"] == *v)
    }
    #[test]
    fn cache_permissions_are_private_and_links_rejected() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let dir = root.join(CACHE_DIR);
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            owned_dir(&dir, false).unwrap_err().code,
            "unsafe_download_cache"
        );
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        owned_dir(&dir, false).unwrap();
        let path = dir.join("test");
        fs::write(&path, b"fixture").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            regular(&path, false).unwrap_err().code,
            "unsafe_download_cache"
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        fs::hard_link(&path, dir.join("hardlink")).unwrap();
        assert_eq!(
            regular(&path, false).unwrap_err().code,
            "unsafe_download_cache"
        );
        symlink(&path, dir.join("symlink")).unwrap();
        assert!(regular(&dir.join("symlink"), false).is_err());
    }
    #[test]
    fn real_http_pause_restart_resume_and_cancel() {
        let tmp = tempfile::tempdir().unwrap();
        let bytes = archive();
        let server = Server::new(bytes.clone(), false, false);
        let manifest = manifest(&bytes, "pause-fixture");
        let c = core(tmp.path(), &server);
        ok(&c, "register_component", json!(manifest));
        let task = install(&c, &manifest);
        wait(&c, &task, |t| {
            t["phase"] == "downloading" && t["bytes_processed"].as_u64().unwrap_or(0) > 0
        });
        let active = ok(&c, "list_download_cache", Value::Null);
        assert_eq!(active[0]["active"], true);
        assert_eq!(
            call(&c, "discard_download", json!({"cache_id":active[0]["id"]}))["error"]["code"],
            "download_busy"
        );
        ok(&c, "pause_install", json!({"task_id":task}));
        assert_eq!(wait(&c, &task, terminal)["status"], "paused");
        let cache = ok(&c, "list_download_cache", Value::Null);
        let count = cache[0]["committed_bytes"].as_u64().unwrap();
        assert!(count > 0 && count < (bytes.len() as u64), "{cache}");
        assert_eq!(cache[0]["active"], false);
        drop(c);
        let c = core(tmp.path(), &server);
        assert_eq!(
            ok(&c, "list_download_cache", Value::Null)[0]["committed_bytes"],
            count
        );
        let task = install(&c, &manifest);
        let finished = wait(&c, &task, terminal);
        assert_eq!(finished["status"], "succeeded", "{finished}");
        assert_eq!(server.seen.lock().unwrap().as_slice(), [None, Some(count)]);
        assert_eq!(ok(&c, "list_download_cache", Value::Null), json!([]));
        let mut second = manifest.clone();
        second.key.id = "cancel-fixture".into();
        ok(&c, "register_component", json!(second));
        let task = install(&c, &second);
        wait(&c, &task, |t| {
            t["phase"] == "downloading" && t["bytes_processed"].as_u64().unwrap_or(0) > 0
        });
        ok(&c, "cancel_install", json!({"task_id":task}));
        assert_eq!(wait(&c, &task, terminal)["status"], "cancelled");
        assert_eq!(ok(&c, "list_download_cache", Value::Null), json!([]));
    }
    #[test]
    fn real_http_interruption_resume_ignoring_range_and_corruption() {
        let tmp = tempfile::tempdir().unwrap();
        let bytes = archive();
        let server = Server::new(bytes.clone(), true, true);
        let manifest = manifest(&bytes, "range-fixture");
        let c = core(tmp.path(), &server);
        ok(&c, "register_component", json!(manifest));
        let task = install(&c, &manifest);
        assert_eq!(wait(&c, &task, terminal)["status"], "failed");
        let cache = ok(&c, "list_download_cache", Value::Null);
        let count = cache[0]["committed_bytes"].as_u64().unwrap();
        assert!(count > 0);
        let bad = call(
            &c,
            "install_pinned_component",
            json!({"key":manifest.key,"expected_sha256":"0".repeat(64),"local_archive":null}),
        );
        assert_eq!(bad["error"]["code"], "artifact_changed");
        let task = install(&c, &manifest);
        let finished = wait(&c, &task, terminal);
        assert_eq!(finished["status"], "succeeded", "{finished}");
        assert_eq!(server.seen.lock().unwrap().as_slice(), [None, Some(count)]);
        let server2 = Server::new(bytes.clone(), false, true);
        let mut other = manifest.clone();
        other.key.id = "corrupt-fixture".into();
        drop(c);
        let c = core(tmp.path(), &server2);
        ok(&c, "register_component", json!(other));
        let task = install(&c, &other);
        assert_eq!(wait(&c, &task, terminal)["status"], "failed");
        let entries = ok(&c, "list_download_cache", Value::Null);
        let cache_id = entries[0]["id"].as_str().unwrap();
        let path = tmp
            .path()
            .join("components/download-cache")
            .join(cache_id)
            .join("partial");
        let mut f = OpenOptions::new().write(true).open(&path).unwrap();
        f.write_all(&[0]).unwrap();
        f.sync_all().unwrap();
        drop(f);
        let task = install(&c, &other);
        let failed = wait(&c, &task, terminal);
        assert_eq!(failed["error"]["code"], "checksum_mismatch", "{failed}");
        assert_eq!(ok(&c, "list_download_cache", Value::Null), json!([]));
        assert!(
            !tmp.path()
                .join("components/store/corrupt-fixture/1.0")
                .exists()
        );
        let task = install(&c, &other);
        assert_eq!(wait(&c, &task, terminal)["status"], "succeeded");
        assert_eq!(server2.seen.lock().unwrap().last().copied(), Some(None));
    }
}
