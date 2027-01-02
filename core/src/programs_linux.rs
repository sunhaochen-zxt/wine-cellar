// SPDX-License-Identifier: GPL-3.0-only
//! Bounded reader for the local-file subset of [MS-SHLLINK]. Never load Wine,
//! invoke a shell, resolve shell item IDs, expand environment variables, or
//! follow a path through symlinks. See docs/PROGRAM_DISCOVERY.md.
use crate::{
    domain::{CellarError, Result},
    programs::{ProgramCandidate, ProgramDiscovery, SkippedShortcut},
    storage::validate_name,
};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs::{self, File, OpenOptions},
    io::Read,
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

const MAX_LINK: usize = 256 * 1024;
const MAX_LINKS: usize = 512;
const MAX_NODES: usize = 8192;
const MAX_LOOKUPS: usize = 100_000;
const MAX_DEPTH: usize = 16;
const MAX_SCAN_BYTES: usize = 16 * 1024 * 1024;
const MAX_REPORT_BYTES: usize = 2 * 1024 * 1024;
const MAX_TEXT_LEN: usize = 8192;
const HEADER_SIZE: usize = 0x4c;
const LINK_CLSID: [u8; 16] = [
    0x01, 0x14, 0x02, 0x00, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
];

fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?,
    ))
}
fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn string(bytes: &[u8], unicode: bool) -> Option<String> {
    let text = if unicode {
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        String::from_utf16(
            &bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .collect::<Vec<_>>(),
        )
        .ok()?
    } else {
        // The prefix's Windows ANSI code page is not known; ASCII is
        // unambiguous. Prefer Unicode LinkInfo fields when available.
        if !bytes.is_ascii() {
            return None;
        }
        String::from_utf8(bytes.to_vec()).ok()?
    };
    (text.len() <= MAX_TEXT_LEN && !text.contains('\0')).then_some(text)
}
fn terminated(bytes: &[u8], offset: usize, header: usize, unicode: bool) -> Option<String> {
    if offset < header || offset >= bytes.len() {
        return None;
    }
    let region = bytes.get(offset..)?;
    if unicode {
        let end = region
            .as_chunks::<2>()
            .0
            .iter()
            .position(|b| *b == [0, 0])?
            * 2;
        string(region.get(..end)?, true)
    } else {
        let end = region.iter().position(|b| *b == 0)?;
        string(region.get(..end)?, false)
    }
}
fn read_counted(bytes: &[u8], cursor: &mut usize, unicode: bool) -> Option<String> {
    let count = u16_at(bytes, *cursor)? as usize;
    *cursor += 2;
    let length = count.checked_mul(if unicode { 2 } else { 1 })?;
    let end = cursor.checked_add(length)?;
    let mut raw = bytes.get(*cursor..end)?;
    // Wine's IShellLinkW writer includes one terminating NUL in the
    // counted length (unlike the Windows specification's usual form).
    // Accept exactly that terminal unit, never embedded NULs.
    if unicode {
        if raw.ends_with(&[0, 0]) {
            raw = &raw[..raw.len() - 2];
        }
    } else if raw.ends_with(&[0]) {
        raw = &raw[..raw.len() - 1];
    }
    let text = string(raw, unicode)?;
    *cursor = end;
    Some(text)
}
#[derive(Default, Debug)]
struct Link {
    target: Option<String>,
    relative: Option<String>,
    arguments: Vec<String>,
    cwd: Option<String>,
    description: Option<String>,
    icon: Option<String>,
    icon_index: i32,
}
fn parse(bytes: &[u8]) -> Option<Link> {
    if bytes.len() < HEADER_SIZE
        || u32_at(bytes, 0)? as usize != HEADER_SIZE
        || bytes.get(4..20)? != LINK_CLSID
    {
        return None;
    }
    let flags = u32_at(bytes, 20)?;
    // Environment path redirects, MSI-advertised shortcuts and elevated
    // shortcuts cannot be represented as direct EXE launches.
    if flags & ((1 << 8) | (1 << 9) | (1 << 12) | (1 << 13) | (1 << 25)) != 0 {
        return None;
    }
    let mut cursor = HEADER_SIZE;
    if flags & 1 != 0 {
        cursor = cursor.checked_add(2 + u16_at(bytes, cursor)? as usize)?;
        bytes.get(..cursor)?;
    }
    let mut link = Link {
        icon_index: u32_at(bytes, 56)? as i32,
        ..Default::default()
    };
    if flags & 2 != 0 {
        let size = u32_at(bytes, cursor)? as usize;
        let end = cursor.checked_add(size)?;
        let info = bytes.get(cursor..end)?;
        let header = u32_at(info, 4)? as usize;
        let kind = u32_at(info, 8)?;
        if header < 0x1c || header > size || kind != 1 {
            return None;
        }
        let volume = u32_at(info, 12)? as usize;
        let volume_size = u32_at(info, volume)? as usize;
        if volume < header || volume_size < 16 || volume.checked_add(volume_size)? > size {
            return None;
        }
        let base_u = if header >= 0x24 {
            u32_at(info, 28)? as usize
        } else {
            0
        };
        let suffix_u = if header >= 0x24 {
            u32_at(info, 32)? as usize
        } else {
            0
        };
        let base = if base_u != 0 {
            terminated(info, base_u, header, true)?
        } else {
            terminated(info, u32_at(info, 16)? as usize, header, false)?
        };
        let suffix = if suffix_u != 0 {
            terminated(info, suffix_u, header, true)?
        } else {
            terminated(info, u32_at(info, 24)? as usize, header, false)?
        };
        link.target = Some(if suffix.is_empty() {
            base
        } else {
            format!(
                "{}\\{}",
                base.trim_end_matches(['\\', '/']),
                suffix.trim_start_matches(['\\', '/'])
            )
        });
        cursor = end;
    }
    let unicode = flags & 0x80 != 0;
    if flags & 4 != 0 {
        link.description = Some(read_counted(bytes, &mut cursor, unicode)?);
    }
    if flags & 8 != 0 {
        link.relative = Some(read_counted(bytes, &mut cursor, unicode)?);
    }
    if flags & 16 != 0 {
        link.cwd = Some(read_counted(bytes, &mut cursor, unicode)?);
    }
    if flags & 32 != 0 {
        link.arguments = parse_arguments(&read_counted(bytes, &mut cursor, unicode)?)?;
    }
    if flags & 64 != 0 {
        link.icon = Some(read_counted(bytes, &mut cursor, unicode)?);
    }
    if link.target.is_none() && link.relative.is_none() {
        return None;
    }
    Some(link)
}

/// Microsoft CRT argument quoting: only whitespace and double quotes
/// delimit; backslashes preceding a quote obey parity. No shell expansion.
fn parse_arguments(text: &str) -> Option<Vec<String>> {
    let mut chars = text.chars().peekable();
    let mut args = vec![];
    while let Some(ch) = chars.peek().copied() {
        if matches!(ch, ' ' | '\t') {
            chars.next();
            continue;
        }
        let mut arg = String::new();
        let mut quoted = false;
        while let Some(ch) = chars.peek().copied() {
            if !quoted && matches!(ch, ' ' | '\t') {
                break;
            }
            let mut slashes = 0;
            while chars.peek() == Some(&'\\') {
                slashes += 1;
                chars.next();
            }
            if chars.peek() == Some(&'"') {
                arg.extend(std::iter::repeat_n('\\', slashes / 2));
                chars.next();
                if slashes % 2 == 1 {
                    arg.push('"');
                } else if quoted && chars.peek() == Some(&'"') {
                    chars.next();
                    arg.push('"');
                } else {
                    quoted = !quoted;
                }
            } else {
                arg.extend(std::iter::repeat_n('\\', slashes));
                if let Some(next) = chars.peek().copied() {
                    if !quoted && matches!(next, ' ' | '\t') {
                        break;
                    }
                    arg.push(chars.next()?);
                }
            }
        }
        if arg.len() > MAX_TEXT_LEN || arg.contains('\0') || args.len() >= 128 {
            return None;
        }
        args.push(arg);
    }
    Some(args)
}
fn open_dir(path: &Path) -> Option<File> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    (f.metadata().ok()?.uid() == unsafe { libc::geteuid() }).then_some(f)
}
fn descriptor(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}
fn plain_file(path: &Path) -> Option<File> {
    let before = fs::symlink_metadata(path).ok()?;
    if !before.is_file() {
        return None;
    }
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let m = f.metadata().ok()?;
    (m.is_file()
        && m.uid() == unsafe { libc::geteuid() }
        && m.ino() == before.ino()
        && m.dev() == before.dev())
    .then_some(f)
}
fn clean_component(s: &str) -> bool {
    !s.is_empty()
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c, ':' | '%' | '<' | '>' | '|' | '?' | '*' | '"'))
        && !s.ends_with([' ', '.'])
}
/// Resolve one ASCII case-insensitive Windows component without following
/// symlinks. Ambiguous on-disk spelling is rejected. Bound lookup per dir.
fn match_component(dir: &File, wanted: &str, budget: &Cell<usize>) -> Option<String> {
    budget.set(budget.get().checked_sub(1)?);
    let root = descriptor(dir);
    if fs::symlink_metadata(root.join(wanted)).is_ok() {
        return Some(wanted.to_owned());
    }
    let mut matched = None;
    for (n, entry) in fs::read_dir(root).ok()?.enumerate() {
        if n >= MAX_NODES {
            return None;
        }
        budget.set(budget.get().checked_sub(1)?);
        let entry = entry.ok()?;
        if let Some(name) = entry
            .file_name()
            .to_str()
            .filter(|name| name.eq_ignore_ascii_case(wanted))
        {
            if matched.is_some() {
                return None;
            }
            matched = Some(name.to_owned());
        }
    }
    matched
}
fn normalize(path: &str, relative_to: Option<&Path>) -> Option<Vec<String>> {
    if path.is_empty() || path.len() > MAX_TEXT_LEN {
        return None;
    }
    let value = path.replace('\\', "/");
    let raw = value.as_str();
    let (mut parts, rest) = if raw
        .as_bytes()
        .get(0..3)
        .is_some_and(|p| p[0].eq_ignore_ascii_case(&b'c') && p[1] == b':' && p[2] == b'/')
    {
        (vec![], &raw[3..])
    } else {
        if raw.starts_with('/') || raw.contains(':') {
            return None;
        }
        let base = relative_to?;
        (
            base.iter()
                .map(|s| s.to_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()?,
            raw,
        )
    };
    for part in rest.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            parts.pop()?;
            continue;
        }
        if !clean_component(part) || parts.len() >= 64 {
            return None;
        }
        parts.push(part.into());
    }
    Some(parts)
}
fn resolve(
    drive: &File,
    drive_path: &Path,
    path: &str,
    relative_to: Option<&Path>,
    directory: bool,
    budget: &Cell<usize>,
) -> Option<(PathBuf, Option<File>)> {
    let parts = normalize(path, relative_to)?;
    let mut dir = drive.try_clone().ok()?;
    let mut result = drive_path.to_path_buf();
    if parts.is_empty() {
        return directory.then_some((result, None));
    }
    for (i, part) in parts.iter().enumerate() {
        let exact = match_component(&dir, part, budget)?;
        result.push(&exact);
        let child = descriptor(&dir).join(exact);
        if directory || i + 1 != parts.len() {
            dir = open_dir(&child)?;
        } else {
            return Some((result, Some(plain_file(&child)?)));
        }
    }
    Some((result, None))
}
fn hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn candidate(
    bytes: &[u8],
    relative: &Path,
    drive: &File,
    drive_path: &Path,
    budget: &Cell<usize>,
) -> std::result::Result<ProgramCandidate, &'static str> {
    let link = parse(bytes).ok_or("unsupported_shortcut")?;
    let relative_parent = relative.parent().ok_or("unsafe_target")?;
    let target = link
        .target
        .as_deref()
        .or(link.relative.as_deref())
        .ok_or("unsupported_shortcut")?;
    if !target.to_ascii_lowercase().ends_with(".exe") {
        return Err("non_executable");
    }
    let (path, target_file) = resolve(
        drive,
        drive_path,
        target,
        if link.target.is_some() {
            None
        } else {
            Some(relative_parent)
        },
        false,
        budget,
    )
    .ok_or("missing_or_unsafe_target")?;
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return Err("non_executable");
    }
    // Indirect command/installer launchers are not ordinary installed apps.
    if [
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "wscript.exe",
        "cscript.exe",
        "msiexec.exe",
        "rundll32.exe",
        "regsvr32.exe",
        "start.exe",
    ]
    .iter()
    .any(|n| {
        path.file_name()
            .is_some_and(|p| p.to_str().is_some_and(|p| p.eq_ignore_ascii_case(n)))
    }) {
        return Err("indirect_launcher");
    }
    let mut sig = [0; 2];
    target_file
        .ok_or("missing_or_unsafe_target")?
        .read_exact(&mut sig)
        .map_err(|_| "invalid_executable")?;
    if sig != *b"MZ" {
        return Err("invalid_executable");
    }
    let cwd = match link.cwd.as_deref().filter(|s| !s.is_empty()) {
        Some(cwd) => Some(
            resolve(drive, drive_path, cwd, None, true, budget)
                .ok_or("missing_working_directory")?
                .0
                .to_str()
                .ok_or("missing_working_directory")?
                .to_owned(),
        ),
        None => None,
    };
    let icon_path = link
        .icon
        .as_deref()
        .filter(|s| !s.is_empty())
        .and_then(|s| resolve(drive, drive_path, s, None, false, budget))
        .and_then(|(p, _)| p.to_str().map(str::to_owned));
    let source = format!(
        "drive_c/{}",
        relative.to_str().ok_or("invalid_shortcut_name")?
    );
    let name = validate_name(
        relative
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid_shortcut_name")?,
    )
    .map_err(|_| "invalid_shortcut_name")?
    .to_owned();
    let mut revision = Sha256::new();
    revision.update(bytes);
    revision.update(path.to_str().ok_or("unsafe_target")?.as_bytes());
    if let Some(cwd) = &cwd {
        revision.update(cwd.as_bytes());
    }
    if let Some(icon) = &icon_path {
        revision.update(icon.as_bytes());
    }
    Ok(ProgramCandidate {
        id: hex(source.as_bytes()),
        revision: format!("{:x}", revision.finalize()),
        name,
        source,
        executable: path.to_str().ok_or("unsafe_target")?.into(),
        arguments: link.arguments,
        working_directory: cwd,
        description: link
            .description
            .filter(|s| !s.is_empty() && !s.chars().any(char::is_control)),
        icon_index: icon_path.as_ref().map(|_| link.icon_index),
        icon_path,
        ignored: false,
        saved_application_id: None,
    })
}

struct Scan<'a> {
    drive: &'a File,
    drive_path: &'a Path,
    report: ProgramDiscovery,
    nodes: usize,
    bytes: usize,
    response: usize,
    lookup: Cell<usize>,
}
impl Scan<'_> {
    fn walk(&mut self, dir: &File, relative: &Path, depth: usize) {
        if depth > MAX_DEPTH {
            self.report.truncated = true;
            return;
        }
        let Ok(entries) = fs::read_dir(descriptor(dir)) else {
            return;
        };
        for entry in entries {
            self.nodes += 1;
            if self.nodes > MAX_NODES
                || self.report.scanned_links >= MAX_LINKS
                || self.bytes >= MAX_SCAN_BYTES
                || self.response >= MAX_REPORT_BYTES
                || self.lookup.get() == 0
            {
                self.report.truncated = true;
                return;
            }
            let Ok(entry) = entry else {
                continue;
            };
            let name = entry.file_name();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let child = relative.join(&name);
            if kind.is_dir() {
                if let Some(opened) = open_dir(&entry.path()) {
                    self.walk(&opened, &child, depth + 1);
                }
            } else if child
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            {
                self.report.scanned_links += 1;
                let result = (|| -> std::result::Result<ProgramCandidate, &'static str> {
                    let mut file = plain_file(&entry.path()).ok_or("unreadable_shortcut")?;
                    let before = file.metadata().map_err(|_| "unreadable_shortcut")?;
                    if before.len() > MAX_LINK as u64
                        || before.len() as usize > MAX_SCAN_BYTES - self.bytes
                    {
                        return Err("scan_limit");
                    }
                    let mut bytes = vec![];
                    (&mut file)
                        .take(MAX_LINK as u64 + 1)
                        .read_to_end(&mut bytes)
                        .map_err(|_| "unreadable_shortcut")?;
                    self.bytes = self.bytes.saturating_add(bytes.len());
                    let after = file.metadata().map_err(|_| "unreadable_shortcut")?;
                    if bytes.len() > MAX_LINK
                        || before.len() != after.len()
                        || before.mtime() != after.mtime()
                        || before.mtime_nsec() != after.mtime_nsec()
                    {
                        return Err("shortcut_changed");
                    }
                    candidate(&bytes, &child, self.drive, self.drive_path, &self.lookup)
                })();
                match result {
                    Ok(program) => {
                        let size = serde_json::to_vec(&program)
                            .map_or(MAX_REPORT_BYTES, |bytes| bytes.len());
                        if self.response.saturating_add(size) > MAX_REPORT_BYTES {
                            self.report.truncated = true;
                            return;
                        }
                        self.response += size;
                        self.report.candidates.push(program);
                    }
                    Err(reason) => {
                        self.report.skipped_links += 1;
                        // Include bounded, non-executable details, never try to
                        // resolve external or unsafe shortcuts further.
                        if self.report.skipped_shortcuts.len() < 64 {
                            let source = format!("drive_c/{}", child.to_string_lossy());
                            let item = SkippedShortcut {
                                source,
                                reason: reason.into(),
                            };
                            let size =
                                serde_json::to_vec(&item).map_or(MAX_REPORT_BYTES, |b| b.len());
                            if self.response.saturating_add(size) <= MAX_REPORT_BYTES {
                                self.response += size;
                                self.report.skipped_shortcuts.push(item);
                            }
                        }
                    }
                }
            }
        }
    }
    fn menu(&mut self, parts: &[&str]) {
        let mut dir = match self.drive.try_clone() {
            Ok(d) => d,
            Err(_) => return,
        };
        let mut relative = PathBuf::new();
        for wanted in parts {
            let Some(name) = match_component(&dir, wanted, &self.lookup) else {
                return;
            };
            let Some(child) = open_dir(&descriptor(&dir).join(&name)) else {
                return;
            };
            relative.push(name);
            dir = child;
        }
        self.walk(&dir, &relative, 0);
    }
}
pub(crate) fn scan(prefix: &Path) -> Result<ProgramDiscovery> {
    crate::snapshot_tree::no_nested_mounts(prefix)?;
    let drive_path = prefix.join("drive_c");
    if fs::symlink_metadata(&drive_path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return Ok(ProgramDiscovery::default());
    }
    let drive = open_dir(&drive_path).ok_or_else(|| {
        CellarError::new(
            "unsafe_program_path",
            "Wine drive_c must be an owned directory, not a symlink",
        )
    })?;
    let mut scan = Scan {
        drive: &drive,
        drive_path: &drive_path,
        report: Default::default(),
        nodes: 0,
        bytes: 0,
        response: 0,
        lookup: Cell::new(MAX_LOOKUPS),
    };
    scan.menu(&[
        "ProgramData",
        "Microsoft",
        "Windows",
        "Start Menu",
        "Programs",
    ]);
    if let Some(users) = match_component(&drive, "users", &scan.lookup)
        .and_then(|u| open_dir(&descriptor(&drive).join(u)))
        && let Ok(entries) = fs::read_dir(descriptor(&users))
    {
        for (n, entry) in entries.enumerate() {
            if n >= 256 || scan.report.truncated {
                scan.report.truncated = true;
                break;
            }
            let Ok(entry) = entry else {
                continue;
            };
            if let Some(name) = entry.file_name().to_str().filter(|n| clean_component(n))
                && open_dir(&entry.path()).is_some()
            {
                scan.menu(&[
                    "users",
                    name,
                    "AppData",
                    "Roaming",
                    "Microsoft",
                    "Windows",
                    "Start Menu",
                    "Programs",
                ]);
                scan.menu(&["users", name, "Start Menu", "Programs"]);
            }
        }
    }
    scan.report.truncated |= scan.lookup.get() == 0;
    scan.report.candidates.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.source.cmp(&b.source))
    });
    scan.report
        .skipped_shortcuts
        .sort_by(|a, b| a.source.cmp(&b.source));
    Ok(scan.report)
}
