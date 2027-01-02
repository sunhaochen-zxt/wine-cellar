// SPDX-License-Identifier: GPL-3.0-only
//! Small read-only probe of the compositor's public Wayland registry.
//! Does not bind an optional interface, modify windows or clipboard, reuse
//! WAYLAND_SOCKET, or change the selected Wine display backend.
use std::{
    io::{self, Read, Write},
    os::fd::FromRawFd,
    os::unix::{ffi::OsStrExt, net::UnixStream},
    path::PathBuf,
    time::{Duration, Instant},
};

const ICON: &str = "xdg_toplevel_icon_manager_v1";
const CLIPBOARD: &str = "zwlr_data_control_manager_v1";
const MAX_BYTES: usize = 256 * 1024;
const TIME: Duration = Duration::from_millis(450);
#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Registry {
    pub icons: bool,
    pub clipboard: bool,
}
fn ioerr() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid Wayland registry reply")
}
fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn consume(reg: &mut Registry, object: u32, opcode: u16, body: &[u8]) -> io::Result<bool> {
    if object == 1 && opcode == 0 {
        return Err(ioerr());
    }
    if object == 3 && opcode == 0 {
        if body.len() != 4 {
            return Err(ioerr());
        }
        return Ok(true);
    }
    if object == 2 && opcode == 0 {
        let len = word(body, 4).ok_or_else(ioerr)? as usize;
        if !(1..=256).contains(&len) {
            return Err(ioerr());
        }
        let name = body.get(8..8 + len).ok_or_else(ioerr)?;
        let padded = (len + 3) & !3;
        if name.last() != Some(&0) || body.len() != 8 + padded + 4 {
            return Err(ioerr());
        }
        let version = word(body, 8 + padded).ok_or_else(ioerr)?;
        if version > 0 {
            reg.icons |= &name[..len - 1] == ICON.as_bytes();
            reg.clipboard |= &name[..len - 1] == CLIPBOARD.as_bytes();
        }
    }
    Ok(false)
}
fn connect() -> io::Result<UnixStream> {
    // Never touch a compositor-provided inherited connection.
    if std::env::var_os("WAYLAND_SOCKET").is_some() {
        return Err(ioerr());
    }
    let display = std::env::var_os("WAYLAND_DISPLAY").ok_or_else(ioerr)?;
    let p = PathBuf::from(display);
    let p = if p.is_absolute() {
        p
    } else {
        if p.file_name() != Some(p.as_os_str()) {
            return Err(ioerr());
        }
        let root = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or_else(ioerr)?);
        if !root.is_absolute() {
            return Err(ioerr());
        }
        root.join(p)
    };
    let bytes = p.as_os_str().as_bytes();
    let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    if bytes.is_empty() || bytes.contains(&0) || bytes.len() >= address.sun_path.len() {
        return Err(ioerr());
    }
    address.sun_family = libc::AF_UNIX as _;
    for (dst, src) in address.sun_path.iter_mut().zip(bytes) {
        *dst = *src as libc::c_char;
    }
    let fd = unsafe {
        libc::socket(
            libc::AF_UNIX,
            libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            0,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let socket = unsafe { UnixStream::from_raw_fd(fd) };
    let len =
        (std::mem::offset_of!(libc::sockaddr_un, sun_path) + bytes.len() + 1) as libc::socklen_t;
    let rc = unsafe { libc::connect(fd, (&address as *const libc::sockaddr_un).cast(), len) };
    if rc != 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::EINPROGRESS) {
            return Err(error);
        }
        let mut poll = libc::pollfd {
            fd,
            events: libc::POLLOUT,
            revents: 0,
        };
        if unsafe { libc::poll(&mut poll, 1, TIME.as_millis() as i32) } != 1 {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Wayland connect timed out",
            ));
        }
        if let Some(error) = socket.take_error()? {
            return Err(error);
        }
    }
    socket.set_nonblocking(false)?;
    Ok(socket)
}
fn bounded_read(
    socket: &mut UnixStream,
    mut bytes: &mut [u8],
    deadline: Instant,
) -> io::Result<()> {
    while !bytes.is_empty() {
        let left = deadline
            .checked_duration_since(Instant::now())
            .filter(|t| !t.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Registry reply timeout"))?;
        socket.set_read_timeout(Some(left))?;
        let n = socket.read(bytes)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Wayland closed",
            ));
        }
        bytes = &mut bytes[n..];
    }
    Ok(())
}
pub(crate) fn probe() -> io::Result<Registry> {
    let mut socket = connect()?;
    socket.set_write_timeout(Some(TIME))?;
    // wl_display.get_registry(new_id=2); wl_display.sync(new_id=3).
    let request = [1u32, (12 << 16) | 1, 2, 1, (12 << 16), 3]
        .into_iter()
        .flat_map(u32::to_ne_bytes)
        .collect::<Vec<_>>();
    socket.write_all(&request)?;
    let deadline = Instant::now() + TIME;
    let mut used = 0;
    let mut reg = Registry::default();
    loop {
        let mut header = [0; 8];
        bounded_read(&mut socket, &mut header, deadline)?;
        let object = word(&header, 0).ok_or_else(ioerr)?;
        let wire = word(&header, 4).ok_or_else(ioerr)?;
        let size = (wire >> 16) as usize;
        if size < 8 || size % 4 != 0 || used + size > MAX_BYTES {
            return Err(ioerr());
        }
        used += size;
        let mut body = vec![0; size - 8];
        bounded_read(&mut socket, &mut body, deadline)?;
        if consume(&mut reg, object, wire as u16, &body)? {
            return Ok(reg);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn global(name: &str, version: u32) -> Vec<u8> {
        let mut out = vec![];
        out.extend(5u32.to_ne_bytes());
        out.extend(((name.len() + 1) as u32).to_ne_bytes());
        out.extend(name.as_bytes());
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out.extend(version.to_ne_bytes());
        out
    }
    #[test]
    fn exact_globals_and_sync_boundary() {
        let mut r = Registry::default();
        assert!(!consume(&mut r, 2, 0, &global("ext_data_control_manager_v1", 1)).unwrap());
        assert!(!r.clipboard);
        consume(&mut r, 2, 0, &global(ICON, 1)).unwrap();
        assert!(r.icons);
        consume(&mut r, 2, 0, &global(CLIPBOARD, 2)).unwrap();
        assert!(r.clipboard);
        assert!(consume(&mut r, 3, 0, &1u32.to_ne_bytes()).unwrap());
        assert!(consume(&mut r, 2, 0, &[0; 8]).is_err());
        assert!(consume(&mut r, 1, 0, &[]).is_err());
    }
}
