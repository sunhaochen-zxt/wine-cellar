// SPDX-License-Identifier: GPL-3.0-only
//! The caller holds the exclusive prefix lease and has verified Wine is stopped.
use crate::{
    domain::{CellarError, Result},
    prefix_config::*,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, symlink},
    path::{Path, PathBuf},
};

const MAX_FONT: u64 = 64 * 1024 * 1024;
fn error(code: &str, message: impl Into<String>) -> CellarError {
    CellarError::new(code, message)
}
fn plain_dir(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
        return Err(error(
            "unsafe_prefix",
            "Expected an initialized ordinary Wine prefix directory; open Wine first",
        ));
    }
    Ok(())
}
fn regular(path: &Path) -> Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !f.metadata()?.is_file() {
        return Err(error(
            "unsafe_prefix",
            "Expected a regular file without symbolic links",
        ));
    }
    Ok(f)
}
fn drives_path(prefix: &Path) -> Result<PathBuf> {
    plain_dir(prefix)?;
    for name in ["system.reg", "user.reg"] {
        regular(&prefix.join(name))?;
    }
    let p = prefix.join("dosdevices");
    plain_dir(&p)?;
    Ok(p)
}
fn case_directory(parent: &Path, name: &str) -> Result<PathBuf> {
    let mut found = vec![];
    for entry in fs::read_dir(parent)? {
        let e = entry?;
        if e.file_name()
            .to_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
        {
            found.push(e.path());
        }
    }
    if found.len() != 1 {
        return Err(error(
            "unsafe_prefix",
            format!("Expected one ordinary {name} directory"),
        ));
    }
    let p = found.pop().unwrap();
    plain_dir(&p)?;
    Ok(p)
}
fn fonts_path(prefix: &Path) -> Result<PathBuf> {
    let c = prefix.join("drive_c");
    plain_dir(&c)?;
    case_directory(&case_directory(&c, "windows")?, "fonts")
}
fn letter(input: &str) -> Result<char> {
    if input.len() != 1 || !input.as_bytes()[0].is_ascii_alphabetic() {
        return Err(error("invalid_drive", "Select a single drive letter D–Y"));
    }
    let c = input.to_ascii_lowercase().chars().next().unwrap();
    if !('d'..='y').contains(&c) {
        return Err(error(
            "invalid_drive",
            "A, B, C and Z remain reserved; select D–Y",
        ));
    }
    Ok(c)
}
fn drive_slots(dir: &Path, c: char) -> Result<Vec<PathBuf>> {
    let mut found = vec![];
    for e in fs::read_dir(dir)? {
        let e = e?;
        if let Some(name) = e.file_name().to_str() {
            let lower = name.to_ascii_lowercase();
            if lower == format!("{c}:") || lower == format!("{c}::") {
                found.push(e.path());
            }
        }
    }
    Ok(found)
}
fn map_drive(dir: &Path, input: &str, path: &str) -> Result<()> {
    let c = letter(input)?;
    if !drive_slots(dir, c)?.is_empty() {
        return Err(error(
            "drive_exists",
            "Drive letter is already mapped; remove it explicitly first",
        ));
    }
    let p = Path::new(path);
    if !p.is_absolute() || path.len() > 4096 || path.contains('\0') {
        return Err(error("invalid_drive", "Choose an absolute host directory"));
    }
    let p = p.canonicalize()?;
    if !p.is_dir() {
        return Err(error(
            "invalid_drive",
            "Drive target must be an existing host directory",
        ));
    }
    symlink(p, dir.join(format!("{c}:")))?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
fn remove_drive(dir: &Path, input: &str) -> Result<()> {
    let c = letter(input)?;
    let slots = drive_slots(dir, c)?;
    if slots.len() != 1
        || slots[0]
            .file_name()
            .and_then(|v| v.to_str())
            .is_none_or(|v| !v.eq_ignore_ascii_case(&format!("{c}:")))
        || !fs::symlink_metadata(&slots[0])?.file_type().is_symlink()
    {
        return Err(error(
            "invalid_drive",
            "Only one ordinary drive symlink can be removed; raw devices and non-links are not changed",
        ));
    }
    fs::remove_file(&slots[0])?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
fn managed_font(name: &str) -> Option<(&str, &str)> {
    if name.len() > 240
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    {
        return None;
    }
    let rest = name.strip_prefix("cellar-font-")?;
    let (sha, stem) = rest.split_once('-')?;
    if sha.len() != 64
        || !sha
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || stem.is_empty()
    {
        return None;
    }
    let ext = stem.rsplit_once('.')?.1;
    if !matches!(ext, "ttf" | "otf" | "ttc") {
        return None;
    }
    Some((sha, stem))
}
fn font_bytes(path: &Path) -> Result<Vec<u8>> {
    let mut f = regular(path)?;
    let before = f.metadata()?;
    if before.len() < 12 || before.len() > MAX_FONT {
        return Err(error(
            "invalid_font",
            "Font must be a nonempty TTF, OTF or TTC of at most 64 MiB",
        ));
    }
    let mut b = vec![];
    (&mut f).take(MAX_FONT + 1).read_to_end(&mut b)?;
    if b.len() as u64 != before.len() || f.metadata()?.len() != before.len() {
        return Err(error("invalid_font", "Font changed during reading"));
    }
    if !matches!(&b[..4], b"\x00\x01\x00\x00" | b"OTTO" | b"ttcf" | b"true") {
        return Err(error(
            "invalid_font",
            "Unrecognized font container signature",
        ));
    }
    Ok(b)
}
fn install_font(dir: &Path, source: &str) -> Result<()> {
    let source = Path::new(source);
    if !source.is_absolute() {
        return Err(error("invalid_font", "Choose an absolute font file path"));
    }
    let name = source
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| error("invalid_font", "Font filename must be UTF-8"))?;
    let (stem, ext) = name
        .rsplit_once('.')
        .ok_or_else(|| error("invalid_font", "Choose TTF, OTF or TTC"))?;
    let ext = ext.to_ascii_lowercase();
    if !matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
        return Err(error("invalid_font", "Choose TTF, OTF or TTC"));
    }
    let b = font_bytes(source)?;
    let safe: String = stem
        .chars()
        .take(100)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let sha = format!("{:x}", Sha256::digest(&b));
    let dest = dir.join(format!("cellar-font-{sha}-{safe}.{ext}"));
    if fs::symlink_metadata(&dest).is_ok() {
        return Err(error(
            "font_exists",
            "This font file is already imported or the destination exists",
        ));
    }
    let mut tmp = tempfile::Builder::new()
        .prefix(".cellar-font-")
        .tempfile_in(dir)?;
    tmp.write_all(&b)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(&dest)
        .map_err(|e| error("font_install_failed", e.to_string()))?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
fn remove_font(dir: &Path, name: &str) -> Result<()> {
    let (expected, _) = managed_font(name).ok_or_else(|| {
        error(
            "invalid_font",
            "Only explicitly imported Cellar font files may be removed",
        )
    })?;
    let p = dir.join(name);
    let b = font_bytes(&p)?;
    if format!("{:x}", Sha256::digest(&b)) != expected {
        return Err(error(
            "font_modified",
            "Imported font changed; refusing to delete it",
        ));
    }
    fs::remove_file(p)?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
pub(crate) fn initialized(prefix: &Path) -> Result<()> {
    drives_path(prefix)?;
    fonts_path(prefix)?;
    Ok(())
}
pub(crate) fn apply(prefix: &Path, op: &PrefixConfigOperation) -> Result<PrefixConfiguration> {
    let drives = drives_path(prefix)?;
    let fonts = fonts_path(prefix)?;
    match op {
        PrefixConfigOperation::Inspect {} => (),
        PrefixConfigOperation::AddDrive { letter, path } => map_drive(&drives, letter, path)?,
        PrefixConfigOperation::RemoveDrive { letter } => remove_drive(&drives, letter)?,
        PrefixConfigOperation::InstallFont { path } => install_font(&fonts, path)?,
        PrefixConfigOperation::RemoveFont { name } => remove_font(&fonts, name)?,
    }
    let mut mappings = vec![];
    for e in fs::read_dir(&drives)? {
        let e = e?;
        let n = e.file_name();
        let Some(n) = n.to_str() else { continue };
        let b = n.as_bytes();
        if b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && e.file_type()?.is_symlink()
        {
            let c = b[0].to_ascii_lowercase() as char;
            mappings.push(DriveMapping {
                letter: c.to_ascii_uppercase().to_string(),
                target: fs::read_link(e.path())?.to_string_lossy().into_owned(),
                editable: ('d'..='y').contains(&c) && drive_slots(&drives, c)?.len() == 1,
            });
        }
    }
    mappings.sort_by(|a, b| a.letter.cmp(&b.letter));
    let mut installed = vec![];
    for e in fs::read_dir(&fonts)? {
        let e = e?;
        if e.file_type()?.is_file()
            && let Some(n) = e.file_name().to_str()
            && managed_font(n).is_some()
        {
            installed.push(n.to_owned())
        }
    }
    installed.sort();
    Ok(PrefixConfiguration {
        drives: mappings,
        fonts: installed,
    })
}
