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
    probe: Option<CommandSpec>,
    operation: Mutex<()>,
}
struct LogBuffer {
    next: u64,
    entries: VecDeque<LogEntry>,
}
impl Shared {
    fn snapshot(&self) -> Session {
        let mut snapshot = self.session.lock().unwrap().clone();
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
            "Owned host process metrics and prefix-scoped sessions; optional Windows probe lists and terminates identity-checked Windows processes",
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
        let lock = crate::prefix_lock::acquire(&plan.prefix)?;
        crate::runner_binding::bind(&plan.prefix, &request.runtime_id)?;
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
            probe: plan.windows_probe.clone(),
            operation: Mutex::new(()),
        });
        let handle = shared.clone();
        let worker = thread::Builder::new()
            .name("wine-session".into())
            .spawn(move || {
                // A leftover marker or initialized prefix may contain Wine
                // activity from outside this core (including after a crash).
                // Check without ever stopping that activity.
                let marker = plan.prefix.parent().unwrap().join(".session-active");
                let result = (|| -> Result<Option<i32>> {
                    if marker.exists() || plan.prefix.join("system.reg").exists() {
                        preflight(&plan.wait)?;
                    }
                    let mark = OpenOptions::new()
                        .write(true)
                        .create(true)
                        .truncate(false)
                        .custom_flags(libc::O_NOFOLLOW)
                        .mode(0o600)
                        .open(&marker)?;
                    if !mark.metadata()?.is_file() {
                        return Err(CellarError::new(
                            "unsafe_prefix",
                            "Unsafe session recovery marker",
                        ));
                    }
                    let result = Supervisor::new(handle.clone(), &plan).run();
                    if result.is_ok() {
                        let _ = std::fs::remove_file(&marker);
                    }
                    result
                })();
                // The session lock remains held until tracked commands have
                // finished and any concurrent diagnostic operation is done.
                let _operation = handle.operation.lock().unwrap();
                drop(lock);
                handle.terminal(result);
            })?;
        entries.push(Entry { shared, worker });
        Ok(session)
    }
    fn has_active(&self) -> bool {
        self.entries
            .lock()
            .unwrap()
            .iter()
            .any(|e| !e.shared.session.lock().unwrap().state.terminal())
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
    fn windows_processes(&self, id: &str) -> Result<Vec<WindowsProcess>> {
        let shared = self.find(id)?;
        let _operation = shared
            .operation
            .try_lock()
            .map_err(|_| CellarError::new("probe_busy", "Another process operation is running"))?;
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
        let _operation = shared
            .operation
            .try_lock()
            .map_err(|_| CellarError::new("probe_busy", "Another process operation is running"))?;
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
        let mut initialized = false;
        let parent = self
            .plan
            .prefix
            .parent()
            .ok_or_else(|| CellarError::new("invalid_prefix", "Prefix has no parent"))?;
        let pending = crate::runner_binding::pending_update(parent)?;
        if pending
            && self.shared.stop.load(Ordering::Acquire) == 0
            && self.plan.prefix.join("system.reg").is_file()
            && self.plan.prefix.join("user.reg").is_file()
        {
            // A lightweight switch intentionally takes no full snapshot. Remove
            // only managed DLL layers before Wine updates its builtin DLLs;
            // desired component selections are reapplied afterwards.
            crate::dxvk_activation::apply_vkd3d(&self.plan.prefix, None)?;
            crate::dxvk_activation::apply(&self.plan.prefix, None)?;
            let mut update = self.plan.init.clone().ok_or_else(|| {
                CellarError::new("runner_update_failed", "Wine update command unavailable")
            })?;
            update.args = vec!["wineboot.exe".into(), "--update".into()];
            let status = self.stage(&update, "wine-update")?;
            initialized = status.success();
            if !initialized && self.shared.stop.load(Ordering::Acquire) == 0 {
                return Err(CellarError::new(
                    "runner_update_failed",
                    format!("wineboot update: {status}; you can switch back to the earlier runner"),
                ));
            }
        }
        if self.shared.stop.load(Ordering::Acquire) == 0
            && let Some(init) = &self.plan.init
            && (!self.plan.prefix.join("system.reg").is_file()
                || !self.plan.prefix.join("user.reg").is_file())
        {
            let status = self.stage(init, "wineboot")?;
            initialized = status.success();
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
        if pending && initialized && self.shared.stop.load(Ordering::Acquire) == 0 {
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
            if self.shared.stop.load(Ordering::Acquire) == 0 {
                crate::runner_binding::mark_updated(parent)?;
                initialized = false;
            }
        }
        if self.shared.stop.load(Ordering::Acquire) == 0
            && (crate::dxvk_activation::needed(&self.plan.prefix, self.plan.dxvk.as_ref())
                || crate::dxvk_activation::vkd3d_needed(
                    &self.plan.prefix,
                    self.plan.vkd3d.as_ref(),
                ))
        {
            if initialized {
                let status = self.stage(&self.plan.wait, "prefix-ready")?;
                if !status.success() {
                    return Err(CellarError::new(
                        "prefix_wait_failed",
                        format!("Wine initialization wait: {status}"),
                    ));
                }
            }
            if self.shared.stop.load(Ordering::Acquire) == 0 {
                crate::dxvk_activation::apply(&self.plan.prefix, self.plan.dxvk.as_ref())?;
                crate::dxvk_activation::apply_vkd3d(&self.plan.prefix, self.plan.vkd3d.as_ref())?;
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
    if shared.snapshot().state != SessionState::Running || shared.stop.load(Ordering::Acquire) != 0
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
