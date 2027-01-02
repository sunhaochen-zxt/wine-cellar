// SPDX-License-Identifier: GPL-3.0-only
//! Prefix-scoped Wine supervision. Only tracked child process groups and the
//! selected cellar prefix are controlled; no global process-name/PID matching.
use crate::{
    contracts::ProcessService,
    domain::*,
    launch::{CommandSpec, SessionPlan},
    session_history::{History, Journal, MAX_LOG_ENTRIES, MAX_RECORDS, logs_view, new_id},
};
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::Read,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAX_ACTIVE: usize = 8;
const POLL: Duration = Duration::from_millis(50);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);

struct Shared {
    session: Mutex<Session>,
    logs: Mutex<LogBuffer>,
    group: Arc<PrefixGroup>,
    probe: Option<CommandSpec>,
    journal: Option<Journal>,
    journal_warned: std::sync::atomic::AtomicBool,
}
struct LogBuffer {
    next: u64,
    entries: VecDeque<LogEntry>,
}
impl Shared {
    fn snapshot(&self) -> Session {
        let mut snapshot = self.session.lock().unwrap().clone();
        if !snapshot.state.terminal() && self.group.stop.load(Ordering::Acquire) != 0 {
            snapshot.state = SessionState::Stopping;
        }
        for process in &mut snapshot.processes {
            if let Some((start, cpu, rss)) = proc_metrics(process.pid)
                && process.start_ticks == Some(start)
            {
                process.cpu_millis = Some(cpu);
                process.rss_bytes = Some(rss);
            }
        }
        snapshot
    }
    fn log(&self, source: &str, stream: &str, mut text: String) {
        // Capture chunks are 4096 bytes before UTF-8 conversion; also bound
        // internally generated messages so journal compaction has a fixed ceiling.
        if text.len() > 12 * 1024 {
            let mut end = 12 * 1024;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
        }
        let mut logs = self.logs.lock().unwrap();
        let mut entry = LogEntry {
            sequence: logs.next,
            source: source.into(),
            stream: stream.into(),
            text,
        };
        if serde_json::to_vec(&entry).is_ok_and(|bytes| bytes.len() > 30 * 1024) {
            let mut end = entry.text.len().min(4096);
            while !entry.text.is_char_boundary(end) {
                end -= 1;
            }
            entry.text.truncate(end);
            entry.text.push_str(" [oversized diagnostic truncated]");
        }
        logs.next += 1;
        logs.entries.push_back(entry.clone());
        if logs.entries.len() > MAX_LOG_ENTRIES {
            logs.entries.pop_front();
        }
        if let Some(journal) = &self.journal
            && let Err(error) = journal.append(&entry, &logs.entries)
            && !self.journal_warned.swap(true, Ordering::AcqRel)
        {
            let sequence = logs.next;
            logs.next += 1;
            logs.entries.push_back(LogEntry {
                sequence,
                source: "history".into(),
                stream: "core".into(),
                text: format!(
                    "Persistent log write failed; live logs remain available: {}",
                    error.message
                ),
            });
            if logs.entries.len() > MAX_LOG_ENTRIES {
                logs.entries.pop_front();
            }
        }
    }
    fn persist(&self, session: &Session, finish: bool) {
        if let Some(journal) = &self.journal {
            let result = if finish {
                journal.finish(session)
            } else {
                journal.save_session(session)
            };
            if let Err(error) = result
                && !self.journal_warned.swap(true, Ordering::AcqRel)
            {
                self.log(
                    "history",
                    "core",
                    format!("Persistent session record write failed: {}", error.message),
                );
            }
        }
    }
    fn phase(&self, state: SessionState) {
        let mut session = self.session.lock().unwrap();
        session.state = if self.group.stop.load(Ordering::Acquire) > 0 {
            SessionState::Stopping
        } else {
            state
        };
        self.persist(&session, false);
    }
    fn terminal(&self, outcome: Result<Option<i32>>) {
        let mut session = self.session.lock().unwrap();
        session.processes.clear();
        match outcome {
            Ok(code) => {
                session.exit_code = code;
                session.state = SessionState::Exited;
            }
            Err(error) => {
                session.error = Some(error);
                session.state = SessionState::Failed;
            }
        }
        self.persist(&session, true);
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupPhase {
    Preparing,
    Ready,
    Closing,
    Closed,
}
struct GroupState {
    phase: GroupPhase,
    members: usize,
    failure: Option<CellarError>,
}
struct PrefixGroup {
    state: Mutex<GroupState>,
    changed: Condvar,
    stop: AtomicU8,
    operation: Mutex<()>,
    runtime: String,
    exclusive: bool,
    dxvk: Option<crate::components::LockedGraphics>,
    vkd3d: Option<crate::components::LockedGraphics>,
    nvapi: Option<crate::components::LockedGraphics>,
    sync: [Option<String>; 4],
    display_scope: crate::launch::DisplayScope,
    server: PathBuf,
    worker: Mutex<Option<JoinHandle<()>>>,
}
impl PrefixGroup {
    fn sync_keys(plan: &SessionPlan) -> [Option<String>; 4] {
        [
            "WINEESYNC",
            "WINEFSYNC",
            "WINENTSYNC",
            "WINE_DISABLE_FAST_SYNC",
        ]
        .map(|key| plan.wait.environment.get(key).cloned())
    }
    fn new(request: &LaunchRequest, plan: &SessionPlan) -> Self {
        Self {
            state: Mutex::new(GroupState {
                phase: GroupPhase::Preparing,
                members: 1,
                failure: None,
            }),
            changed: Condvar::new(),
            stop: AtomicU8::new(0),
            operation: Mutex::new(()),
            runtime: request.runtime_id.clone(),
            exclusive: plan.exclusive
                || request.executable == crate::native_tools::VERSION_TOOL_LABEL,
            dxvk: plan.dxvk.as_ref().map(|b| b.locked.clone()),
            vkd3d: plan.vkd3d.as_ref().map(|b| b.locked.clone()),
            nvapi: plan.nvapi.as_ref().map(|b| b.locked.clone()),
            sync: Self::sync_keys(plan),
            display_scope: plan.display_scope,
            server: plan.wait.program.clone(),
            worker: Mutex::new(None),
        }
    }
    fn join(&self, request: &LaunchRequest, plan: &SessionPlan) -> Result<()> {
        if self.exclusive
            || plan.exclusive
            || request.executable == crate::native_tools::VERSION_TOOL_LABEL
        {
            return Err(CellarError::new(
                "environment_busy",
                "This operation requires an exclusive stopped Wine prefix",
            ));
        }
        let mut state = self.state.lock().unwrap();
        if !matches!(state.phase, GroupPhase::Preparing | GroupPhase::Ready)
            || self.stop.load(Ordering::Acquire) != 0
        {
            return Err(CellarError::new(
                "environment_busy",
                "This environment is stopping; retry after it exits",
            ));
        }
        // Wine's background services may retain the display environment of
        // the first launcher. Do not attach a new client to a conflicting
        // server or to another instance's nested Gamescope display.
        if self.display_scope != plan.display_scope
            || self.display_scope == crate::launch::DisplayScope::NestedX11
        {
            return Err(CellarError::new(
                "display_in_use",
                "Stop this Bottle before changing its display backend or opening another isolated Gamescope session",
            ));
        }
        if self.runtime != request.runtime_id
            || self.server != plan.wait.program
            || self.dxvk != plan.dxvk.as_ref().map(|b| b.locked.clone())
            || self.vkd3d != plan.vkd3d.as_ref().map(|b| b.locked.clone())
            || self.nvapi != plan.nvapi.as_ref().map(|b| b.locked.clone())
            || self.sync != Self::sync_keys(plan)
        {
            return Err(CellarError::new(
                "environment_busy",
                "Stop this environment before changing shared runtime, graphics or synchronization settings",
            ));
        }
        state.members += 1;
        self.changed.notify_all();
        Ok(())
    }
    fn ready(&self) -> Result<bool> {
        let mut state = self.state.lock().unwrap();
        while state.phase == GroupPhase::Preparing {
            state = self.changed.wait(state).unwrap();
        }
        if let Some(error) = &state.failure {
            return Err(error.clone());
        }
        Ok(state.phase == GroupPhase::Ready && self.stop.load(Ordering::Acquire) == 0)
    }
    // When the last launcher exits, retain its record and the prefix lock
    // until the wineserver is quiet, or another launch joins the group.
    fn leave(&self) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        state.members -= 1;
        self.changed.notify_all();
        while state.members == 0 && state.phase != GroupPhase::Closed {
            state = self.changed.wait(state).unwrap();
        }
        match &state.failure {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
    fn undo_join(&self) {
        let mut state = self.state.lock().unwrap();
        state.members -= 1;
        self.changed.notify_all();
    }
    fn closed(&self) -> bool {
        self.state.lock().unwrap().phase == GroupPhase::Closed
    }
}
struct Entry {
    shared: Arc<Shared>,
    worker: JoinHandle<()>,
}
pub struct LinuxProcesses {
    entries: Mutex<Vec<Entry>>,
    next: AtomicU64,
    groups: Mutex<HashMap<PathBuf, Arc<PrefixGroup>>>,
    history: History,
}
impl LinuxProcesses {
    pub fn new(root: PathBuf) -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
            next: AtomicU64::new(0),
            groups: Mutex::new(HashMap::new()),
            history: History::new(root),
        }
    }
    fn find(&self, id: &str) -> Result<Arc<Shared>> {
        let entries = self.entries.lock().unwrap();
        entries
            .iter()
            .find(|entry| entry.shared.snapshot().id == id)
            .map(|entry| entry.shared.clone())
            .ok_or_else(|| CellarError::new("session_not_found", "Unknown session"))
    }
}
impl ProcessService for LinuxProcesses {
    fn capability(&self) -> Capability {
        Capability::new(
            Feature::ProcessManagement,
            true,
            "Independent launch sessions share one prefix-scoped Wine supervisor; optional Windows probe lists and terminates identity-checked Windows processes",
        )
    }
    fn diagnostics_capability(&self) -> Capability {
        Capability::new(
            Feature::SessionDiagnostics,
            true,
            "Bounded durable session logs and explicit inactive-prefix verification",
        )
    }
    fn start(&self, request: LaunchRequest, plan: SessionPlan) -> Result<Session> {
        let mut entries = self.entries.lock().unwrap();
        if entries
            .iter()
            .filter(|e| !e.shared.snapshot().state.terminal())
            .count()
            >= MAX_ACTIVE
        {
            return Err(CellarError::new(
                "session_limit",
                "Too many active sessions",
            ));
        }
        while entries.len() >= MAX_RECORDS {
            if let Some(index) = entries.iter().position(|e| e.worker.is_finished()) {
                let _ = entries.remove(index).worker.join();
            } else {
                return Err(CellarError::new(
                    "session_limit",
                    "Too many retained sessions",
                ));
            }
        }
        let mut groups = self.groups.lock().unwrap();
        groups.retain(|_, group| !group.closed());
        let (group, first_lock) = if let Some(group) = groups.get(&plan.prefix) {
            group.join(&request, &plan)?;
            (group.clone(), None)
        } else {
            let lock = crate::prefix_lock::acquire(&plan.prefix)?;
            crate::runner_binding::bind(&plan.prefix, &request.runtime_id)?;
            let group = Arc::new(PrefixGroup::new(&request, &plan));
            groups.insert(plan.prefix.clone(), group.clone());
            (group, Some(lock))
        };
        let id = new_id(self.next.fetch_add(1, Ordering::Relaxed));
        let session = Session {
            id,
            environment_id: request.environment_id,
            runtime_id: request.runtime_id,
            executable: request.executable,
            state: SessionState::Preparing,
            processes: vec![],
            exit_code: None,
            error: None,
        };
        let (journal, journal_error) = match self.history.create(&session) {
            Ok(journal) => (Some(journal), None),
            Err(error) => (None, Some(error)),
        };
        let shared = Arc::new(Shared {
            session: Mutex::new(session.clone()),
            logs: Mutex::new(LogBuffer {
                next: 1,
                entries: VecDeque::new(),
            }),
            group: group.clone(),
            probe: plan.windows_probe.clone(),
            journal,
            journal_warned: std::sync::atomic::AtomicBool::new(false),
        });
        if let Some(error) = journal_error {
            shared.log(
                "history",
                "core",
                format!(
                    "Persistent diagnostics unavailable; live logs remain available: {}",
                    error.message
                ),
            );
        }
        if let Some(lock) = first_lock {
            let coordinator = shared.clone();
            let group_plan = plan.clone();
            let worker = match thread::Builder::new()
                .name("wine-prefix".into())
                .spawn(move || {
                    coordinate_prefix(coordinator, &group_plan, lock);
                }) {
                Ok(worker) => worker,
                Err(error) => {
                    groups.remove(&plan.prefix);
                    shared.terminal(Err(CellarError::new("spawn_failed", error.to_string())));
                    return Err(error.into());
                }
            };
            *group.worker.lock().unwrap() = Some(worker);
        }
        let handle = shared.clone();
        let worker = match thread::Builder::new()
            .name("wine-session".into())
            .spawn(move || {
                let result = run_launch(handle.clone(), &plan);
                let group_result = handle.group.leave();
                handle.terminal(match (result, group_result) {
                    (Err(error), _) | (_, Err(error)) => Err(error),
                    (Ok(code), Ok(())) => Ok(code),
                });
            }) {
            Ok(worker) => worker,
            Err(error) => {
                group.undo_join();
                shared.terminal(Err(CellarError::new("spawn_failed", error.to_string())));
                return Err(error.into());
            }
        };
        entries.push(Entry { shared, worker });
        Ok(session)
    }
    fn has_active(&self) -> bool {
        let group_active = self.groups.lock().unwrap().values().any(|g| !g.closed());
        group_active
            || self
                .entries
                .lock()
                .unwrap()
                .iter()
                .any(|e| !e.shared.session.lock().unwrap().state.terminal())
    }
    fn list(&self) -> Result<Vec<Session>> {
        let mut live: Vec<_> = self
            .entries
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.shared.snapshot())
            .collect();
        // A storage failure must not prevent inspecting or controlling active sessions.
        let mut historical = self.history.list().unwrap_or_default();
        historical.retain(|old| !live.iter().any(|current| current.id == old.id));
        let excess = historical
            .len()
            .saturating_add(live.len())
            .saturating_sub(MAX_RECORDS);
        historical.drain(..excess.min(historical.len()));
        historical.append(&mut live);
        Ok(historical)
    }
    fn logs(&self, id: &str, after: u64) -> Result<SessionLogs> {
        if let Ok(shared) = self.find(id) {
            let logs = shared.logs.lock().unwrap();
            return Ok(logs_view(&logs.entries, logs.next, after));
        }
        self.history.logs(id, after)
    }
    fn windows_processes(&self, id: &str) -> Result<Vec<WindowsProcess>> {
        let shared = self.find(id)?;
        let _operation =
            shared.group.operation.try_lock().map_err(|_| {
                CellarError::new("probe_busy", "Another process operation is running")
            })?;
        let mut spec = probe_spec(&shared)?;
        spec.args.push("list".into());
        let output = run_probe(&spec)?;
        let processes: Vec<WindowsProcess> = serde_json::from_slice(&output)?;
        if processes.len() > 1024 {
            return Err(CellarError::new(
                "invalid_probe",
                "Too many Windows processes returned",
            ));
        }
        Ok(processes)
    }
    fn terminate_windows_process(&self, id: &str, pid: u32, creation: &str) -> Result<()> {
        if pid <= 4
            || creation.is_empty()
            || creation.len() > 20
            || !creation.bytes().all(|b| b.is_ascii_digit())
            || creation.parse::<u64>().ok().is_none_or(|value| value == 0)
        {
            return Err(CellarError::new(
                "invalid_process",
                "A Windows PID and creation identity are required",
            ));
        }
        let shared = self.find(id)?;
        let _operation =
            shared.group.operation.try_lock().map_err(|_| {
                CellarError::new("probe_busy", "Another process operation is running")
            })?;
        let mut spec = probe_spec(&shared)?;
        spec.args
            .extend(["terminate".into(), pid.to_string(), creation.into()]);
        run_probe(&spec).map_err(|error| {
            // Win32 helper returns a fixed identity mismatch code.
            if error.code == "probe_identity_mismatch" {
                CellarError::new(
                    "process_identity_mismatch",
                    "The process exited or its PID was reused; refresh before terminating",
                )
            } else {
                error
            }
        })?;
        shared.log("winprobe", "core", format!("Terminated Windows PID {pid}"));
        Ok(())
    }
    fn stop(&self, id: &str, mode: StopMode) -> Result<Session> {
        let shared = self.find(id)?;
        let _group_state = shared.group.state.lock().unwrap();
        let mut session = shared.session.lock().unwrap();
        if !session.state.terminal() {
            let level = match mode {
                StopMode::Graceful => 1,
                StopMode::Force => 2,
            };
            shared.group.stop.fetch_max(level, Ordering::AcqRel);
            shared.group.changed.notify_all();
            session.state = SessionState::Stopping;
            shared.persist(&session, false);
        }
        Ok(session.clone())
    }
}
impl Drop for LinuxProcesses {
    fn drop(&mut self) {
        // A UI disconnect must not force-kill Windows applications. The child
        // core stays alive until its owned sessions finish; reconnect is M1+.
        for entry in self.entries.get_mut().unwrap().drain(..) {
            let _ = entry.worker.join();
        }
        for (_, group) in self.groups.get_mut().unwrap().drain() {
            if let Some(worker) = group.worker.lock().unwrap().take() {
                let _ = worker.join();
            }
        }
    }
}

struct ManagedChild {
    child: Child,
    shared: Arc<Shared>,
    role: String,
    readers: Vec<JoinHandle<()>>,
    reaped: bool,
}
impl ManagedChild {
    fn spawn(spec: &CommandSpec, role: &str, shared: &Arc<Shared>) -> Result<Self> {
        let mut command = build_command(spec);
        let mut child = command
            .spawn()
            .map_err(|e| CellarError::new("spawn_failed", format!("{role}: {e}")))?;
        shared.session.lock().unwrap().processes.push(OwnedProcess {
            pid: child.id(),
            role: role.into(),
            start_ticks: proc_metrics(child.id()).map(|m| m.0),
            cpu_millis: None,
            rss_bytes: None,
        });
        let readers = vec![
            capture(child.stdout.take().unwrap(), shared.clone(), role, "stdout"),
            capture(child.stderr.take().unwrap(), shared.clone(), role, "stderr"),
        ];
        Ok(Self {
            child,
            shared: shared.clone(),
            role: role.into(),
            readers,
            reaped: false,
        })
    }
    fn poll(&mut self) -> Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        if let Some(exit) = status
            && !self.reaped
        {
            self.reaped = true;
            self.shared
                .session
                .lock()
                .unwrap()
                .processes
                .retain(|p| p.pid != self.child.id());
            // Readers may still be held by descendant processes. Never block
            // the supervisor indefinitely on a pipe inherited by a descendant.
            let deadline = Instant::now() + Duration::from_millis(150);
            while self.readers.iter().any(|r| !r.is_finished()) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            self.shared
                .log(&self.role, "core", format!("Command exited: {exit}"));
        }
        Ok(status)
    }
    fn kill_owned_group(&mut self) {
        if self.reaped {
            return;
        }
        if self.child.try_wait().ok().flatten().is_some() {
            self.reaped = true;
            self.shared
                .session
                .lock()
                .unwrap()
                .processes
                .retain(|p| p.pid != self.child.id());
            return;
        }
        // The group leader is an unreaped Child created with setpgid(0,0).
        // Its PID cannot be reused before we reap it.
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
    }
}
impl Drop for ManagedChild {
    fn drop(&mut self) {
        if !self.reaped {
            self.kill_owned_group();
            let _ = self.child.wait();
            self.shared
                .session
                .lock()
                .unwrap()
                .processes
                .retain(|p| p.pid != self.child.id());
        }
        for reader in self.readers.drain(..) {
            if reader.is_finished() {
                let _ = reader.join();
            }
        }
    }
}
fn capture(
    mut reader: impl Read + Send + 'static,
    shared: Arc<Shared>,
    role: &str,
    stream: &str,
) -> JoinHandle<()> {
    let role = role.to_owned();
    let stream = stream.to_owned();
    thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => shared.log(
                    &role,
                    &stream,
                    String::from_utf8_lossy(&buffer[..n]).into_owned(),
                ),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    shared.log(&role, "core", format!("Log read error: {e}"));
                    break;
                }
            }
        }
    })
}

struct Supervisor<'a> {
    shared: Arc<Shared>,
    plan: &'a SessionPlan,
    handled_stop: u8,
    forced_at: Option<Instant>,
}
impl<'a> Supervisor<'a> {
    fn new(shared: Arc<Shared>, plan: &'a SessionPlan) -> Self {
        Self {
            shared,
            plan,
            handled_stop: 0,
            forced_at: None,
        }
    }
    fn prepare(&mut self) -> Result<()> {
        let mut initialized = false;
        let parent = self
            .plan
            .prefix
            .parent()
            .ok_or_else(|| CellarError::new("invalid_prefix", "Prefix has no parent"))?;
        let pending = crate::runner_binding::pending_update(parent)?;
        if pending
            && self.shared.group.stop.load(Ordering::Acquire) == 0
            && self.plan.prefix.join("system.reg").is_file()
            && self.plan.prefix.join("user.reg").is_file()
        {
            // A lightweight switch intentionally takes no full snapshot. Remove
            // only managed DLL layers before Wine updates its builtin DLLs;
            // desired component selections are reapplied afterwards.
            crate::dxvk_activation::apply_nvapi(&self.plan.prefix, None)?;
            crate::dxvk_activation::apply_vkd3d(&self.plan.prefix, None)?;
            crate::dxvk_activation::apply(&self.plan.prefix, None)?;
            let mut update = self.plan.init.clone().ok_or_else(|| {
                CellarError::new("runner_update_failed", "Wine update command unavailable")
            })?;
            update.args = vec!["wineboot.exe".into(), "--update".into()];
            let status = self.stage(&update, "wine-update")?;
            initialized = status.success();
            if !initialized && self.shared.group.stop.load(Ordering::Acquire) == 0 {
                return Err(CellarError::new(
                    "runner_update_failed",
                    format!("wineboot update: {status}; you can switch back to the earlier runner"),
                ));
            }
        }
        if self.shared.group.stop.load(Ordering::Acquire) == 0
            && let Some(init) = &self.plan.init
            && (!self.plan.prefix.join("system.reg").is_file()
                || !self.plan.prefix.join("user.reg").is_file())
        {
            let status = self.stage(init, "wineboot")?;
            initialized = status.success();
            if !status.success() && self.shared.group.stop.load(Ordering::Acquire) == 0 {
                return Err(CellarError::new(
                    "prefix_init_failed",
                    format!("wineboot: {status}"),
                ));
            }
            // wineboot can exit before its private wineserver has finished
            // persisting the registry. Verify the files only after the
            // prefix-scoped wineserver wait below, not at launcher exit.
        }
        if pending && initialized && self.shared.group.stop.load(Ordering::Acquire) == 0 {
            let status = self.stage(&self.plan.wait, "runner-update-ready")?;
            if !status.success() {
                return Err(CellarError::new(
                    "runner_update_failed",
                    format!("Wine update wait: {status}"),
                ));
            }
            if !self.plan.prefix.join("system.reg").is_file()
                || !self.plan.prefix.join("user.reg").is_file()
            {
                return Err(CellarError::new(
                    "runner_update_failed",
                    "Wine update did not leave an initialized prefix",
                ));
            }
            if self.shared.group.stop.load(Ordering::Acquire) == 0 {
                crate::runner_binding::mark_updated(parent)?;
                initialized = false;
            }
        }
        if initialized && self.shared.group.stop.load(Ordering::Acquire) == 0 {
            let status = self.stage(&self.plan.wait, "prefix-ready")?;
            if !status.success() {
                return Err(CellarError::new(
                    "prefix_wait_failed",
                    format!("Wine initialization wait: {status}"),
                ));
            }
            if self.shared.group.stop.load(Ordering::Acquire) == 0
                && (!self.plan.prefix.join("system.reg").is_file()
                    || !self.plan.prefix.join("user.reg").is_file())
            {
                return Err(CellarError::new(
                    "prefix_init_failed",
                    "Wine registry files are still missing after wineserver wait",
                ));
            }
        }
        // The coordinator owns the prefix lease, and initialization/update
        // and any previous private wineserver have finished. Repair only an
        // exact upstream default referring to a menu helper absent from the
        // verified managed layout. No runner files or custom keys are touched.
        if self.shared.group.stop.load(Ordering::Acquire) == 0
            && self.shared.group.runtime.starts_with("managed-")
            && let Some(init) = &self.plan.init
        {
            match crate::menu_compat_linux::repair(&self.plan.prefix,&init.program) {
                Ok(true)=>self.shared.log("menu-compat","core","Removed stale default menu-builder autostart; runner omits the helper. Use Wine Cellar program discovery and desktop entries.".into()),
                Ok(false)=>(),
                Err(error)=>self.shared.log("menu-compat","core",format!("Warning: menu-builder compatibility repair skipped: {}",error.message)),
            }
        }
        if self.shared.group.stop.load(Ordering::Acquire) == 0
            && (crate::dxvk_activation::needed(&self.plan.prefix, self.plan.dxvk.as_ref())
                || crate::dxvk_activation::vkd3d_needed(
                    &self.plan.prefix,
                    self.plan.vkd3d.as_ref(),
                )
                || crate::dxvk_activation::nvapi_needed(
                    &self.plan.prefix,
                    self.plan.nvapi.as_ref(),
                ))
            && self.shared.group.stop.load(Ordering::Acquire) == 0
        {
            crate::dxvk_activation::apply(&self.plan.prefix, self.plan.dxvk.as_ref())?;
            crate::dxvk_activation::apply_vkd3d(&self.plan.prefix, self.plan.vkd3d.as_ref())?;
            crate::dxvk_activation::apply_nvapi(&self.plan.prefix, self.plan.nvapi.as_ref())?;
            if let Some(bundle) = &self.plan.nvapi {
                self.shared.log(
                    "nvapi",
                    "core",
                    format!(
                        "Activated DXVK-NVAPI {} ({})",
                        bundle.locked.key.version, bundle.locked.artifact_sha256
                    ),
                );
            }
            if let Some(bundle) = &self.plan.vkd3d {
                self.shared.log(
                    "vkd3d",
                    "core",
                    format!(
                        "Activated VKD3D-Proton {} ({})",
                        bundle.locked.key.version, bundle.locked.artifact_sha256
                    ),
                );
            }
            self.shared.log(
                "dxvk",
                "core",
                match &self.plan.dxvk {
                    Some(bundle) => format!(
                        "Activated DXVK {} ({})",
                        bundle.locked.key.version, bundle.locked.artifact_sha256
                    ),
                    None => "Restored original Wine DLLs".into(),
                },
            );
        }
        Ok(())
    }
    fn stage(&mut self, spec: &CommandSpec, role: &str) -> Result<ExitStatus> {
        let mut child = ManagedChild::spawn(spec, role, &self.shared)?;
        loop {
            if let Some(status) = child.poll()? {
                return Ok(status);
            }
            let stop = self.shared.group.stop.load(Ordering::Acquire);
            if stop > self.handled_stop {
                self.handled_stop = stop;
                let (command, label) = if stop == 2 {
                    (&self.plan.force_stop, "force-stop")
                } else {
                    (&self.plan.graceful_stop, "graceful-stop")
                };
                if let Err(e) = self.control(command, label, stop) {
                    self.shared.log(label, "core", e.message);
                }
                if stop == 2 {
                    self.forced_at = Some(Instant::now());
                    if role != "wineserver-wait" {
                        child.kill_owned_group();
                    }
                }
            }
            if self
                .forced_at
                .is_some_and(|t| t.elapsed() > CONTROL_TIMEOUT)
            {
                child.kill_owned_group();
                return Err(CellarError::new(
                    "stop_failed",
                    "Prefix did not finish after force-stop; verify its processes before restarting",
                ));
            }
            thread::sleep(POLL);
        }
    }
    fn control(&self, spec: &CommandSpec, role: &str, level: u8) -> Result<()> {
        let mut child = ManagedChild::spawn(spec, role, &self.shared)?;
        let start = Instant::now();
        loop {
            if let Some(status) = child.poll()? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(CellarError::new("stop_failed", format!("{role}: {status}")))
                };
            }
            if start.elapsed() > CONTROL_TIMEOUT
                || self.shared.group.stop.load(Ordering::Acquire) > level
            {
                child.kill_owned_group();
                return Err(CellarError::new(
                    "stop_timeout",
                    format!("{role} did not finish"),
                ));
            }
            thread::sleep(POLL);
        }
    }
}

// One coordinator holds the exclusive lock, initializes the prefix and
// controls its wineserver. Launcher workers never mutate a live prefix.
fn coordinate_prefix(shared: Arc<Shared>, plan: &SessionPlan, lock: File) {
    let group = shared.group.clone();
    let marker = plan.prefix.parent().unwrap().join(".session-active");
    let mut supervisor = Supervisor::new(shared.clone(), plan);
    let mut marked = false;
    let result = (|| -> Result<()> {
        if std::fs::symlink_metadata(&marker).is_ok() || plan.prefix.join("system.reg").exists() {
            preflight(&plan.wait)?;
        }
        crate::prefix_diagnostics::write_marker(
            &marker,
            &shared.group.runtime,
            &plan.wait.program,
        )?;
        marked = true;
        supervisor.prepare()?;
        {
            let mut state = group.state.lock().unwrap();
            state.phase = GroupPhase::Ready;
            group.changed.notify_all();
        }
        let mut waiter: Option<ManagedChild> = None;
        loop {
            let stop = group.stop.load(Ordering::Acquire);
            if stop > supervisor.handled_stop {
                supervisor.handled_stop = stop;
                let (spec, role) = if stop == 2 {
                    (&plan.force_stop, "force-stop")
                } else {
                    (&plan.graceful_stop, "graceful-stop")
                };
                if let Err(error) = supervisor.control(spec, role, stop) {
                    shared.log(role, "core", error.message);
                }
                if stop == 2 {
                    supervisor.forced_at = Some(Instant::now());
                }
            }
            // A probe uses the same operation mutex; do not start the final
            // drain or publish an idle prefix while it is still using Wine.
            let _operation = group.operation.lock().unwrap();
            let mut state = group.state.lock().unwrap();
            if state.members == 0 && waiter.is_none() {
                waiter = Some(ManagedChild::spawn(&plan.wait, "wineserver-wait", &shared)?);
            }
            if let Some(waiter_child) = &mut waiter {
                if let Some(status) = waiter_child.poll()? {
                    waiter = None;
                    if !status.success() {
                        return Err(CellarError::new(
                            "session_wait_failed",
                            format!("wineserver wait: {status}"),
                        ));
                    }
                    if state.members == 0 {
                        state.phase = GroupPhase::Closing;
                        return Ok(());
                    }
                }
                if supervisor
                    .forced_at
                    .is_some_and(|t| t.elapsed() > CONTROL_TIMEOUT)
                {
                    return Err(CellarError::new(
                        "stop_failed",
                        "Prefix did not finish after force-stop; verify its processes before restarting",
                    ));
                }
            }
            drop(state);
            drop(_operation);
            thread::sleep(POLL);
        }
    })();
    // Failures before acquiring ownership must never stop a foreign server.
    if result.is_err() && marked && supervisor.handled_stop == 0 {
        let _ = supervisor.control(&plan.graceful_stop, "cleanup", 1);
    }
    {
        let mut state = group.state.lock().unwrap();
        state.phase = GroupPhase::Closing;
        state.failure = result.as_ref().err().cloned();
        group.changed.notify_all();
        // On an error, wait for already admitted launchers to leave before
        // releasing the exclusive lease.
        while state.members != 0 {
            state = group.changed.wait(state).unwrap();
        }
    }
    let _operation = group.operation.lock().unwrap();
    let mut state = group.state.lock().unwrap();
    if result.is_ok() && marked {
        let _ = std::fs::remove_file(&marker);
    }
    drop(lock);
    state.phase = GroupPhase::Closed;
    group.changed.notify_all();
}
fn run_hook(shared: &Arc<Shared>, spec: &CommandSpec, role: &str) -> Result<bool> {
    if shared.group.stop.load(Ordering::Acquire) != 0 {
        return Ok(false);
    }
    let mut child = ManagedChild::spawn(spec, role, shared)?;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = child.poll()? {
            if shared.group.stop.load(Ordering::Acquire) != 0 {
                return Ok(false);
            }
            return if status.success() {
                Ok(true)
            } else {
                Err(CellarError::new(
                    "host_hook_failed",
                    format!("{role} exited: {status}"),
                ))
            };
        }
        if shared.group.stop.load(Ordering::Acquire) != 0
            || shared.group.state.lock().unwrap().failure.is_some()
        {
            child.kill_owned_group();
            return Ok(false);
        }
        if Instant::now() > deadline {
            child.kill_owned_group();
            return Err(CellarError::new(
                "host_hook_timeout",
                format!("{role} exceeded 60 seconds"),
            ));
        }
        thread::sleep(POLL);
    }
}
fn run_launch(shared: Arc<Shared>, plan: &SessionPlan) -> Result<Option<i32>> {
    if !shared.group.ready()? {
        return Ok(None);
    }
    if let Some(spec) = &plan.pre_launch
        && !run_hook(&shared, spec, "pre-launch")?
    {
        return Ok(None);
    }
    // Group preparation and compatibility checks have completed. A new
    // launcher never runs wineboot or changes DLLs while another is active.
    let mut child = {
        let state = shared.group.state.lock().unwrap();
        if state.phase != GroupPhase::Ready || shared.group.stop.load(Ordering::Acquire) != 0 {
            return Ok(None);
        }
        let child = ManagedChild::spawn(&plan.launch, "wine", &shared)?;
        shared.phase(SessionState::Running);
        child
    };
    loop {
        if let Some(status) = child.poll()? {
            if status.code().is_none() && shared.group.stop.load(Ordering::Acquire) == 0 {
                return Err(CellarError::new(
                    "launch_failed",
                    format!("Wine launcher terminated: {status}"),
                ));
            }
            if shared.group.stop.load(Ordering::Acquire) == 0
                && let Some(spec) = &plan.post_launch
            {
                run_hook(&shared, spec, "post-launch")?;
            }
            return Ok(status.code());
        }
        if shared.group.stop.load(Ordering::Acquire) == 2
            || shared.group.state.lock().unwrap().failure.is_some()
        {
            child.kill_owned_group();
        }
        thread::sleep(POLL);
    }
}

// Linux /proc field 2 (comm) may contain spaces or parentheses.
fn proc_metrics(pid: u32) -> Option<(u64, u64, u64)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(')')?;
    let fields: Vec<_> = rest.split_whitespace().collect();
    let user = fields.get(11)?.parse::<u64>().ok()?;
    let system = fields.get(12)?.parse::<u64>().ok()?;
    let start = fields.get(19)?.parse::<u64>().ok()?;
    let rss_pages = fields.get(21)?.parse::<u64>().ok()?;
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if ticks <= 0 || page <= 0 {
        return None;
    }
    Some((
        start,
        user.checked_add(system)?.checked_mul(1000)? / ticks as u64,
        rss_pages.checked_mul(page as u64)?,
    ))
}

fn build_command(spec: &CommandSpec) -> Command {
    let mut command = Command::new(&spec.program);
    command
        .args(&spec.args)
        .env_remove("WINELOADER")
        .env_remove("WINESERVER")
        .env_remove("WINEARCH")
        .env_remove("WINEDLLOVERRIDES")
        .envs(&spec.environment)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    for key in &spec.unset_environment {
        command.env_remove(key);
    }
    if let Some(dir) = &spec.working_directory {
        command.current_dir(dir);
    }
    command
}

fn probe_spec(shared: &Shared) -> Result<CommandSpec> {
    if shared.group.state.lock().unwrap().phase != GroupPhase::Ready {
        return Err(CellarError::new(
            "session_not_running",
            "Wine environment is closing",
        ));
    }
    if shared.snapshot().state != SessionState::Running
        || shared.group.stop.load(Ordering::Acquire) != 0
    {
        return Err(CellarError::new(
            "session_not_running",
            "Windows process operations require a running session",
        ));
    }
    shared.probe.clone().ok_or_else(|| {
        CellarError::new(
            "probe_unavailable",
            "Windows process probe is not installed for this runtime",
        )
    })
}

fn run_probe(spec: &CommandSpec) -> Result<Vec<u8>> {
    const LIMIT: usize = 2 * 1024 * 1024;
    let mut child = build_command(spec).spawn()?;
    let out = Arc::new(Mutex::new((Vec::new(), false)));
    let err = Arc::new(Mutex::new((Vec::new(), false)));
    fn reader(
        mut pipe: impl Read + Send + 'static,
        buffer: Arc<Mutex<(Vec<u8>, bool)>>,
    ) -> JoinHandle<()> {
        thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let mut buffer = buffer.lock().unwrap();
                let remaining = LIMIT.saturating_sub(buffer.0.len());
                buffer.0.extend_from_slice(&chunk[..n.min(remaining)]);
                if n > remaining {
                    buffer.1 = true;
                }
            }
        })
    }
    let stdout = reader(child.stdout.take().unwrap(), out.clone());
    let stderr = reader(child.stderr.take().unwrap(), err.clone());
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(15) {
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.wait();
            return Err(CellarError::new(
                "probe_timeout",
                "Windows process probe did not finish",
            ));
        }
        thread::sleep(POLL);
    };
    let drain = Instant::now();
    while (!stdout.is_finished() || !stderr.is_finished())
        && drain.elapsed() < Duration::from_millis(500)
    {
        thread::sleep(Duration::from_millis(5));
    }
    if stdout.is_finished() {
        let _ = stdout.join();
    }
    if stderr.is_finished() {
        let _ = stderr.join();
    }
    if !status.success() {
        let err = err.lock().unwrap();
        let details = String::from_utf8_lossy(&err.0[..err.0.len().min(2048)]);
        return Err(CellarError::new(
            if status.code() == Some(6) {
                "probe_identity_mismatch"
            } else {
                "probe_failed"
            },
            format!("Windows process probe: {status}. {details}"),
        ));
    }
    let out = out.lock().unwrap();
    if out.1 {
        return Err(CellarError::new(
            "invalid_probe",
            "Windows process probe response exceeded size limit",
        ));
    }
    Ok(out.0.clone())
}

pub(crate) fn preflight(wait: &CommandSpec) -> Result<()> {
    let mut child = build_command(wait)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(CellarError::new(
                    "prefix_probe_failed",
                    format!("Unable to check for existing Wine server: {status}"),
                ))
            };
        }
        if Instant::now() > deadline {
            // Terminate only our wait helper, not the pre-existing Wine server.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.wait();
            return Err(CellarError::new(
                "environment_busy",
                "A Wine server is already active for this prefix outside the current session manager",
            ));
        }
        thread::sleep(POLL);
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use crate::components::{ComponentKey, GraphicsBundle, LockedGraphics};
    use std::collections::BTreeMap;

    #[test]
    fn shared_prefix_identity_checks_graphics_and_sync_but_not_app_wrappers() {
        let request = LaunchRequest {
            environment_id: "env-test".into(),
            runtime_id: "system-wine".into(),
            executable: "fixture.exe".into(),
            arguments: vec![],
            wine_debug: None,
            display: DisplayPreference::Auto,
            launch_settings: Default::default(),
        };
        let command = CommandSpec {
            program: "/fixture/wineserver".into(),
            args: vec!["-w".into()],
            environment: BTreeMap::from([("WINEFSYNC".into(), "1".into())]),
            unset_environment: vec![],
            working_directory: None,
        };
        let bundle = |id: &str, version: &str| GraphicsBundle {
            locked: LockedGraphics {
                key: ComponentKey {
                    id: id.into(),
                    version: version.into(),
                    os: "linux".into(),
                    arch: "x86_64".into(),
                    abi: "windows-pe".into(),
                },
                artifact_sha256: "a".repeat(64),
            },
            files: vec![],
        };
        let plan = SessionPlan {
            exclusive: false,
            display_scope: crate::launch::DisplayScope::Wayland,
            pre_launch: None,
            post_launch: None,
            prefix: "/fixture/prefix".into(),
            init: None,
            launch: command.clone(),
            wait: command.clone(),
            graceful_stop: command.clone(),
            force_stop: command,
            windows_probe: None,
            dxvk: Some(bundle("dxvk", "3.1")),
            vkd3d: Some(bundle("vkd3d-proton", "3.2")),
            nvapi: Some(bundle("dxvk-nvapi", "0.9.3")),
        };
        let group = PrefixGroup::new(&request, &plan);
        let mut wrapper = plan.clone();
        wrapper.launch.program = "/fixture/gamemoderun".into();
        wrapper
            .launch
            .environment
            .insert("MANGOHUD".into(), "1".into());
        group.join(&request, &wrapper).unwrap();
        group.undo_join();

        let mut changed_display = plan.clone();
        changed_display.display_scope = crate::launch::DisplayScope::X11;
        assert_eq!(
            group.join(&request, &changed_display).unwrap_err().code,
            "display_in_use"
        );
        changed_display.display_scope = crate::launch::DisplayScope::NestedX11;
        assert_eq!(
            group.join(&request, &changed_display).unwrap_err().code,
            "display_in_use"
        );
        let nested = PrefixGroup::new(&request, &changed_display);
        assert_eq!(
            nested.join(&request, &changed_display).unwrap_err().code,
            "display_in_use"
        );

        let mut changed = plan.clone();
        changed.nvapi = None;
        assert_eq!(
            group.join(&request, &changed).unwrap_err().code,
            "environment_busy"
        );
        changed.nvapi = Some(bundle("dxvk-nvapi", "0.9.4"));
        assert_eq!(
            group.join(&request, &changed).unwrap_err().code,
            "environment_busy"
        );
        changed = plan.clone();
        changed
            .wait
            .environment
            .insert("WINEFSYNC".into(), "0".into());
        assert_eq!(
            group.join(&request, &changed).unwrap_err().code,
            "environment_busy"
        );
    }
}
