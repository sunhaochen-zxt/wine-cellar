// SPDX-License-Identifier: GPL-3.0-only
#[cfg(target_os = "linux")]
use wine_cellar_core::{
    daemon_linux,
    domain::{CellarError, Result},
    protocol::Core,
    storage,
};

#[cfg(target_os = "linux")]
fn run() -> Result<()> {
    use std::{io, path::PathBuf};
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--cli")) {
        return wine_cellar_core::cli_linux::run(std::env::args_os().skip(2));
    }
    let mut args = std::env::args_os().skip(1);
    let mut mode = "stdio";
    let mut root = None;
    while let Some(arg) = args.next() {
        if arg == "--data-dir" && root.is_none() {
            root = Some(
                args.next()
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .ok_or_else(|| {
                        CellarError::new(
                            "invalid_arguments",
                            "--data-dir requires an absolute path",
                        )
                    })?,
            );
        } else if arg == "--manager" && mode == "stdio" {
            mode = "manager";
        } else if arg == "--serve" && mode == "stdio" {
            mode = "serve";
        } else {
            return Err(CellarError::new(
                "invalid_arguments",
                "Usage: wine-cellar-core [--manager|--serve] [--data-dir ABSOLUTE_PATH] or --cli --help",
            ));
        }
    }
    let root = match root {
        Some(root) => root,
        None => storage::default_root()?,
    };
    match mode {
        "manager" => daemon_linux::bridge(&root),
        "serve" => daemon_linux::serve(&root),
        _ => {
            let core = Core::new(wine_cellar_core::platform_linux::services(root));
            daemon_linux::stdio(&core, &mut io::stdin().lock(), &mut io::stdout().lock())
        }
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    if let Err(error) = run() {
        eprintln!("{}: {}", error.code, error.message);
        std::process::exit(1);
    }
    #[cfg(not(target_os = "linux"))]
    {
        eprintln!("unsupported_platform: Linux is the first supported host");
        std::process::exit(1);
    }
}
