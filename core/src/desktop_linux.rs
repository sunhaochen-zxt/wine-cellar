// SPDX-License-Identifier: GPL-3.0-only
//! Explicit local desktop entry export. No shell, global associations or defaults.
use crate::domain::{CellarError, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

fn err(message: impl Into<String>) -> CellarError {
    CellarError::new("desktop_entry", message)
}

fn value(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
        .replace(' ', "\\s")
}

/// Freedesktop Exec has two escaping layers (string value and quoted argv).
/// A percent character is a literal only after doubling the field code.
fn exec_arg(s: &str) -> Result<String> {
    if s.is_empty() || s.chars().any(char::is_control) {
        return Err(err(
            "Desktop executable paths cannot contain control characters",
        ));
    }
    let mut quoted = String::from("\"");
    for c in s.chars() {
        match c {
            '%' => quoted.push_str("%%"),
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    Ok(quoted.replace('\\', "\\\\"))
}
fn utf8(p: &Path) -> Result<&str> {
    p.to_str().ok_or_else(|| err("Desktop path must be UTF-8"))
}

fn applications_path() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/share"))
        })
        .ok_or_else(|| err("No absolute user applications directory"))?;
    Ok(base.join("applications"))
}
fn applications_dir() -> Result<PathBuf> {
    let dir = applications_path()?;
    fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    if fs::metadata(&dir)?.uid() != unsafe { libc::geteuid() } {
        return Err(err("Applications directory is not owned by this user"));
    }
    Ok(dir)
}
fn identifier(root: &Path, application_id: Option<&str>) -> Result<String> {
    if let Some(id) = application_id
        && (id.is_empty()
            || id.len() > 256
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    {
        return Err(err("Invalid application shortcut ID"));
    }
    // Include the data-root identity so independent test stores cannot collide.
    let hash = Sha256::digest(format!(
        "{}\0{}",
        utf8(root)?,
        application_id.unwrap_or("manager")
    ));
    Ok(format!(
        "io.github.sunhaochen_zxt.wine_cellar.entry_{:x}",
        hash
    ))
}
fn contents(root: &Path, core: &Path, id: Option<&str>, name: &str) -> Result<(String, String)> {
    let key = identifier(root, id)?;
    let exec = if let Some(id) = id {
        [utf8(core)?, "--cli", "--data-dir", utf8(root)?, "run", id]
            .iter()
            .map(|arg| exec_arg(arg))
            .collect::<Result<Vec<_>>>()?
            .join(" ")
    } else {
        let gui = core.with_file_name("wine_cellar");
        if !gui.is_file() {
            return Err(err("The Linux manager executable must be next to the core"));
        }
        // %f is the sole deliberate field code, supplied as one local filename.
        format!(
            "{} --data-dir {} --open-file %f",
            exec_arg(utf8(&gui)?)?,
            exec_arg(utf8(root)?)?
        )
    };
    let mime = if id.is_none() {
        "MimeType=application/x-ms-dos-executable;application/x-msdownload;application/vnd.microsoft.portable-executable;application/x-msi;\n"
    } else {
        ""
    };
    let marker = format!("X-WineCellar-Entry={key}");
    let text = format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={exec}\nIcon=application-x-executable\nTerminal=false\nCategories=Utility;\n{mime}{marker}\n",
        value(name)
    );
    Ok((key, text))
}
pub fn add(root: &Path, core: &Path, id: Option<&str>, name: &str) -> Result<PathBuf> {
    let dir = applications_dir()?;
    let (key, text) = contents(root, core, id, name)?;
    let path = dir.join(format!("{key}.desktop"));
    // Never overwrite an existing entry (including a user's edited copy).
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(&path).map_err(|e| {
        err(format!(
            "Cannot create {}: {}. Existing entries are not overwritten.",
            path.display(),
            e.error
        ))
    })?;
    fs::File::open(dir)?.sync_all()?;
    Ok(path)
}
/// Only existing entries generated for this exact library and app ID qualify.
pub(crate) fn cleanup_entry(root: &Path, id: Option<&str>) -> Result<Option<PathBuf>> {
    let dir = applications_path()?;
    if !dir.exists() {
        return Ok(None);
    }
    let dir = dir.canonicalize()?;
    if fs::metadata(&dir)?.uid() != unsafe { libc::geteuid() } {
        return Err(err("Applications directory is not owned by this user"));
    }
    let key = identifier(root, id)?;
    let path = dir.join(format!("{key}.desktop"));
    let mut f = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
    {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
        Ok(f) => f,
    };
    let m = f.metadata()?;
    if !m.is_file() || m.uid() != unsafe { libc::geteuid() } || m.len() > 65536 {
        return Err(err("Not an owned Wine Cellar desktop entry"));
    }
    let mut text = String::new();
    (&mut f).take(65537).read_to_string(&mut text)?;
    if !text
        .lines()
        .any(|line| line == format!("X-WineCellar-Entry={key}"))
    {
        return Err(err("Not a Wine Cellar desktop entry"));
    }
    Ok(Some(path))
}
pub(crate) fn remove_if_owned(root: &Path, id: Option<&str>) -> Result<()> {
    if cleanup_entry(root, id)?.is_some() {
        remove(root, id)?;
    }
    Ok(())
}

pub fn remove(root: &Path, id: Option<&str>) -> Result<PathBuf> {
    let dir = applications_dir()?;
    let key = identifier(root, id)?;
    let path = dir.join(format!("{key}.desktop"));
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } || meta.len() > 65536 {
        return Err(err("Not an owned Wine Cellar desktop entry"));
    }
    let mut text = String::new();
    (&mut file).take(65537).read_to_string(&mut text)?;
    if !text
        .lines()
        .any(|line| line == format!("X-WineCellar-Entry={key}"))
    {
        return Err(err("Not a Wine Cellar desktop entry"));
    }
    let current = fs::symlink_metadata(&path)?;
    if current.dev() != meta.dev() || current.ino() != meta.ino() {
        return Err(err("Desktop entry changed during removal"));
    }
    fs::remove_file(&path)?;
    fs::File::open(dir)?.sync_all()?;
    Ok(path)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exec_and_metadata_escaping() {
        assert_eq!(exec_arg("/tmp/a b%f").unwrap(), "\"/tmp/a b%%f\"");
        assert_eq!(exec_arg("/tmp/a\\b").unwrap(), "\"/tmp/a\\\\\\\\b\"");
        assert!(exec_arg("/tmp/a\nb").is_err());
        assert_eq!(value("a\n[Desktop Entry]"), "a\\n[Desktop\\sEntry]");
        assert!(identifier(Path::new("/demo"), Some("../escape")).is_err());
        let (key, entry) = contents(
            Path::new("/data path"),
            Path::new("/app/core"),
            Some("app-123"),
            "a\nExec=bad",
        )
        .unwrap();
        assert!(entry.contains("Name=a\\nExec=bad\n"));
        assert!(entry.contains(
            "Exec=\"/app/core\" \"--cli\" \"--data-dir\" \"/data path\" \"run\" \"app-123\""
        ));
        assert!(entry.contains(&format!("X-WineCellar-Entry={key}")));
    }
}
