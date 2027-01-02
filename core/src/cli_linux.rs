// SPDX-License-Identifier: GPL-3.0-only
//! Human-facing native CLI. All prefix operations go through the same private
//! daemon as Flutter, preserving shared sessions, lease rules and logs.
use crate::{
    cleanup_linux,
    daemon_linux::control_stream,
    desktop_linux,
    domain::{CellarError, Result},
    storage,
};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};
const HELP: &str = "Wine Cellar Linux CLI
Usage: wine-cellar-cli [--data-dir ABSOLUTE_DIRECTORY] [--json] COMMAND
       wine-cellar-core --cli [options] COMMAND

  info
  list environments|applications|runtimes|sessions|components
  new NAME [application|gaming|custom]
  rename ENVIRONMENT_ID NAME
  run APPLICATION_ID
  run-exe ENVIRONMENT_ID RUNTIME_ID ABSOLUTE_EXE [-- ARG ...]
  run-msi ENVIRONMENT_ID RUNTIME_ID ABSOLUTE_MSI
  logs SESSION_ID [AFTER_SEQUENCE]
  storage current
  storage prepare ABSOLUTE_DIRECTORY
  storage cleanup-preview [ABSOLUTE_DIRECTORY ...]
  storage cleanup [ABSOLUTE_DIRECTORY ...]
  storage cleanup-confirm TOKEN [ABSOLUTE_DIRECTORY ...]
  desktop add APPLICATION_ID
  desktop remove APPLICATION_ID
  desktop register-manager
  desktop unregister-manager

All commands use the private per-user manager. EXE arguments after -- are
passed literally (no shell). Run commands return the session ID; the daemon
retains sessions if this CLI exits. Desktop commands do not change defaults.
";

fn invalid(message: impl Into<String>) -> CellarError {
    CellarError::new("invalid_arguments", message)
}

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Request(&'static str, Value),
    AddDesktop(String),
    RemoveDesktop(String),
    RegisterManager,
    UnregisterManager,
    CurrentStorage,
    PrepareStorage(PathBuf),
    CleanupPreview(Vec<PathBuf>),
    CleanupInteractive(Vec<PathBuf>),
    CleanupConfirm(String, Vec<PathBuf>),
}
struct Invocation {
    root: Option<PathBuf>,
    json: bool,
    command: Command,
}
fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Invocation> {
    let mut args = args
        .into_iter()
        .map(|s| {
            s.into_string()
                .map_err(|_| invalid("Arguments must be UTF-8"))
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .peekable();
    let (mut root, mut json_output) = (None, false);
    loop {
        match args.peek().map(String::as_str) {
            Some("--json") if !json_output => {
                args.next();
                json_output = true;
            }
            Some("--data-dir") if root.is_none() => {
                args.next();
                root = Some(
                    args.next()
                        .map(PathBuf::from)
                        .filter(|p| p.is_absolute())
                        .ok_or_else(|| invalid("--data-dir must be absolute"))?,
                );
            }
            _ => break,
        }
    }
    let a: Vec<String> = args.collect();
    let v: Vec<&str> = a.iter().map(String::as_str).collect();
    let command = match v.as_slice() {
        [] | ["--help"] | ["-h"] | ["help"] => Command::Help,
        ["info"] => Command::Request("hello", Value::Null),
        ["list", noun] => Command::Request(
            match *noun {
                "environments" => "list_environments",
                "applications" => "list_applications",
                "runtimes" => "list_runtimes",
                "sessions" => "list_sessions",
                "components" => "list_components",
                _ => return Err(invalid("Unknown list category")),
            },
            Value::Null,
        ),
        ["new", name] => Command::Request(
            "create_environment",
            json!({"name":name,"template":"custom"}),
        ),
        ["new", name, template] if ["application", "gaming", "custom"].contains(template) => {
            Command::Request(
                "create_environment",
                json!({"name":name,"template":template}),
            )
        }
        ["rename", id, name] => Command::Request(
            "rename_environment",
            json!({"environment_id":id,"name":name}),
        ),
        ["run", id] => Command::Request("launch_application", json!({"application_id":id})),
        ["run-exe", env, runtime, path, extra @ ..] => {
            if !PathBuf::from(path).is_absolute()
                || !path.to_ascii_lowercase().ends_with(".exe")
                || (!extra.is_empty() && extra[0] != "--")
            {
                return Err(invalid(
                    "Use an absolute .exe and separate literal arguments with --",
                ));
            }
            let arguments = extra.get(1..).unwrap_or(&[]);
            Command::Request(
                "start_session",
                json!({"environment_id":env,"runtime_id":runtime,"executable":path,"arguments":arguments,"display":"auto"}),
            )
        }
        ["run-msi", env, runtime, path] => {
            if !PathBuf::from(path).is_absolute() || !path.to_ascii_lowercase().ends_with(".msi") {
                return Err(invalid("Use an absolute .msi path"));
            }
            Command::Request(
                "launch_tool",
                json!({"environment_id":env,"runtime_id":runtime,"display":"auto","tool":{"kind":"msi_install","path":path}}),
            )
        }
        ["logs", id] => Command::Request("session_logs", json!({"session_id":id,"after":0})),
        ["logs", id, after] => Command::Request(
            "session_logs",
            json!({"session_id":id,"after":after.parse::<u64>().map_err(|_| invalid("Invalid log sequence"))?}),
        ),
        ["storage", "current"] => Command::CurrentStorage,
        ["storage", "prepare", path] => Command::PrepareStorage(PathBuf::from(path)),
        ["storage", "cleanup-preview", paths @ ..] => {
            Command::CleanupPreview(paths.iter().map(PathBuf::from).collect())
        }
        ["storage", "cleanup", paths @ ..] => {
            Command::CleanupInteractive(paths.iter().map(PathBuf::from).collect())
        }
        ["storage", "cleanup-confirm", token, paths @ ..] => {
            Command::CleanupConfirm((*token).into(), paths.iter().map(PathBuf::from).collect())
        }
        ["desktop", "add", id] => Command::AddDesktop((*id).into()),
        ["desktop", "remove", id] => Command::RemoveDesktop((*id).into()),
        ["desktop", "register-manager"] => Command::RegisterManager,
        ["desktop", "unregister-manager"] => Command::UnregisterManager,
        _ => return Err(invalid("Unknown or incomplete command; use --help")),
    };
    Ok(Invocation {
        root,
        json: json_output,
        command,
    })
}

fn call(stream: &mut UnixStream, method: &str, params: Value) -> Result<Value> {
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    serde_json::to_writer(
        &mut *stream,
        &json!({"api_version":1,"id":1,"method":method,"params":params}),
    )?;
    stream.write_all(b"\n")?;
    let mut line = Vec::new();
    BufReader::new(stream.try_clone()?)
        .take(8 * 1024 * 1024 + 1)
        .read_until(b'\n', &mut line)?;
    if line.last() != Some(&b'\n') || line.len() > 8 * 1024 * 1024 {
        return Err(CellarError::new(
            "daemon_disconnected",
            "Invalid or incomplete daemon reply",
        ));
    }
    let value: Value = serde_json::from_slice(&line)?;
    if value["api_version"] != 1 || value["id"] != 1 {
        return Err(CellarError::new(
            "invalid_response",
            "Unexpected daemon protocol reply",
        ));
    }
    match value["status"].as_str() {
        Some("ok") => Ok(value["result"].clone()),
        Some("error") => Err(serde_json::from_value(value["error"].clone())?),
        _ => Err(CellarError::new(
            "invalid_response",
            "Unexpected daemon status",
        )),
    }
}
fn print_result(value: &Value, json_output: bool) -> Result<()> {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    if json_output {
        serde_json::to_writer(&mut out, value)?;
        writeln!(out)?;
    } else if let Some(items) = value.as_array() {
        for item in items {
            let id = item["id"].as_str().unwrap_or("");
            let name = item["name"]
                .as_str()
                .or(item["executable"].as_str())
                .unwrap_or("");
            if id.is_empty() {
                writeln!(out, "{}", serde_json::to_string(item)?)?;
            } else {
                let state = item["state"].as_str().unwrap_or("");
                writeln!(out, "{id}\t{name}\t{state}")?;
            }
        }
    } else if let Some(id) = value["id"].as_str() {
        writeln!(
            out,
            "{}\t{}",
            id,
            value["state"]
                .as_str()
                .or(value["name"].as_str())
                .unwrap_or("")
        )?;
    } else if let Some(path) = value["path"].as_str() {
        writeln!(out, "{path}")?;
    } else {
        serde_json::to_writer_pretty(&mut out, value)?;
        writeln!(out)?;
    }
    Ok(())
}

pub fn run(args: impl IntoIterator<Item = OsString>) -> Result<()> {
    let invocation = parse(args)?;
    if invocation.command == Command::Help {
        print!("{HELP}");
        return Ok(());
    }
    let root = invocation.root.map_or_else(storage::default_root, Ok)?;
    let value = match invocation.command {
        Command::Help => unreachable!(),
        Command::Request(method, params) => call(&mut control_stream(&root)?, method, params)?,
        Command::CurrentStorage => json!({"path": root.canonicalize()?}),
        Command::PrepareStorage(path) => {
            let prepared = storage::prepare_alternate_root(&root, &path)?;
            let _ = cleanup_linux::remember(&prepared);
            json!({"path": prepared})
        }
        Command::CleanupPreview(paths) => {
            serde_json::to_value(cleanup_linux::preview(&root, &paths)?)?
        }
        Command::CleanupInteractive(paths) => {
            if invocation.json {
                return Err(invalid(
                    "Interactive cleanup requires a terminal; use cleanup-preview and cleanup-confirm for JSON",
                ));
            }
            cleanup_linux::interactive(&root, &paths)?
        }
        Command::CleanupConfirm(token, paths) => cleanup_linux::apply(&root, &paths, &token)?,
        Command::AddDesktop(id) => {
            let apps = call(
                &mut control_stream(&root)?,
                "list_applications",
                Value::Null,
            )?;
            let app = apps
                .as_array()
                .and_then(|list| list.iter().find(|a| a["id"] == id))
                .ok_or_else(|| {
                    CellarError::new("application_not_found", "Unknown saved application")
                })?;
            let name = app["name"]
                .as_str()
                .ok_or_else(|| invalid("Invalid application name"))?;
            json!({"path":desktop_linux::add(&root.canonicalize()?, &std::env::current_exe()?, Some(&id), name)?})
        }
        Command::RemoveDesktop(id) => {
            json!({"path":desktop_linux::remove(&root.canonicalize()?, Some(&id))?})
        }
        Command::RegisterManager => {
            std::fs::create_dir_all(&root)?;
            json!({"path":desktop_linux::add(&root.canonicalize()?, &std::env::current_exe()?, None, "Wine Cellar")?})
        }
        Command::UnregisterManager => {
            json!({"path":desktop_linux::remove(&root.canonicalize()?, None)?})
        }
    };
    print_result(&value, invocation.json)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn command(a: &[&str]) -> Command {
        parse(a.iter().map(OsString::from)).unwrap().command
    }
    #[test]
    fn literals_and_typed_commands() {
        let parsed = command(&[
            "--json",
            "run-exe",
            "env",
            "runner",
            "/tmp/My App.exe",
            "--",
            "",
            "x;echo hi",
            "$HOME",
            "a\nb",
        ]);
        assert_eq!(
            parsed,
            Command::Request(
                "start_session",
                json!({"environment_id":"env","runtime_id":"runner","executable":"/tmp/My App.exe","arguments":["","x;echo hi","$HOME","a\nb"],"display":"auto"})
            )
        );
        assert_eq!(
            command(&["run", "app-1"]),
            Command::Request("launch_application", json!({"application_id":"app-1"}))
        );
        assert!(
            parse(
                ["run-exe", "env", "runner", "/tmp/a.exe", "--unsafe"]
                    .into_iter()
                    .map(OsString::from)
            )
            .is_err()
        );
        assert!(
            parse(
                ["--data-dir", "relative", "info"]
                    .into_iter()
                    .map(OsString::from)
            )
            .is_err()
        );
        assert!(
            parse(
                ["run-msi", "env", "runner", "/tmp/a.exe"]
                    .into_iter()
                    .map(OsString::from)
            )
            .is_err()
        );
    }
}
