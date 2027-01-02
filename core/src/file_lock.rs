// SPDX-License-Identifier: GPL-3.0-only
//! OS advisory locks with explicit Unix flock, including Android on Rust
//! toolchains whose std::fs::File::lock reports Unsupported.
use std::{fs::File, io};

#[cfg(unix)]
fn flock(file: &File, operation: libc::c_int) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    loop {
        // SAFETY: the borrowed File owns a valid descriptor throughout the call.
        if unsafe { libc::flock(file.as_raw_fd(), operation) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(crate) fn exclusive(file: &File) -> io::Result<()> {
    #[cfg(unix)]
    {
        flock(file, libc::LOCK_EX)
    }
    #[cfg(not(unix))]
    {
        file.lock()
    }
}

#[cfg(unix)]
pub(crate) fn try_exclusive(file: &File) -> io::Result<()> {
    flock(file, libc::LOCK_EX | libc::LOCK_NB)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs::OpenOptions, sync::mpsc, thread, time::Duration};

    #[test]
    fn unix_flock_serializes_independent_descriptors_and_releases_on_close() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        let open = || {
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(temp.path())
                .unwrap()
        };
        let first = open();
        let second = open();
        let third = open();
        exclusive(&first).unwrap();
        assert_eq!(
            try_exclusive(&second).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        let (entered_tx, entered_rx) = mpsc::channel();
        let (locked_tx, locked_rx) = mpsc::channel();
        let task = thread::spawn(move || {
            entered_tx.send(()).unwrap();
            exclusive(&third).unwrap();
            locked_tx.send(()).unwrap();
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(locked_rx.recv_timeout(Duration::from_millis(100)).is_err());
        drop(first);
        locked_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        task.join().unwrap();
        try_exclusive(&second).unwrap();
    }
}
