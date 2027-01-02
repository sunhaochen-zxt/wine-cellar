// SPDX-License-Identifier: GPL-3.0-only
//! In-process Android console-only supervisor. One session per Bottle until
//! display integration and a stronger multi-session lifecycle are verified.
use crate::{
    contracts::ProcessService,
    domain::*,
    launch::{CommandSpec, SessionPlan},
};
use std::{
    collections::{BTreeMap, VecDeque},
    fs::{self, File, OpenOptions},
    io::Read,
    os::fd::AsRawFd,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
const POLL: Duration = Duration::from_millis(50);
const LOG_LIMIT: usize = 256;
const IMPORTANT_LIMIT: usize = 64;
const LINE_LIMIT: usize = 4096;
const MAX_SESSIONS: usize = 32;
struct State {
    session: Session,
    logs: VecDeque<LogEntry>,
    important: VecDeque<LogEntry>,
    seq: u64,
    dropped: u64,
}
impl State {
    fn append(&mut self, source: String, stream: String, text: String, remember: bool) {
        self.seq += 1;
        let entry = LogEntry {
            sequence: self.seq,
            source,
            stream,
            text,
        };
        if remember
            && (entry.source == "supervisor"
                || entry.stream == "status"
                || (entry.source == "wine" && entry.stream == "stdout"))
        {
            self.important.push_back(entry.clone());
            while self.important.len() > IMPORTANT_LIMIT {
                self.important.pop_front();
            }
        }
        self.logs.push_back(entry);
        while self.logs.len() > LOG_LIMIT {
            if let Some(entry) = self.logs.pop_front() {
                self.dropped = entry.sequence;
            }
        }
    }

    // Keep the protocol's contiguous drop cursor. At terminal state re-publish
    // only important entries whose original sequence was evicted, with fresh
    // sequence numbers and a clear retained label. Reserve enough capacity
    // for the whole retained tail so it cannot evict another important entry
    // silently while replaying.
    fn restore_important(&mut self) {
        let important = std::mem::take(&mut self.important);
        let mut count = important
            .iter()
            .filter(|e| e.sequence <= self.dropped)
            .count();
        loop {
            let floor = self.dropped.max(
                self.seq
                    .saturating_add(count as u64)
                    .saturating_sub(LOG_LIMIT as u64),
            );
            let next = important.iter().filter(|e| e.sequence <= floor).count();
            if next == count {
                break;
            }
            count = next;
        }
        let floor = self.dropped.max(
            self.seq
                .saturating_add(count as u64)
                .saturating_sub(LOG_LIMIT as u64),
        );
        for entry in important.into_iter().filter(|e| e.sequence <= floor) {
            self.append(
                entry.source,
                format!("retained-{}", entry.stream),
                entry.text,
                false,
            );
        }
    }
}
struct Live {
    state: Mutex<State>,
    stop: AtomicU8,
}
impl Live {
    fn log(&self, role: &str, stream: &str, text: String) {
        if let Ok(mut s) = self.state.lock() {
            if !s.session.state.terminal() {
                s.append(role.into(), stream.into(), text, true);
            }
        }
    }
    fn state(&self, state: SessionState) {
        if let Ok(mut s) = self.state.lock() {
            s.session.state = state;
        }
    }
    fn process(&self, pid: u32, role: &str) {
        if let Ok(mut s) = self.state.lock() {
            s.session.processes = vec![OwnedProcess {
                pid,
                role: role.into(),
                start_ticks: None,
                cpu_millis: None,
                rss_bytes: None,
            }];
        }
    }
    fn finish(&self, result: Result<i32>) {
        if let Ok(mut s) = self.state.lock() {
            s.session.processes.clear();
            s.restore_important();
            match result {
                Ok(code) => {
                    s.session.exit_code = Some(code);
                    s.session.state = if code == 0 {
                        SessionState::Exited
                    } else {
                        SessionState::Failed
                    };
                }
                Err(e) => {
                    s.session.error = Some(e);
                    s.session.state = SessionState::Failed;
                }
            }
        }
    }
    fn snapshot(&self) -> Result<Session> {
        Ok(self
            .state
            .lock()
            .map_err(|_| CellarError::new("session_lock", "Session state unavailable"))?
            .session
            .clone())
    }
}
pub struct AndroidProcesses {
    live: Mutex<BTreeMap<String, Arc<Live>>>,
    seq: AtomicU64,
}
impl AndroidProcesses {
    pub fn new() -> Self {
        Self {
            live: Mutex::new(BTreeMap::new()),
            seq: AtomicU64::new(0),
        }
    }
}
fn command(spec: &CommandSpec) -> Command {
    let mut c = Command::new(&spec.program);
    c.args(&spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = &spec.working_directory {
        c.current_dir(cwd);
    }
    for key in &spec.unset_environment {
        c.env_remove(key);
    }
    c.envs(&spec.environment);
    c
}
fn drain<R: Read + Send + 'static>(
    stream: Option<R>,
    live: Arc<Live>,
    role: &str,
    label: &str,
) -> Option<thread::JoinHandle<()>> {
    stream.map(|mut r| {
        let role = role.to_owned();
        let label = label.to_owned();
        thread::spawn(move || {
            // One complete bounded line per record, rather than many partial
            // records from fragmented Box64 writes. Never allocate unbounded
            // memory if a guest floods stdout without a newline.
            let mut read = [0; LINE_LIMIT];
            let mut line = Vec::with_capacity(LINE_LIMIT);
            loop {
                match r.read(&mut read) {
                    Ok(0) => break,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                    Ok(n) => {
                        for &byte in &read[..n] {
                            if byte == b'\n' {
                                live.log(
                                    &role,
                                    &label,
                                    String::from_utf8_lossy(&line).into_owned(),
                                );
                                line.clear();
                            } else {
                                line.push(byte);
                                if line.len() == LINE_LIMIT {
                                    live.log(
                                        &role,
                                        &label,
                                        String::from_utf8_lossy(&line).into_owned(),
                                    );
                                    line.clear();
                                }
                            }
                        }
                    }
                }
            }
            if !line.is_empty() {
                live.log(&role, &label, String::from_utf8_lossy(&line).into_owned());
            }
        })
    })
}
fn spawn(
    spec: &CommandSpec,
    role: &str,
    live: &Arc<Live>,
) -> Result<(Child, Vec<thread::JoinHandle<()>>)> {
    let mut child = command(spec).spawn()?;
    live.process(child.id(), role);
    let drains = [
        drain(child.stdout.take(), live.clone(), role, "stdout"),
        drain(child.stderr.take(), live.clone(), role, "stderr"),
    ]
    .into_iter()
    .flatten()
    .collect();
    Ok((child, drains))
}
fn finish_drains(drains: Vec<thread::JoinHandle<()>>) {
    // Sometimes a child passes a pipe to wineserver. Don't block its owner
    // indefinitely, but give ordinary process output time to reach the log
    // before publishing its terminal state.
    let until = Instant::now() + Duration::from_millis(250);
    while drains.iter().any(|d| !d.is_finished()) && Instant::now() < until {
        thread::sleep(Duration::from_millis(5));
    }
    for drain in drains {
        if drain.is_finished() {
            let _ = drain.join();
        }
    }
}
fn wait(
    child: &mut Child,
    live: &Live,
    timeout: Option<Duration>,
    observe_stop: bool,
) -> Result<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if (observe_stop && live.stop.load(Ordering::Acquire) != 0)
            || timeout.is_some_and(|limit| start.elapsed() >= limit)
        {
            // Only the Child we own is ever killed, not an arbitrary PID.
            let _ = child.kill();
            let _ = child.wait();
            return Err(CellarError::new(
                if observe_stop && live.stop.load(Ordering::Acquire) != 0 {
                    "session_stopped"
                } else {
                    "session_timeout"
                },
                "Android session stage stopped or timed out",
            ));
        }
        thread::sleep(POLL);
    }
}
fn run(
    spec: &CommandSpec,
    role: &str,
    live: &Arc<Live>,
    limit: Option<Duration>,
    observe_stop: bool,
) -> Result<ExitStatus> {
    let (mut child, drains) = spawn(spec, role, live)?;
    let result = wait(&mut child, live, limit, observe_stop);
    finish_drains(drains);
    let status = result?;
    live.log(role, "status", format!("{status}"));
    Ok(status)
}
fn stopped(plan: &SessionPlan, live: &Arc<Live>) -> Result<()> {
    let spec = if live.stop.load(Ordering::Acquire) == 2 {
        &plan.force_stop
    } else {
        &plan.graceful_stop
    };
    let status = run(
        spec,
        "wineserver-stop",
        live,
        Some(Duration::from_secs(10)),
        false,
    )?;
    // The pinned upstream wineserver -k exits 1 if no server was running.
    // An already-stopped server is not an error; still verify with -w.
    if !status.success() {
        live.log(
            "wineserver-stop",
            "status",
            "Stop returned nonzero; checking whether the private server is already idle".into(),
        );
    }
    let status = run(
        &plan.wait,
        "wineserver-wait",
        live,
        Some(Duration::from_secs(10)),
        false,
    )?;
    if !status.success() {
        return Err(CellarError::new(
            "server_wait_failed",
            "Cannot verify private wineserver stopped",
        ));
    }
    Ok(())
}
fn execute(plan: SessionPlan, live: Arc<Live>, _lock: File, marker: std::path::PathBuf) {
    let result = (|| -> Result<i32> {
        if let Some(init) = &plan.init {
            // Only the Android runtime supplies this provider-owned path.
            let runner = init
                .environment
                .get("PREFIX")
                .ok_or_else(|| CellarError::new("invalid_runtime", "Missing Bionic runner root"))?;
            if crate::android_prefix::seed_if_empty(&plan.prefix, std::path::Path::new(runner))? {
                live.log(
                    "supervisor",
                    "stdout",
                    "Initialized from verified Bionic prefix pack and matching PE files".into(),
                );
            }
            let status = run(
                init,
                "wineboot",
                &live,
                Some(Duration::from_secs(120)),
                true,
            )?;
            if !status.success() {
                return Err(CellarError::new(
                    "prefix_init_failed",
                    format!("Wineboot failed: {status}; see wineboot logs"),
                ));
            }
            crate::android_prefix::mark_initialized(&plan.prefix)?;
        }
        if live.stop.load(Ordering::Acquire) != 0 {
            return Err(CellarError::new(
                "session_stopped",
                "Session stop requested",
            ));
        }
        live.state(SessionState::Running);
        let status = run(&plan.launch, "wine", &live, None, true)?;
        let code = status.code().unwrap_or(1);
        let server = run(&plan.wait, "wineserver-wait", &live, None, true)?;
        if !server.success() {
            return Err(CellarError::new(
                "server_wait_failed",
                "Private wineserver wait failed",
            ));
        }
        Ok(code)
    })();
    let stop = live.stop.load(Ordering::Acquire) != 0;
    let outcome = if stop {
        live.state(SessionState::Stopping);
        match stopped(&plan, &live) {
            Ok(()) => Ok(0),
            Err(e) => {
                live.finish(Err(e));
                return;
            }
        }
    } else if result.is_err() {
        // Clean only this newly leased prefix; leave interruption marker on
        // disk if cleanup cannot be verified.
        match stopped(&plan, &live) {
            Ok(()) => result,
            Err(cleanup) => {
                live.log("supervisor", "stderr", cleanup.message.clone());
                live.finish(result);
                return;
            }
        }
    } else {
        result
    };
    if let Err(e) = fs::remove_file(&marker) {
        live.log(
            "supervisor",
            "stderr",
            format!("Could not remove interruption marker: {e}"),
        );
        live.finish(Err(e.into()));
        return;
    }
    live.finish(outcome);
}
impl ProcessService for AndroidProcesses {
    fn capability(&self) -> Capability {
        Capability::new(
            Feature::ProcessManagement,
            true,
            "Android private-prefix console sessions with bounded live logs",
        )
    }
    fn start(&self, request: LaunchRequest, plan: SessionPlan) -> Result<Session> {
        // No Linux-specific wrappers, snapshots or graphics activation are
        // allowed on this currently console-only provider.
        if plan.pre_launch.is_some()
            || plan.post_launch.is_some()
            || plan.dxvk.is_some()
            || plan.vkd3d.is_some()
            || plan.nvapi.is_some()
        {
            return Err(CellarError::new(
                "unsupported",
                "Console-only Android runtime",
            ));
        }
        let mut sessions = self
            .live
            .lock()
            .map_err(|_| CellarError::new("session_lock", "Session list unavailable"))?;
        if sessions.values().any(|l| {
            l.snapshot()
                .is_ok_and(|s| s.environment_id == request.environment_id && !s.state.terminal())
        }) {
            return Err(CellarError::new(
                "environment_busy",
                "This Bottle already has an active session",
            ));
        }
        while sessions.len() >= MAX_SESSIONS {
            let old = sessions.iter().find_map(|(id, l)| {
                l.snapshot()
                    .ok()
                    .filter(|s| s.state.terminal())
                    .map(|_| id.clone())
            });
            match old {
                Some(id) => {
                    sessions.remove(&id);
                }
                None => {
                    return Err(CellarError::new(
                        "session_limit",
                        "Too many active Android sessions",
                    ));
                }
            }
        }
        let parent = plan
            .prefix
            .parent()
            .ok_or_else(|| CellarError::new("invalid_prefix", "Missing parent"))?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(parent.join(".android-session.lock"))?;
        // SAFETY: flock uses a valid owned file descriptor.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(CellarError::new(
                "environment_busy",
                "Private prefix is leased",
            ));
        }
        let marker = parent.join(".android-session-active");
        if fs::symlink_metadata(&marker).is_ok() {
            return Err(CellarError::new(
                "recovery_required",
                "Interrupted Android session: verify its private wineserver stopped before reuse",
            ));
        }
        crate::runner_binding::bind(&plan.prefix, &request.runtime_id)?;
        let id = format!(
            "android-{}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            self.seq.fetch_add(1, Ordering::Relaxed)
        );
        let initial = Session {
            id: id.clone(),
            environment_id: request.environment_id,
            runtime_id: request.runtime_id,
            executable: request.executable,
            state: SessionState::Preparing,
            processes: vec![],
            exit_code: None,
            error: None,
        };
        let live = Arc::new(Live {
            state: Mutex::new(State {
                session: initial.clone(),
                logs: VecDeque::new(),
                important: VecDeque::new(),
                seq: 0,
                dropped: 0,
            }),
            stop: AtomicU8::new(0),
        });
        let marker_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)?;
        marker_file.sync_all()?;
        sessions.insert(id.clone(), live.clone());
        let worker = live.clone();
        let marker_copy = marker.clone();
        if let Err(e) = thread::Builder::new()
            .name("cellar-android-session".into())
            .spawn(move || execute(plan, worker, lock, marker_copy))
        {
            sessions.remove(&id);
            let _ = fs::remove_file(marker);
            return Err(e.into());
        }
        Ok(initial)
    }
    fn list(&self) -> Result<Vec<Session>> {
        self.live
            .lock()
            .map_err(|_| CellarError::new("session_lock", "Session list unavailable"))?
            .values()
            .map(|l| l.snapshot())
            .collect()
    }
    fn logs(&self, id: &str, after: u64) -> Result<SessionLogs> {
        let live = self
            .live
            .lock()
            .map_err(|_| CellarError::new("session_lock", "Session list unavailable"))?
            .get(id)
            .cloned()
            .ok_or_else(|| CellarError::new("session_not_found", "Unknown session"))?;
        let s = live
            .state
            .lock()
            .map_err(|_| CellarError::new("session_lock", "Session logs unavailable"))?;
        Ok(SessionLogs {
            entries: s
                .logs
                .iter()
                .filter(|e| e.sequence > after)
                .cloned()
                .collect(),
            dropped_before: s.dropped,
        })
    }
    fn stop(&self, id: &str, mode: StopMode) -> Result<Session> {
        let live = self
            .live
            .lock()
            .map_err(|_| CellarError::new("session_lock", "Session list unavailable"))?
            .get(id)
            .cloned()
            .ok_or_else(|| CellarError::new("session_not_found", "Unknown session"))?;
        let mut state = live
            .state
            .lock()
            .map_err(|_| CellarError::new("session_lock", "Session state unavailable"))?;
        if !state.session.state.terminal() {
            live.stop.fetch_max(
                if mode == StopMode::Force { 2 } else { 1 },
                Ordering::Release,
            );
            state.session.state = SessionState::Stopping;
        }
        Ok(state.session.clone())
    }
}
use std::os::unix::fs::OpenOptionsExt;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn important_guest_output_survives_translator_flood_with_contiguous_cursor() {
        let mut state = State {
            session: Session {
                id: "s".into(),
                environment_id: "b".into(),
                runtime_id: "r".into(),
                executable: "test.exe".into(),
                state: SessionState::Running,
                processes: vec![],
                exit_code: None,
                error: None,
            },
            logs: VecDeque::new(),
            important: VecDeque::new(),
            seq: 0,
            dropped: 0,
        };
        state.append(
            "wineboot".into(),
            "status".into(),
            "exit status: 0".into(),
            true,
        );
        state.append(
            "wine".into(),
            "stdout".into(),
            "CELLAR_WINE_PE64=PASS".into(),
            true,
        );
        for i in 0..500 {
            state.append("wine".into(), "stderr".into(), format!("noise {i}"), true);
        }
        state.append(
            "wine".into(),
            "status".into(),
            "exit status: 0".into(),
            true,
        );
        state.restore_important();
        assert_eq!(state.logs.len(), LOG_LIMIT);
        assert_eq!(state.logs.front().unwrap().sequence, state.dropped + 1);
        assert!(
            state
                .logs
                .iter()
                .any(|e| e.text == "CELLAR_WINE_PE64=PASS" && e.stream == "retained-stdout")
        );
        assert!(
            state
                .logs
                .iter()
                .any(|e| e.source == "wineboot" && e.stream == "retained-status")
        );
        assert_eq!(
            state
                .logs
                .iter()
                .filter(|e| e.source == "wine" && e.stream == "status")
                .count(),
            1
        );
    }
}
