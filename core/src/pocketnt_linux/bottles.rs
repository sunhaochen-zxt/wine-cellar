// SPDX-License-Identifier: GPL-3.0-only
//! Immutable engine binding and independent rootfs ownership.
use super::fs::{directory, error, mkdir, regular};
use crate::{
    domain::Result,
    engines::{EngineKind, pocketnt::PocketBottle},
};
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) struct BottleStore {
    root: PathBuf,
}
pub(super) struct BottleLocation {
    pub bottle: PocketBottle,
    pub directory: PathBuf,
    pub identity: (u64, u64),
}
impl BottleLocation {
    pub fn rootfs(&self) -> PathBuf {
        self.directory.join("rootfs")
    }
    pub fn verify_identity(&self) -> Result<()> {
        let m = fs::symlink_metadata(&self.directory)?;
        if !m.is_dir()
            || m.uid() != unsafe { libc::geteuid() }
            || (m.dev(), m.ino()) != self.identity
        {
            return Err(error("unsafe_path", "PocketNT Bottle directory changed"));
        }
        Ok(())
    }
    pub fn initialized(&self) -> bool {
        let root = self.rootfs();
        directory(&root) && regular(&root.join("Windows/System32/ntdll.dll"))
    }
}
impl BottleStore {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.join("bottles"),
        }
    }
    fn ensure(&self) -> Result<()> {
        crate::snapshot_linux::plain_dir(self.library(), false)?;
        crate::snapshot_linux::plain_dir(self.root.parent().unwrap(), true)?;
        crate::snapshot_linux::plain_dir(&self.root, true)
    }
    pub fn get(&self, id: &str) -> Result<BottleLocation> {
        self.ensure()?;
        if !id.starts_with("pnt-")
            || id.len() > 64
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(error("invalid_bottle", "Invalid PocketNT Bottle ID"));
        }
        crate::deletion_linux::ensure_clear(self.library(), id)?;
        let path = self.root.join(id);
        if !directory(&path) || !regular(&path.join("bottle.json")) {
            return Err(error("not_found", "PocketNT Bottle not found"));
        }
        let m = fs::symlink_metadata(&path)?;
        if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } {
            return Err(error(
                "unsafe_path",
                "Expected an owned PocketNT Bottle directory",
            ));
        }
        let f = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path.join("bottle.json"))?;
        let fm = f.metadata()?;
        if !fm.is_file() || fm.uid() != unsafe { libc::geteuid() } || fm.len() > 64 * 1024 {
            return Err(error("unsafe_path", "Invalid PocketNT Bottle metadata"));
        }
        let mut bytes = Vec::new();
        f.take(64 * 1024 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > 64 * 1024 {
            return Err(error("unsafe_path", "PocketNT Bottle metadata too large"));
        }
        let bottle: PocketBottle = serde_json::from_slice(&bytes)?;
        if bottle.id != id || bottle.engine != EngineKind::PocketNt {
            return Err(error(
                "wrong_engine",
                "PocketNT Bottle engine binding is invalid",
            ));
        }
        let loc = BottleLocation {
            bottle,
            directory: path,
            identity: (m.dev(), m.ino()),
        };
        loc.verify_identity()?;
        Ok(loc)
    }
    pub fn list(&self) -> Result<Vec<BottleLocation>> {
        self.ensure()?;
        let mut bottles = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let Some(id) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if id.starts_with("pnt-") && directory(&entry.path()) {
                bottles.push(self.get(&id)?);
            }
        }
        bottles.sort_by(|a, b| a.bottle.id.cmp(&b.bottle.id));
        Ok(bottles)
    }
    fn library(&self) -> &Path {
        self.root.parent().unwrap().parent().unwrap()
    }
    pub fn delete(&self, original: &BottleLocation, confirmed_name: &str) -> Result<()> {
        // Re-read identity/name under the manager's launch lease. Deletion
        // uses the same durable staging mechanism as Wine; never follows
        // external links or discards nested mounts or portable backups.
        let id = &original.bottle.id;
        let loc = self.get(id)?;
        original.verify_identity()?;
        if loc.identity != original.identity {
            return Err(error(
                "unsafe_path",
                "PocketNT Bottle changed since confirmation",
            ));
        }
        if loc.bottle.name != confirmed_name {
            return Err(error(
                "confirmation_required",
                "The confirmed Bottle name does not match",
            ));
        }
        crate::deletion_linux::Stage::begin(self.library(), id, loc.directory, &loc.bottle.name)?
            .commit()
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
        let bottle = PocketBottle {
            id: format!("pnt-{stamp:032x}"),
            name: name.into(),
            engine: EngineKind::PocketNt,
        };
        crate::deletion_linux::ensure_clear(self.library(), &bottle.id)?;
        let destination = self.root.join(&bottle.id);
        let staged = tempfile::Builder::new()
            .prefix(".create-")
            .tempdir_in(&self.root)?;
        let f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(staged.path().join("bottle.json"))?;
        serde_json::to_writer_pretty(&f, &bottle)?;
        f.sync_all()?;
        mkdir(&staged.path().join("state"))?;
        // Only a fully prepared, valid record is visible to list/read.
        fs::rename(staged.path(), destination)?;
        Ok(bottle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_alpha_metadata_remains_compatible_and_engine_is_fixed() {
        let dir = tempfile::tempdir().unwrap();
        let store = BottleStore::new(&dir.path().join("pocketnt"));
        let one = store.create("One").unwrap();
        let two = store.create("Two").unwrap();
        assert_ne!(one.id, two.id);
        let loc = store.get(&one.id).unwrap();
        assert_ne!(loc.rootfs(), store.get(&two.id).unwrap().rootfs());
        assert!(!loc.rootfs().exists());
        let json: serde_json::Value =
            serde_json::from_slice(&fs::read(loc.directory.join("bottle.json")).unwrap()).unwrap();
        assert_eq!(json["engine"], "pocketnt");
        fs::write(
            loc.directory.join("bottle.json"),
            serde_json::to_vec(&serde_json::json!({"id":one.id,"name":"Old","engine":"pocketnt"}))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(store.get(&one.id).unwrap().bottle.name, "Old");
        fs::write(
            loc.directory.join("bottle.json"),
            serde_json::to_vec(&serde_json::json!({"id":one.id,"name":"Wrong","engine":"wine"}))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(store.get(&one.id).err().unwrap().code, "wrong_engine");
        assert_eq!(
            store.get("env-unsafe").err().unwrap().code,
            "invalid_bottle"
        );
    }
}
