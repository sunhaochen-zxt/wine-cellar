// SPDX-License-Identifier: GPL-3.0-only
//! Inspect and explicitly resolve stale prefix markers. Recovery never
//! signals a Wine process, adopts a server, or trusts an executable path
//! from disk. The selected runtime provider must resolve the same server.
use crate::domain::*;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

fn err(message: impl Into<String>) -> CellarError {
    CellarError::new("recovery_required", message)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ServerIdentity {
    path: PathBuf,
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
}
impl ServerIdentity {
    pub fn of(server: &Path) -> Result<Self> {
        let path = server.canonicalize()?;
        let stat = path.metadata()?;
        if !stat.is_file() {
            return Err(err("Selected wineserver is not a regular file"));
        }
        Ok(Self {
            path,
            device: stat.dev(),
            inode: stat.ino(),
            size: stat.len(),
            modified: (stat.mtime(), stat.mtime_nsec()),
        })
    }
    pub fn matches(&self, server: &Path) -> Result<bool> {
        Ok(self == &Self::of(server)?)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    version: u32,
    runtime_id: String,
    server: ServerIdentity,
}
#[derive(PartialEq, Eq)]
enum MarkerState {
    Missing,
    Legacy,
    Known(Marker),
}
fn read(path: &Path) -> Result<MarkerState> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(MarkerState::Missing),
        Err(e) => return Err(err(format!("Cannot safely read recovery marker: {e}"))),
    };
    let stat = file.metadata()?;
    if !stat.is_file() || stat.uid() != unsafe { libc::geteuid() } || stat.len() > 16 * 1024 {
        return Err(err("Recovery marker is not a bounded, owned regular file"));
    }
    let mut bytes = Vec::new();
    file.take(16 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() {
        return Ok(MarkerState::Legacy); // older versions used an empty file
    }
    let marker: Marker = serde_json::from_slice(&bytes)
        .map_err(|_| err("Recovery marker is malformed; runtime cannot be verified"))?;
    if marker.version != 1 || marker.runtime_id.is_empty() || marker.runtime_id.len() > 256 {
        return Err(err("Unsupported or malformed session marker"));
    }
    Ok(MarkerState::Known(marker))
}
pub(crate) fn write_marker(path: &Path, runtime_id: &str, server: &Path) -> Result<()> {
    if let MarkerState::Known(old) = read(path)?
        && (old.runtime_id != runtime_id || !old.server.matches(server)?)
    {
        return Err(err(
            "Interrupted prefix belongs to a different server identity; recover it using its recorded runtime",
        ));
    }
    let marker = Marker {
        version: 1,
        runtime_id: runtime_id.into(),
        server: ServerIdentity::of(server)?,
    };
    crate::dxvk_integrity::write_json(path, &marker)
}
fn marker_path(prefix: &Path) -> Result<PathBuf> {
    Ok(prefix
        .parent()
        .ok_or_else(|| err("Prefix has no parent"))?
        .join(".session-active"))
}
fn diagnostics(
    status: PrefixStatus,
    recorded_runtime_id: Option<String>,
    can_verify_recovery: bool,
    detail: impl Into<String>,
) -> PrefixDiagnostics {
    PrefixDiagnostics {
        status,
        recorded_runtime_id,
        can_verify_recovery,
        detail: detail.into(),
    }
}
pub(crate) fn inspect(prefix: &Path) -> Result<PrefixDiagnostics> {
    let _lease = match crate::prefix_lock::acquire(prefix) {
        Ok(lease) => lease,
        Err(e) if e.code == "environment_busy" => {
            return Ok(diagnostics(
                PrefixStatus::Leased,
                None,
                false,
                "A manager or maintenance operation holds this prefix lease. This is not proof of a Wine process.",
            ));
        }
        Err(e) => return Ok(diagnostics(PrefixStatus::Unknown, None, false, e.message)),
    };
    let path = marker_path(prefix)?;
    Ok(match read(&path) {
        Ok(MarkerState::Missing) => diagnostics(
            PrefixStatus::Untracked,
            None,
            false,
            "No manager lease or interrupted-session marker. External Wine activity is not ruled out; normal launch still checks the server.",
        ),
        Ok(MarkerState::Legacy) => diagnostics(
            PrefixStatus::RecoveryRequired,
            None,
            false,
            "An older interrupted-session marker has no runtime identity. Close any Wine apps in this environment, then reopen using the original runtime; the normal launch preflight checks the server. No processes are adopted.",
        ),
        Ok(MarkerState::Known(marker)) => diagnostics(
            PrefixStatus::RecoveryRequired,
            Some(marker.runtime_id),
            true,
            "The manager lease is free but a session marker remains. Close any Wine applications in this environment, then verify recovery. Verification only checks the recorded server and clears the marker if it is idle; it does not stop Wine.",
        ),
        Err(e) => diagnostics(PrefixStatus::Unknown, None, false, e.message),
    })
}
pub(crate) fn recover(
    prefix: &Path,
    verify: impl FnOnce(&str, &ServerIdentity) -> Result<()>,
) -> Result<PrefixDiagnostics> {
    let _lease = crate::prefix_lock::acquire(prefix)?;
    let path = marker_path(prefix)?;
    let MarkerState::Known(marker) = read(&path)? else {
        return Err(err(
            "No verified interrupted-session marker. Use prefix diagnostics and reopen with the original runtime if appropriate.",
        ));
    };
    // A managed prefix binding must still match the recorded ID. Never
    // guess which managed version owns an interrupted prefix.
    let binding = crate::runner_binding::read(prefix.parent().unwrap())?;
    if binding.as_deref().is_some_and(|id| id != marker.runtime_id)
        || (marker.runtime_id.starts_with("managed-")
            && binding.as_deref() != Some(&marker.runtime_id))
    {
        return Err(err(
            "Recorded runtime and current prefix binding do not match",
        ));
    }
    verify(&marker.runtime_id, &marker.server)?;
    if read(&path)? != MarkerState::Known(marker) {
        return Err(err("Recovery marker changed while checking the server"));
    }
    fs::remove_file(&path)?;
    File::open(path.parent().unwrap())?.sync_all()?;
    Ok(diagnostics(
        PrefixStatus::Untracked,
        None,
        false,
        "The recorded Wine server completed its idle check; the stale session marker was cleared. No Wine processes were terminated. Graphics transaction recovery, if any, remains separate.",
    ))
}
