// SPDX-License-Identifier: GPL-3.0-only
//! Immutable engine binding and independent rootfs ownership.
use super::fs::{directory, error, mkdir, regular};
use crate::{
    domain::Result,
    engines::{EngineKind, pocketnt::PocketBottle},
};
use std::{
    fs,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) struct BottleStore {
    root: PathBuf,
}
pub(super) struct BottleLocation {
    pub bottle: PocketBottle,
    pub directory: PathBuf,
}
impl BottleLocation {
    pub fn rootfs(&self) -> PathBuf {
        self.directory.join("rootfs")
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
        mkdir(self.root.parent().unwrap())?;
        mkdir(&self.root)
    }
    pub fn get(&self, id: &str) -> Result<BottleLocation> {
        self.ensure()?;
        if !id.starts_with("pnt-")
            || id.len() > 64
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(error("invalid_bottle", "Invalid PocketNT Bottle ID"));
        }
        let path = self.root.join(id);
        if !directory(&path) || !regular(&path.join("bottle.json")) {
            return Err(error("not_found", "PocketNT Bottle not found"));
        }
        let bottle: PocketBottle = serde_json::from_slice(&fs::read(path.join("bottle.json"))?)?;
        if bottle.id != id || bottle.engine != EngineKind::PocketNt {
            return Err(error(
                "wrong_engine",
                "PocketNT Bottle engine binding is invalid",
            ));
        }
        Ok(BottleLocation {
            bottle,
            directory: path,
        })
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
        let store = BottleStore::new(dir.path());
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
