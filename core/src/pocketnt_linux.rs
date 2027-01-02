// SPDX-License-Identifier: GPL-3.0-only
//! Independent PocketNT engine. No Windows binaries, Wine prefix writes, or
//! PocketNT source vendoring. The official desktop owns setup/license prompts.
use crate::domain::{CellarError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    os::unix::fs::OpenOptionsExt,
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
const VERSION: &str = "0.6.3";
const VERSION_URL: &str = "https://github.com/everettjf/PocketNT/releases/download/v0.6.3/";
#[derive(Clone, Copy)]
struct Release {
    arch: &'static str,
    sha: &'static str,
    size: u64,
}
fn release() -> Result<Release> {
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
fn error(code: &str, msg: &str) -> CellarError {
    CellarError::new(code, msg)
}
fn regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
}
fn directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}
fn mkdir(path: &Path) -> Result<()> {
    if !path.exists() {
        fs::create_dir_all(path)?;
    }
    if !directory(path) {
        return Err(error("unsafe_path", "Expected a real directory"));
    }
    Ok(())
}
fn pages_ok() -> bool {
    (unsafe { libc::sysconf(libc::_SC_PAGESIZE) }) == 4096
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PocketBottle {
    pub id: String,
    pub name: String,
    pub engine: String,
}
#[derive(Serialize)]
pub struct PocketStatus {
    pub bottle: PocketBottle,
    pub rootfs: String,
    pub initialized: bool,
    pub running: bool,
    pub exit_code: Option<i32>,
}
#[derive(Serialize)]
pub struct PocketOverview {
    pub version: &'static str,
    pub architecture: &'static str,
    pub installed: bool,
    pub page_size_supported: bool,
    pub download_url: String,
    pub bottles: Vec<PocketStatus>,
}
#[derive(Clone, Copy)]
enum LaunchMode {
    Desktop,
    Console,
}
struct Running {
    child: Child,
}
#[derive(Default)]
struct State {
    running: HashMap<String, Running>,
    exited: HashMap<String, Option<i32>>,
}
pub struct PocketNt {
    root: PathBuf,
    state: Mutex<State>,
}
impl PocketNt {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root: root.join("pocketnt"),
            state: Mutex::new(State::default()),
        }
    }
    fn ensure(&self) -> Result<()> {
        mkdir(&self.root)?;
        mkdir(&self.root.join("bottles"))?;
        mkdir(&self.root.join("runners"))?;
        Ok(())
    }
    fn runner(&self) -> Result<PathBuf> {
        Ok(self
            .root
            .join("runners")
            .join(format!("{VERSION}-{}", release()?.arch)))
    }
    fn installed(&self) -> bool {
        self.runner().is_ok_and(|r| {
            directory(&r)
                && regular(&r.join("pocketnt"))
                && regular(&r.join("pocketnt-desktop"))
                && regular(&r.join("setup.sh"))
                && regular(&r.join(".cellar-verified"))
        })
    }
    fn path(&self, id: &str) -> Result<PathBuf> {
        if !id.starts_with("pnt-")
            || id.len() > 64
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(error("invalid_bottle", "Invalid PocketNT Bottle ID"));
        }
        let p = self.root.join("bottles").join(id);
        if !directory(&p) || !regular(&p.join("bottle.json")) {
            return Err(error("not_found", "PocketNT Bottle not found"));
        }
        Ok(p)
    }
    fn read_bottle(&self, id: &str) -> Result<PocketBottle> {
        let p = self.path(id)?;
        let b: PocketBottle = serde_json::from_slice(&fs::read(p.join("bottle.json"))?)?;
        if b.id != id || b.engine != "pocketnt" {
            return Err(error(
                "wrong_engine",
                "PocketNT Bottle engine binding is invalid",
            ));
        }
        Ok(b)
    }
    fn reap(s: &mut State) {
        let mut done = vec![];
        for (id, r) in &mut s.running {
            if let Ok(Some(x)) = r.child.try_wait() {
                done.push((id.clone(), x.code()));
            }
        }
        for (id, code) in done {
            s.running.remove(&id);
            s.exited.insert(id, code);
        }
    }
    pub fn active(&self) -> bool {
        self.state.lock().is_ok_and(|mut s| {
            Self::reap(&mut s);
            !s.running.is_empty()
        })
    }
    pub fn overview(&self) -> Result<PocketOverview> {
        self.ensure()?;
        let release = release()?;
        let mut s = self
            .state
            .lock()
            .map_err(|_| error("internal", "PocketNT state lock unavailable"))?;
        Self::reap(&mut s);
        let mut bottles = Vec::new();
        for ent in fs::read_dir(self.root.join("bottles"))? {
            let ent = ent?;
            let Some(id) = ent.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if !id.starts_with("pnt-") || !directory(&ent.path()) {
                continue;
            }
            let b = self.read_bottle(&id)?;
            let root = ent.path().join("rootfs");
            bottles.push(PocketStatus {
                bottle: b,
                rootfs: root.to_string_lossy().into_owned(),
                initialized: regular(&root.join("Windows/System32/ntdll.dll")),
                running: s.running.contains_key(&id),
                exit_code: s.exited.get(&id).copied().flatten(),
            });
        }
        bottles.sort_by(|a, b| a.bottle.id.cmp(&b.bottle.id));
        Ok(PocketOverview {
            version: VERSION,
            architecture: release.arch,
            installed: self.installed(),
            page_size_supported: pages_ok(),
            download_url: format!(
                "{VERSION_URL}PocketNT-{VERSION}-linux-{}.tar.gz",
                release.arch
            ),
            bottles,
        })
    }
    pub fn create(&self, name: &str) -> Result<PocketBottle> {
        self.ensure()?;
        let name = name.trim();
        if name.is_empty() || name.len() > 120 || name.chars().any(char::is_control) {
            return Err(error(
                "invalid_name",
                "Name must be 1–120 bytes and contain no control characters",
            ));
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| error("clock", "Clock unavailable"))?
            .as_nanos();
        let id = format!("pnt-{stamp:032x}");
        let dir = self.root.join("bottles").join(&id);
        fs::create_dir(&dir)?;
        let bottle = PocketBottle {
            id,
            name: name.into(),
            engine: "pocketnt".into(),
        };
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true).mode(0o600);
        serde_json::to_writer_pretty(opts.open(dir.join("bottle.json"))?, &bottle)?;
        mkdir(&dir.join("state"))?;
        Ok(bottle)
    }
    pub fn install(&self, local: Option<&str>) -> Result<()> {
        self.ensure()?;
        let _s = self
            .state
            .lock()
            .map_err(|_| error("internal", "PocketNT state lock unavailable"))?;
        if self.installed() {
            return Ok(());
        }
        let r = release()?;
        let target = self.runner()?;
        if target.exists() {
            return Err(error(
                "incomplete_install",
                "An unverified runner directory exists; refusing to overwrite",
            ));
        }
        let stage = tempfile::Builder::new()
            .prefix(".install-")
            .tempdir_in(self.root.join("runners"))?;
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
    pub fn launch(&self, id: &str, mode: &str, exe: Option<&str>, args: &[String]) -> Result<()> {
        self.ensure()?;
        self.read_bottle(id)?;
        if !pages_ok() {
            return Err(error(
                "unsupported_pages",
                "PocketNT requires 4 KiB memory pages",
            ));
        }
        if !self.installed() {
            return Err(error("runner_missing", "Install PocketNT first"));
        }
        let mode = match mode {
            "desktop" => LaunchMode::Desktop,
            "console" => LaunchMode::Console,
            _ => return Err(error("invalid_mode", "Unknown launch mode")),
        };
        let mut s = self
            .state
            .lock()
            .map_err(|_| error("internal", "PocketNT state lock unavailable"))?;
        Self::reap(&mut s);
        if s.running.contains_key(id) {
            return Err(error(
                "already_running",
                "Close the existing PocketNT window/session first",
            ));
        }
        let dir = self.path(id)?;
        let root = dir.join("rootfs");
        if root.exists() && !directory(&root) {
            return Err(error("unsafe_path", "Invalid Windows root directory"));
        }
        let mut c = Command::new(self.runner()?.join(match mode {
            LaunchMode::Desktop => "pocketnt-desktop",
            LaunchMode::Console => "pocketnt",
        }));
        c.arg("--root").arg(&root);
        if matches!(mode, LaunchMode::Console) {
            if !regular(&root.join("Windows/System32/ntdll.dll")) {
                return Err(error(
                    "not_initialized",
                    "Open the desktop and complete upstream Windows setup first",
                ));
            }
            let ex = exe.ok_or_else(|| error("invalid_program", "Enter a console EXE"))?;
            if ex.is_empty() || ex.starts_with('-') || ex.contains('\0') {
                return Err(error("invalid_program", "Invalid program name"));
            }
            c.arg(ex).args(args);
        } else {
            if !args.is_empty() {
                return Err(error(
                    "invalid_arguments",
                    "Desktop launcher does not accept program arguments",
                ));
            }
            if let Some(ex) = exe {
                let ex = Path::new(ex);
                if !ex.is_absolute() || !regular(ex) {
                    return Err(error(
                        "invalid_program",
                        "Select an absolute local EXE path",
                    ));
                }
                c.arg(ex.canonicalize()?);
            }
        }
        let log = dir.join("launch.log");
        let out = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(&log)?;
        // Keep upstream's settings and diagnostic log local to this Bottle.
        let state = dir.join("state");
        mkdir(&state)?;
        c.current_dir(&dir)
            .env("XDG_STATE_HOME", &state)
            .env_remove("POCKETNT_APP_TEST")
            .env_remove("POCKETNT_ROOT")
            .stdin(Stdio::null())
            .stdout(Stdio::from(out.try_clone()?))
            .stderr(Stdio::from(out));
        let child = c.spawn()?;
        s.exited.remove(id);
        s.running.insert(id.to_string(), Running { child });
        Ok(())
    }
    pub fn logs(&self, id: &str) -> Result<String> {
        self.read_bottle(id)?;
        let base = self.path(id)?;
        let mut out = String::new();
        for n in ["launch.log", "state/pocketnt/kernel.log"] {
            let path = base.join(n);
            if !regular(&path) {
                continue;
            }
            let mut f = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)?;
            let length = f.metadata()?.len();
            f.seek(SeekFrom::Start(length.saturating_sub(48 * 1024)))?;
            let mut b = Vec::new();
            f.take(48 * 1024).read_to_end(&mut b)?;
            out.push_str(&format!("--- {n} ---\n{}\n", String::from_utf8_lossy(&b)));
        }
        Ok(out)
    }
}
