// SPDX-License-Identifier: GPL-3.0-only
//! Private bounded session journal. Ownership is a kernel file lock, never a
//! guessed PID. It preserves diagnostics, not responsibility for Wine handles.
use crate::domain::*;
use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX_RECORDS: usize = 32;
pub const MAX_LOG_ENTRIES: usize = 256;
const MAX_JOURNAL_BYTES: u64 = 8 * 1024 * 1024;
const MAX_RECORD_BYTES: u64 = 256 * 1024;

fn error(message: impl Into<String>) -> CellarError {
    CellarError::new("history_unavailable", message)
}
fn uid() -> u32 {
    unsafe { libc::geteuid() }
}
fn private_dir(path: &Path, create: bool) -> Result<()> {
    if create {
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir()
        || meta.file_type().is_symlink()
        || meta.uid() != uid()
        || meta.mode() & 0o077 != 0
    {
        return Err(error("Session history directory is not private and owned"));
    }
    Ok(())
}
fn owned_file(path: &Path, write: bool, create: bool, append: bool) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(write)
        .append(append)
        .create(create)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != uid() || meta.mode() & 0o077 != 0 {
        return Err(error("Unsafe session history file"));
    }
    Ok(file)
}
pub fn new_id(next: u64) -> String {
    // Timestamp plus process-local counter; creation additionally uses
    // create-directory exclusivity even across independent managers.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("session-{nanos:039}-{}-{next}", std::process::id())
}
fn valid_id(id: &str) -> bool {
    id.len() <= 96
        && id.strip_prefix("session-").is_some_and(|s| {
            let parts: Vec<_> = s.split('-').collect();
            parts.len() == 3
                && parts[0].len() == 39
                && parts
                    .iter()
                    .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
        })
}
fn atomic(path: &Path, write: impl FnOnce(&mut File) -> Result<()>, sync: bool) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| error("Missing journal directory"))?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".journal-")
        .tempfile_in(parent)?;
    write(tmp.as_file_mut())?;
    if sync {
        tmp.as_file().sync_all()?;
    }
    tmp.persist(path).map_err(|e| error(e.to_string()))?;
    if sync {
        File::open(parent)?.sync_all()?;
    }
    Ok(())
}
fn record(path: &Path) -> Result<Session> {
    let mut bytes = Vec::new();
    owned_file(path, false, false, false)?
        .take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(error("Session metadata too large"));
    }
    let mut session: Session = serde_json::from_slice(&bytes)?;
    // Never present stale Linux PID metrics as a live resource.
    session.processes.clear();
    if !session.state.terminal() {
        session.state = SessionState::Interrupted;
        session.exit_code = None;
        session.error = Some(CellarError::new(
            "supervisor_interrupted",
            "The previous manager ended before recording an exit. Wine may still be running; no processes were adopted.",
        ));
    }
    Ok(session)
}
pub fn logs_view(entries: &VecDeque<LogEntry>, next: u64, after: u64) -> SessionLogs {
    SessionLogs {
        entries: entries
            .iter()
            .filter(|e| e.sequence > after)
            .cloned()
            .collect(),
        dropped_before: entries
            .front()
            .map_or(next.saturating_sub(1), |e| e.sequence.saturating_sub(1)),
    }
}

pub struct History {
    dir: PathBuf,
}
impl History {
    pub fn new(root: PathBuf) -> Self {
        Self {
            dir: root.join(".session-history"),
        }
    }
    fn gate(&self) -> Result<File> {
        let root = self.dir.parent().unwrap();
        fs::create_dir_all(root)?;
        private_dir(&self.dir, true)?;
        let file = owned_file(&self.dir.join("index.lock"), true, true, false)?;
        file.lock()?;
        Ok(file)
    }
    fn dirs(&self) -> Result<Vec<PathBuf>> {
        let mut dirs = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            if entry.file_name().to_str().is_some_and(valid_id)
                && private_dir(&entry.path(), false).is_ok()
            {
                dirs.push(entry.path());
            }
        }
        dirs.sort();
        Ok(dirs)
    }
    pub fn create(&self, session: &Session) -> Result<Journal> {
        let _gate = self.gate()?;
        let mut dirs = self.dirs()?;
        // Only prune our owned, unlocked records; never delete another
        // manager's active journal (nor follow symlinks in record dirs).
        let mut count = dirs.len();
        for dir in dirs.drain(..) {
            if count < MAX_RECORDS {
                break;
            }
            let Ok(owner) = owned_file(&dir.join("owner.lock"), true, true, false) else {
                continue;
            };
            if owner.try_lock().is_ok() {
                fs::remove_dir_all(&dir)?;
                count -= 1;
            }
        }
        if count >= MAX_RECORDS {
            return Err(error("All retained history records are in use"));
        }
        if !valid_id(&session.id) {
            return Err(error("Invalid durable session ID"));
        }
        let dir = self.dir.join(&session.id);
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let owner = owned_file(&dir.join("owner.lock"), true, true, false)?;
        owner
            .try_lock()
            .map_err(|_| error("Session history already owned"))?;
        let journal = Journal { dir, _owner: owner };
        journal.save_session(session)?;
        Ok(journal)
    }
    pub fn list(&self) -> Result<Vec<Session>> {
        let _gate = self.gate()?;
        let mut items = Vec::new();
        for dir in self.dirs()?.into_iter().rev().take(MAX_RECORDS) {
            let Ok(owner) = owned_file(&dir.join("owner.lock"), true, false, false) else {
                continue;
            };
            if owner.try_lock().is_err() {
                continue;
            }
            // Locked live records are provided by the current in-memory
            // supervisor, or intentionally hidden if owned elsewhere.
            if let Ok(session) = record(&dir.join("session.json"))
                && dir.file_name().and_then(|n| n.to_str()) == Some(session.id.as_str())
            {
                items.push(session);
            }
        }
        items.reverse();
        Ok(items)
    }
    pub fn logs(&self, id: &str, after: u64) -> Result<SessionLogs> {
        if !valid_id(id) {
            return Err(CellarError::new("session_not_found", "Unknown session"));
        }
        let _gate = self.gate()?;
        let dir = self.dir.join(id);
        private_dir(&dir, false)?;
        let owner = owned_file(&dir.join("owner.lock"), true, false, false)?;
        owner.try_lock().map_err(|_| {
            CellarError::new("session_not_live", "Another manager owns this session")
        })?;
        let session = record(&dir.join("session.json"))?;
        if session.id != id {
            return Err(error("Mismatched session journal identity"));
        }
        let mut entries = VecDeque::new();
        match owned_file(&dir.join("logs.jsonl"), false, false, false) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_JOURNAL_BYTES + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_JOURNAL_BYTES {
                    return Err(error("Session log exceeds journal bound"));
                }
                for line in bytes.split_inclusive(|&b| b == b'\n') {
                    if line.last() != Some(&b'\n') {
                        continue;
                    } // interrupted write
                    if let Ok(entry) = serde_json::from_slice::<LogEntry>(line)
                        && entries
                            .back()
                            .is_none_or(|last: &LogEntry| last.sequence < entry.sequence)
                    {
                        entries.push_back(entry);
                        if entries.len() > MAX_LOG_ENTRIES {
                            entries.pop_front();
                        }
                    }
                }
            }
            Err(e) if e.code == "io_error" && !dir.join("logs.jsonl").exists() => (),
            Err(e) => return Err(e),
        }
        let next = entries.back().map_or(1, |e| e.sequence.saturating_add(1));
        Ok(logs_view(&entries, next, after))
    }
}
pub struct Journal {
    dir: PathBuf,
    _owner: File,
}
impl Journal {
    pub fn save_session(&self, session: &Session) -> Result<()> {
        let mut session = session.clone();
        session.processes.clear();
        atomic(
            &self.dir.join("session.json"),
            |file| {
                serde_json::to_writer(&mut *file, &session)?;
                file.write_all(b"\n")?;
                Ok(())
            },
            true,
        )
    }
    pub fn append(&self, entry: &LogEntry, retained: &VecDeque<LogEntry>) -> Result<()> {
        let path = self.dir.join("logs.jsonl");
        let mut file = owned_file(&path, true, true, true)?;
        let mut bytes = serde_json::to_vec(entry)?;
        bytes.push(b'\n');
        // Compact every 64 entries after the ring fills; durable history
        // returns only the last 256 even between compactions.
        if (retained.len() == MAX_LOG_ENTRIES && entry.sequence.is_multiple_of(64))
            || file
                .metadata()?
                .len()
                .saturating_add(bytes.len() as u64 + 1)
                > MAX_JOURNAL_BYTES
        {
            return atomic(
                &path,
                |out| {
                    for log in retained {
                        serde_json::to_writer(&mut *out, log)?;
                        out.write_all(b"\n")?;
                    }
                    Ok(())
                },
                true,
            );
        }
        file.write_all(&bytes)?;
        // Process-crash diagnostics are written directly to the kernel;
        // periodically sync without an fsync for every high-rate log chunk.
        if entry.sequence.is_multiple_of(32) {
            file.sync_data()?;
        }
        Ok(())
    }
    pub fn finish(&self, session: &Session) -> Result<()> {
        if let Ok(file) = owned_file(&self.dir.join("logs.jsonl"), true, false, false) {
            file.sync_data()?;
        }
        self.save_session(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session(id: String) -> Session {
        Session {
            id,
            environment_id: "env-fixture".into(),
            runtime_id: "system-wine".into(),
            executable: "fixture.exe".into(),
            state: SessionState::Exited,
            processes: vec![],
            exit_code: Some(0),
            error: None,
        }
    }
    #[test]
    fn history_prunes_only_unlocked_records_and_bounds_logs() {
        let tmp = tempfile::tempdir().unwrap();
        let history = History::new(tmp.path().to_path_buf());
        let active = session(new_id(0));
        let owned = history.create(&active).unwrap();
        let mut latest = active.id.clone();
        for index in 1..=36 {
            let sample = session(new_id(index));
            latest = sample.id.clone();
            drop(history.create(&sample).unwrap());
        }
        assert_eq!(history.dirs().unwrap().len(), MAX_RECORDS);
        assert_eq!(history.list().unwrap().len(), MAX_RECORDS - 1);
        assert!(history.dir.join(&active.id).is_dir());
        drop(owned);

        let session = session(new_id(37));
        assert_ne!(session.id, latest);
        let journal = history.create(&session).unwrap();
        let mut ring = VecDeque::new();
        for sequence in 1..=400 {
            let entry = LogEntry {
                sequence,
                source: "wine".into(),
                stream: "stdout".into(),
                text: "x".repeat(4096),
            };
            ring.push_back(entry.clone());
            if ring.len() > MAX_LOG_ENTRIES {
                ring.pop_front();
            }
            journal.append(&entry, &ring).unwrap();
        }
        drop(journal);
        let logs = history.logs(&session.id, 0).unwrap();
        assert_eq!(logs.entries.len(), MAX_LOG_ENTRIES);
        assert_eq!(logs.dropped_before, 144);
        assert_eq!(logs.entries.last().unwrap().sequence, 400);
        assert_eq!(history.logs(&session.id, 399).unwrap().entries.len(), 1);
    }
}
