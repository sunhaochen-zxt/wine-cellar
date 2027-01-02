// SPDX-License-Identifier: GPL-3.0-only
//! Pinned official release catalog and atomic installation, independent of sessions.
use super::fs::{directory, error, mkdir, regular};
use crate::domain::Result;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, TryLockError},
};
pub(super) const VERSION: &str = "0.6.3";
const VERSION_URL: &str = "https://github.com/everettjf/PocketNT/releases/download/v0.6.3/";
#[derive(Clone, Copy)]
pub(super) struct Release {
    pub arch: &'static str,
    sha: &'static str,
    size: u64,
}
pub(super) fn release() -> Result<Release> {
    match std::env::consts::ARCH {
        "x86_64" => Ok(Release {
            arch: "x64",
            sha: "7bd7d6b136b44fee0aecdcfe5130b8aa8f7c6b1c39e5bd967eb601bc9ef563db",
            size: 8555326,
        }),
        "aarch64" => Ok(Release {
            arch: "arm64",
            sha: "6d4dc66590bcb3921bdfaf3ff87a89761b44e7e0ea39c3590d59e199fa2acd79",
            size: 9584334,
        }),
        _ => Err(error(
            "unsupported_arch",
            "PocketNT supports Linux x86-64 and ARM64",
        )),
    }
}

pub(super) struct RunnerStore {
    root: PathBuf,
    install_mutex: Mutex<()>,
}
impl RunnerStore {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.join("runners"),
            install_mutex: Mutex::new(()),
        }
    }
    fn ensure(&self) -> Result<()> {
        mkdir(self.root.parent().unwrap())?;
        mkdir(&self.root)
    }
    pub fn active(&self) -> bool {
        matches!(self.install_mutex.try_lock(), Err(TryLockError::WouldBlock))
    }
    pub fn runner(&self) -> Result<PathBuf> {
        self.ensure()?;
        Ok(self.root.join(format!("{VERSION}-{}", release()?.arch)))
    }
    pub fn installed(&self) -> bool {
        self.runner().is_ok_and(|r| {
            directory(&r)
                && regular(&r.join("pocketnt"))
                && regular(&r.join("pocketnt-desktop"))
                && regular(&r.join("setup.sh"))
                && regular(&r.join(".cellar-verified"))
                && release().is_ok_and(|rel| {
                    fs::read_to_string(r.join(".cellar-verified")).is_ok_and(|s| s == rel.sha)
                })
        })
    }
    pub fn url(&self) -> Result<String> {
        Ok(format!(
            "{VERSION_URL}PocketNT-{VERSION}-linux-{}.tar.gz",
            release()?.arch
        ))
    }
    pub fn install(&self, local: Option<&str>) -> Result<()> {
        self.ensure()?;
        let _install = self
            .install_mutex
            .lock()
            .map_err(|_| error("internal", "PocketNT installer lock unavailable"))?;
        // Serialize publication across independent local core processes too.
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.root.join(".install.lock"))?;
        lock.lock()?;
        if self.installed() {
            return Ok(());
        }
        let r = release()?;
        let target = self.runner()?;
        if fs::symlink_metadata(&target).is_ok() {
            return Err(error(
                "incomplete_install",
                "An unverified runner directory exists; refusing to overwrite",
            ));
        }
        let stage = tempfile::Builder::new()
            .prefix(".install-")
            .tempdir_in(&self.root)?;
        let archive = stage.path().join("runtime.tar.gz");
        if let Some(local) = local {
            let local = Path::new(local);
            if !local.is_absolute() || !regular(local) || fs::metadata(local)?.len() != r.size {
                return Err(error(
                    "bad_archive",
                    "Select the exact official local PocketNT archive",
                ));
            }
            fs::copy(local, &archive)?;
        } else {
            let url = format!("{VERSION_URL}PocketNT-{VERSION}-linux-{}.tar.gz", r.arch);
            let status = Command::new("curl")
                .args([
                    "--fail",
                    "--location",
                    "--silent",
                    "--show-error",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--connect-timeout",
                    "12",
                    "--max-time",
                    "75",
                    "--max-filesize",
                    &r.size.to_string(),
                    "--output",
                ])
                .arg(&archive)
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()?;
            if !status.success() {
                return Err(error(
                    "download_failed",
                    "PocketNT download failed; retry or import the official archive",
                ));
            }
        }
        if fs::metadata(&archive)?.len() != r.size {
            return Err(error("bad_archive", "PocketNT archive length mismatch"));
        }
        let mut f = File::open(&archive)?;
        let mut hasher = Sha256::new();
        std::io::copy(&mut f, &mut hasher)?;
        if format!("{:x}", hasher.finalize()) != r.sha {
            return Err(error("hash_mismatch", "PocketNT archive SHA-256 mismatch"));
        }
        let pkg = stage.path().join(format!("PocketNT-linux-{}", r.arch));
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(File::open(&archive)?));
        for entry in tar.entries()? {
            let mut entry = entry?;
            let path = entry.path()?.into_owned();
            if path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
                || !path.starts_with(pkg.file_name().unwrap())
            {
                return Err(error("bad_archive", "Unexpected archive path"));
            }
            let ty = entry.header().entry_type();
            if ty.is_symlink() {
                if path != PathBuf::from(pkg.file_name().unwrap()).join("pntsound")
                    || entry.link_name()?.as_deref() != Some(Path::new("pocketnt-desktop"))
                {
                    return Err(error("bad_archive", "Unexpected archive link"));
                }
            } else if !ty.is_file() && !ty.is_dir() {
                return Err(error("bad_archive", "Unexpected archive entry"));
            }
            if !entry.unpack_in(stage.path())? {
                return Err(error("bad_archive", "Archive entry escaped stage"));
            }
        }
        for f in [
            "pocketnt",
            "pocketnt-desktop",
            "pntsetup",
            "setup.sh",
            "version",
            "windows-images.txt",
        ] {
            if !regular(&pkg.join(f)) {
                return Err(error("bad_archive", "Official release files missing"));
            }
        }
        fs::write(pkg.join(".cellar-verified"), r.sha)?;
        fs::rename(pkg, target)?;
        Ok(())
    }
}
