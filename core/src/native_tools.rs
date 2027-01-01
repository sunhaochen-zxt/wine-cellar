// SPDX-License-Identifier: GPL-3.0-only
//! Typed entry points for Wine's own Windows utilities. The caller selects
//! an operation, never an arbitrary command or an extra command-line fragment.
use crate::domain::{CellarError, DisplayPreference, LaunchRequest, Result};
use serde::Deserialize;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NativeTool {
    WindowsVersion { version: WindowsVersion },
    Winecfg {},
    Regedit {},
    Console {},
    MsiInstall { path: String },
    Uninstaller {},
    Explorer {},
    VirtualDesktop { width: u32, height: u32 },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeToolRequest {
    pub environment_id: String,
    pub runtime_id: String,
    #[serde(default)]
    pub display: DisplayPreference,
    #[serde(default)]
    pub wine_debug: Option<String>,
    pub tool: NativeTool,
}

impl NativeToolRequest {
    // This request supplies the common session metadata, not a host executable.
    // Only the typed plan_tool implementation may resolve the launch command.
    pub fn session_request(&self) -> LaunchRequest {
        LaunchRequest {
            environment_id: self.environment_id.clone(),
            runtime_id: self.runtime_id.clone(),
            executable: self.tool.label().into(),
            arguments: Vec::new(),
            wine_debug: self.wine_debug.clone(),
            display: self.display,
            launch_settings: Default::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowsVersion {
    Win11,
    Win10,
    Win81,
    Win8,
    Win7,
    Vista,
    Winxp,
}
impl WindowsVersion {
    fn wire(self) -> &'static str {
        match self {
            Self::Win11 => "win11",
            Self::Win10 => "win10",
            Self::Win81 => "win81",
            Self::Win8 => "win8",
            Self::Win7 => "win7",
            Self::Vista => "vista",
            Self::Winxp => "winxp",
        }
    }
}

pub(crate) const VERSION_TOOL_LABEL: &str = "winecfg.exe (set Windows version)";

impl NativeTool {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Winecfg {} => "winecfg.exe",
            Self::WindowsVersion { .. } => VERSION_TOOL_LABEL,
            Self::Regedit {} => "regedit.exe",
            Self::Console {} => "wineconsole.exe",
            Self::MsiInstall { .. } => "msiexec.exe (install)",
            Self::Uninstaller {} => "uninstaller.exe",
            Self::Explorer {} => "explorer.exe",
            Self::VirtualDesktop { .. } => "explorer.exe (virtual desktop)",
        }
    }

    pub fn command(&self, prefix: &Path) -> Result<(Vec<String>, PathBuf)> {
        let strings = |args: &[&str]| args.iter().map(|s| (*s).to_owned()).collect();
        let cwd = prefix.to_path_buf();
        let args = match self {
            Self::Winecfg {} => strings(&["winecfg.exe"]),
            Self::WindowsVersion { version } => strings(&["winecfg.exe", "/v", version.wire()]),
            Self::Regedit {} => strings(&["regedit.exe"]),
            Self::Console {} => strings(&["wineconsole.exe", "cmd.exe"]),
            Self::Uninstaller {} => strings(&["uninstaller.exe"]),
            Self::Explorer {} => strings(&["explorer.exe"]),
            Self::VirtualDesktop { width, height } => {
                if !(320..=7680).contains(width) || !(200..=4320).contains(height) {
                    return Err(CellarError::new(
                        "invalid_desktop_size",
                        "Desktop size must be 320–7680 pixels wide and 200–4320 pixels high",
                    ));
                }
                vec![
                    "explorer.exe".into(),
                    // Constant name prevents arbitrary shell/desktop arguments.
                    format!("/desktop=Cellar,{width}x{height}"),
                ]
            }
            Self::MsiInstall { path } => {
                let path = checked_msi(path)?;
                return Ok((
                    vec![
                        "msiexec.exe".into(),
                        "/i".into(),
                        // Use the literal basename in its parent directory.
                        // Passing a Unix absolute path to a Windows program
                        // can select the wrong root when drives are remapped.
                        path.file_name()
                            .and_then(|name| name.to_str())
                            .ok_or_else(|| {
                                CellarError::new("invalid_msi", "MSI filename must be UTF-8")
                            })?
                            .to_owned(),
                    ],
                    path.parent().unwrap_or(prefix).to_path_buf(),
                ));
            }
        };
        Ok((args, cwd))
    }
}

fn checked_msi(input: &str) -> Result<PathBuf> {
    let path = PathBuf::from(input);
    if input.len() > 8192
        || input.contains('\0')
        || !path.is_absolute()
        || !path.is_file()
        || !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("msi"))
    {
        return Err(CellarError::new(
            "invalid_msi",
            "Select an existing absolute .msi path",
        ));
    }
    let path = path.canonicalize()?;
    let mut magic = [0; 8];
    let mut file = File::open(&path)?;
    // MSI databases use OLE Compound File storage. This is a format check,
    // not a trust or validity guarantee; Wine performs actual package parsing.
    if file.read_exact(&mut magic).is_err()
        || magic != [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]
    {
        return Err(CellarError::new(
            "invalid_msi",
            "File is not an MSI database (missing compound-file header)",
        ));
    }
    Ok(path)
}
