// SPDX-License-Identifier: GPL-3.0-only
//! Prefix-scoped Wine supervision. Only tracked child process groups and the
//! selected cellar prefix are controlled; no global process-name/PID matching.
use crate::{
    contracts::ProcessService,
    domain::*,
    launch::{CommandSpec, SessionPlan},
};
use std::{
    collections::VecDeque,
    fs::OpenOptions,
    io::Read,
    os::unix::{fs::OpenOptionsExt, process::CommandExt},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAX_SESSIONS: usize = 32;
const MAX_ACTIVE: usize = 8;
const MAX_LOG_ENTRIES: usize = 256;
const POLL: Duration = Duration::from_millis(50);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);

struct Shared {
    session: Mutex<Session>,
    logs: Mutex<LogBuffer>,
    stop: AtomicU8, // none / graceful / force
}
struct LogBuffer {
    next: u64,
    entries: VecDeque<LogEntry>,
}
impl Shared {
    fn snapshot(&self) -> Session {
        self.session.lock().unwrap().clone()
    }
    fn log(&self, source: &str, stream: &str, text: String) {
        let mut logs = self.logs.lock().unwrap();
        let sequence = logs.next;
        logs.next += 1;
        logs.entries.push_back(LogEntry {
            sequence,
            source: source.into(),
            stream: stream.into(),
            text,
        });
        if logs.entries.len() > MAX_LOG_ENTRIES {
            logs.entries.pop_front();
        }
    }
    fn phase(&self, state: SessionState) {
        let mut session = self.session.lock().unwrap();
        session.state = if self.stop.load(Ordering::Acquire) > 0 {
            SessionState::Stopping
        } else {
            state
        };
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
    }
}
struct Entry {
    shared: Arc<Shared>,
    worker: JoinHandle<()>,
}
#[derive(Default)]
pub struct LinuxProcesses {
    entries: Mutex<Vec<Entry>>,
    next: AtomicU64,
}
impl LinuxProcesses {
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
            "Track owned Wine commands, prefix-scoped session stop, bounded stdout/stderr logs; Windows process enumeration pending",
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
        while entries.len() >= MAX_SESSIONS {
            if let Some(index) = entries.iter().position(|e| e.worker.is_finished()) {
                let _ = entries.remove(index).worker.join();
            } else {
                return Err(CellarError::new(
                    "session_limit",
                    "Too many retained sessions",
                ));
            }
        }
        let lock_path = plan
            .prefix
            .parent()
            .ok_or_else(|| CellarError::new("invalid_prefix", "Prefix has no parent"))?
            .join(".session.lock");
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(libc::O_NOFOLLOW)
            .open(lock_path)?;
        if !lock.metadata()?.is_file() {
            return Err(CellarError::new(
                "unsafe_prefix",
                "Session lock is not a regular file",
            ));
        }
        lock.try_lock().map_err(|_| {
            CellarError::new(
                "environment_busy",
                "This environment already has an active session",
            )
        })?;
        let id = format!(
            "session-{}-{}",
            std::process::id(),
            self.next.fetch_add(1, Ordering::Relaxed)
        );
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
        let shared = Arc::new(Shared {
            session: Mutex::new(session.clone()),
            logs: Mutex::new(LogBuffer {
                next: 1,
                entries: VecDeque::new(),
            }),
            stop: AtomicU8::new(0),
        });
        let handle = shared.clone();
        let worker = thread::Builder::new()
            .name("wine-session".into())
            .spawn(move || {
                let result = Supervisor::new(handle.clone(), &plan).run();
                // The session lock remains held until after every tracked command
                // has been reaped or a bounded cleanup attempt was made.
                drop(lock);
                handle.terminal(result);
            })?;
        entries.push(Entry { shared, worker });
        Ok(session)
    }
    fn list(&self) -> Result<Vec<Session>> {
        Ok(self
            .entries
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.shared.snapshot())
            .collect())
    }
    fn logs(&self, id: &str, after: u64) -> Result<SessionLogs> {
        let shared = self.find(id)?;
        let logs = shared.logs.lock().unwrap();
        let dropped_before = logs
            .entries
            .front()
            .map_or(logs.next - 1, |entry| entry.sequence - 1);
        Ok(SessionLogs {
            entries: logs
                .entries
                .iter()
                .filter(|e| e.sequence > after)
                .cloned()
                .collect(),
            dropped_before,
        })
    }
    fn stop(&self, id: &str, mode: StopMode) -> Result<Session> {
        let shared = self.find(id)?;
        let mut session = shared.session.lock().unwrap();
        if !session.state.terminal() {
            let level = match mode {
                StopMode::Graceful => 1,
                StopMode::Force => 2,
            };
            shared.stop.fetch_max(level, Ordering::AcqRel);
            session.state = SessionState::Stopping;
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
        let mut child = command
            .spawn()
            .map_err(|e| CellarError::new("spawn_failed", format!("{role}: {e}")))?;
        shared.session.lock().unwrap().processes.push(OwnedProcess {
            pid: child.id(),
            role: role.into(),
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
    fn run(&mut self) -> Result<Option<i32>> {
        let result = self.run_inner();
        // On an unexpected startup/transport failure, try to clean up the
        // private prefix activity we just created. Never kill by process name.
        if result.is_err() && self.handled_stop == 0 {
            let cleanup = self.control(&self.plan.graceful_stop, "cleanup", 1);
            if cleanup.is_err() {
                self.shared.log(
                    "cleanup",
                    "core",
                    "Prefix may still be active; manual recovery required".into(),
                );
            }
        }
        result
    }
    fn run_inner(&mut self) -> Result<Option<i32>> {
        let mut exit_code = None;
        if self.shared.stop.load(Ordering::Acquire) == 0
            && let Some(init) = &self.plan.init
            && (!self.plan.prefix.join("system.reg").is_file()
                || !self.plan.prefix.join("user.reg").is_file())
        {
            let status = self.stage(init, "wineboot")?;
            if !status.success() && self.shared.stop.load(Ordering::Acquire) == 0 {
                return Err(CellarError::new(
                    "prefix_init_failed",
                    format!("wineboot: {status}"),
                ));
            }
            if self.shared.stop.load(Ordering::Acquire) == 0
                && (!self.plan.prefix.join("system.reg").is_file()
                    || !self.plan.prefix.join("user.reg").is_file())
            {
                return Err(CellarError::new(
                    "prefix_init_failed",
                    "wineboot did not create registry files",
                ));
            }
        }
        if self.shared.stop.load(Ordering::Acquire) == 0 {
            self.shared.phase(SessionState::Running);
            let status = self.stage(&self.plan.launch, "wine")?;
            exit_code = status.code();
            if exit_code.is_none() && self.shared.stop.load(Ordering::Acquire) == 0 {
                return Err(CellarError::new(
                    "launch_failed",
                    format!("Wine launcher terminated: {status}"),
                ));
            }
        }
        // Wine may start another Windows process and exit its initial loader.
        // Keep the environment locked while its own server remains alive.
        let status = self.stage(&self.plan.wait, "wineserver-wait")?;
        if !status.success() {
            return Err(CellarError::new(
                "session_wait_failed",
                format!("wineserver wait: {status}"),
            ));
        }
        Ok(exit_code)
    }
    fn stage(&mut self, spec: &CommandSpec, role: &str) -> Result<ExitStatus> {
        let mut child = ManagedChild::spawn(spec, role, &self.shared)?;
        loop {
            if let Some(status) = child.poll()? {
                return Ok(status);
            }
            let stop = self.shared.stop.load(Ordering::Acquire);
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
            if start.elapsed() > CONTROL_TIMEOUT || self.shared.stop.load(Ordering::Acquire) > level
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
