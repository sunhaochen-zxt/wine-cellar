// SPDX-License-Identifier: GPL-3.0-only
use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
};
use wine_cellar_core::{
    domain::{CellarError, Result},
    protocol::Core,
    storage,
};

fn run() -> Result<()> {
    #[cfg(not(target_os = "linux"))]
    return Err(CellarError::new(
        "unsupported_platform",
        "Linux is the first supported host",
    ));
    #[cfg(target_os = "linux")]
    {
        let mut args = std::env::args_os().skip(1);
        let root = match args.next().as_deref() {
            None => storage::default_root()?,
            Some(arg) if arg == "--data-dir" => args
                .next()
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .ok_or_else(|| {
                    CellarError::new("invalid_arguments", "--data-dir requires an absolute path")
                })?,
            _ => {
                return Err(CellarError::new(
                    "invalid_arguments",
                    "Usage: wine-cellar-core [--data-dir ABSOLUTE_PATH]",
                ));
            }
        };
        if args.next().is_some() {
            return Err(CellarError::new("invalid_arguments", "Unexpected argument"));
        }
        let core = Core::new(wine_cellar_core::platform_linux::services(root));
        let stdin = io::stdin();
        let mut stdout = io::stdout().lock();
        for line in stdin.lock().lines() {
            let response = core.handle(&line?);
            serde_json::to_writer(&mut stdout, &response)?;
            writeln!(stdout)?;
            stdout.flush()?;
        }
        Ok(())
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{}: {}", error.code, error.message);
        std::process::exit(1);
    }
}
