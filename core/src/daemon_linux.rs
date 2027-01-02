// SPDX-License-Identifier: GPL-3.0-only
//! Per-user, per-data-directory private Unix socket. Never listens on TCP.
//! A short-lived stdio bridge lets Flutter reattach without changing its API.
use crate::{domain::*, platform_linux, protocol::Core};
use std::{
    fs::{self, OpenOptions, Permissions},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const MAX_LINE: u64 = 8 * 1024 * 1024;
const MAX_CLIENTS: usize = 8;
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

fn uid() -> u32 {
    unsafe { libc::geteuid() }
}
fn private_dir(root: &Path) -> Result<(PathBuf, PathBuf)> {
    fs::create_dir_all(root)?;
    let root = root.canonicalize()?;
    let dir = root.join(".ipc");
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    let meta = fs::symlink_metadata(&dir)?;
    if !meta.is_dir()
        || meta.file_type().is_symlink()
        || meta.uid() != uid()
        || meta.mode() & 0o077 != 0
    {
        return Err(CellarError::new(
            "unsafe_ipc_directory",
            "The control directory must be owned by this user and private (0700)",
        ));
    }
    Ok((root, dir))
}
fn peer_is_owner(stream: &UnixStream) -> bool {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut credentials as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    result == 0 && len as usize == std::mem::size_of::<libc::ucred>() && credentials.uid == uid()
}
fn read_line(reader: &mut impl BufRead, buffer: &mut Vec<u8>) -> io::Result<bool> {
    buffer.clear();
    let n = reader.take(MAX_LINE + 1).read_until(b'\n', buffer)?;
    if n == 0 {
        return Ok(false);
    }
    if n as u64 > MAX_LINE || buffer.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid or oversized IPC line",
        ));
    }
    Ok(true)
}

pub fn stdio(core: &Core, reader: &mut impl BufRead, writer: &mut impl Write) -> Result<()> {
    let mut line = Vec::new();
    while read_line(reader, &mut line)? {
        let input = std::str::from_utf8(&line)
            .map_err(|_| CellarError::new("invalid_request", "IPC requires UTF-8"))?;
        let response = core.handle(input);
        serde_json::to_writer(&mut *writer, &response)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    }
    Ok(())
}

pub fn serve(root: &Path) -> Result<()> {
    // This process serves only its local user. Ensure private new files.
    unsafe {
        libc::umask(0o077);
    }
    let (root, dir) = private_dir(root)?;
    let _ = crate::cleanup_linux::remember(&root);
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(dir.join("daemon.lock"))?;
    let metadata = lock.metadata()?;
    if !metadata.is_file() || metadata.uid() != uid() || metadata.mode() & 0o077 != 0 {
        return Err(CellarError::new("unsafe_ipc_lock", "Unsafe control lock"));
    }
    if lock.try_lock().is_err() {
        return Ok(());
    } // another daemon owns this root
    let socket = dir.join("core.sock");
    match fs::symlink_metadata(&socket) {
        Ok(meta) if meta.file_type().is_socket() && meta.uid() == uid() => {
            if UnixStream::connect(&socket).is_ok() {
                return Err(CellarError::new(
                    "ipc_socket_active",
                    "Another process owns the control socket",
                ));
            }
            fs::remove_file(&socket)?
        }
        Ok(_) => {
            return Err(CellarError::new(
                "unsafe_ipc_socket",
                "Control path is not an owned Unix socket",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    let listener = UnixListener::bind(&socket)?;
    struct SocketCleanup(PathBuf);
    impl Drop for SocketCleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let _cleanup = SocketCleanup(socket.clone());
    fs::set_permissions(socket, Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    let core = Arc::new(Core::persistent(platform_linux::services(root)));
    let clients = Arc::new(AtomicUsize::new(0));
    let mut idle = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _))
                if peer_is_owner(&stream) && clients.load(Ordering::Acquire) < MAX_CLIENTS =>
            {
                idle = Instant::now();
                clients.fetch_add(1, Ordering::AcqRel);
                let core = core.clone();
                let count = clients.clone();
                let spawned =
                    thread::Builder::new()
                        .name("cellar-control".into())
                        .spawn(move || {
                            struct Counter(Arc<AtomicUsize>);
                            impl Drop for Counter {
                                fn drop(&mut self) {
                                    self.0.fetch_sub(1, Ordering::AcqRel);
                                }
                            }
                            let _counter = Counter(count);
                            if let Ok(reader) = stream.try_clone() {
                                let _ = stdio(&core, &mut BufReader::new(reader), &mut &stream);
                            }
                        });
                if spawned.is_err() {
                    clients.fetch_sub(1, Ordering::AcqRel);
                }
            }
            Ok(_) => (), // fail closed, no authentication across users
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if clients.load(Ordering::Acquire) > 0 || core.active_sessions() {
                    idle = Instant::now();
                } else if idle.elapsed() > IDLE_TIMEOUT {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

fn connect(dir: &Path) -> Result<UnixStream> {
    let socket = dir.join("core.sock");
    let meta = fs::symlink_metadata(&socket)?;
    if !meta.file_type().is_socket() || meta.uid() != uid() || meta.mode() & 0o077 != 0 {
        return Err(CellarError::new(
            "unsafe_ipc_socket",
            "Control socket is not private and owned by this user",
        ));
    }
    let stream = UnixStream::connect(socket)?;
    if !peer_is_owner(&stream) {
        return Err(CellarError::new(
            "unsafe_ipc_peer",
            "Unexpected control socket peer",
        ));
    }
    Ok(stream)
}

pub(crate) fn control_stream(root: &Path) -> Result<UnixStream> {
    let (root, dir) = private_dir(root)?;
    let stream = match connect(&dir) {
        Ok(stream) => stream,
        Err(error) if error.code == "io_error" => {
            let mut daemon = Command::new(std::env::current_exe()?)
                .arg("--serve")
                .arg("--data-dir")
                .arg(root)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()?;
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                match connect(&dir) {
                    Ok(stream) => break stream,
                    Err(e) if e.code != "io_error" => return Err(e),
                    Err(_) => (),
                }
                if Instant::now() >= deadline {
                    let status = daemon
                        .try_wait()
                        .ok()
                        .flatten()
                        .map_or("unknown".into(), |s| s.to_string());
                    return Err(CellarError::new(
                        "daemon_unavailable",
                        format!("Private Linux control socket unavailable (daemon: {status})"),
                    ));
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
        Err(error) => return Err(error),
    };
    Ok(stream)
}

pub fn bridge(root: &Path) -> Result<()> {
    let mut stream = control_stream(root)?;
    let mut response_reader = BufReader::new(stream.try_clone()?);
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut writer = io::stdout().lock();
    let (mut request, mut response) = (Vec::new(), Vec::new());
    // The protocol is one response per request; serialize bridge I/O without
    // needing a socket-capable Flutter transport on other platforms.
    while read_line(&mut reader, &mut request)? {
        stream.write_all(&request)?;
        if !read_line(&mut response_reader, &mut response)? {
            return Err(CellarError::new(
                "daemon_disconnected",
                "Session manager disconnected",
            ));
        }
        writer.write_all(&response)?;
        writer.flush()?;
    }
    Ok(())
}
