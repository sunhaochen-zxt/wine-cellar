// SPDX-License-Identifier: GPL-3.0-only
//! Byte-array JNI transport, using UTF-8 (not JNI modified UTF-8). The core
//! belongs to the application process, independent of Flutter Activity instances.
use crate::{platform_android, protocol::Core};
use jni::{
    JNIEnv,
    objects::{JByteArray, JObject},
    sys::jbyteArray,
};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

struct HostCore {
    root: PathBuf,
    core: Core,
}
static HOST: OnceLock<Mutex<Option<HostCore>>> = OnceLock::new();
fn host() -> &'static Mutex<Option<HostCore>> {
    HOST.get_or_init(|| Mutex::new(None))
}
fn throw(env: &mut JNIEnv, message: &str) {
    if !env.exception_check().unwrap_or(true) {
        let _ = env.throw_new("java/lang/IllegalStateException", message);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_winecellar_app_NativeCore_nativeOpen(
    mut env: JNIEnv,
    _object: JObject,
    root: JByteArray,
) {
    open(&mut env, root, None);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_winecellar_app_NativeCore_nativeOpenWithRuntime(
    mut env: JNIEnv,
    _object: JObject,
    root: JByteArray,
    translator: JByteArray,
) {
    let path = match env
        .convert_byte_array(translator)
        .ok()
        .and_then(|p| String::from_utf8(p).ok())
    {
        Some(p) => Some(PathBuf::from(p)),
        None => {
            throw(&mut env, "Invalid package-installed translator path");
            return;
        }
    };
    open(&mut env, root, path);
}

fn open(env: &mut JNIEnv, root: JByteArray, translator: Option<PathBuf>) {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
        let bytes = env.convert_byte_array(root).map_err(|e| e.to_string())?;
        let root = PathBuf::from(String::from_utf8(bytes).map_err(|e| e.to_string())?);
        if !root.is_absolute() {
            return Err("Android library path must be absolute".into());
        }
        let mut state = host().lock().map_err(|_| "Core state is poisoned")?;
        if let Some(active) = state.as_ref() {
            return if root.canonicalize().is_ok_and(|path| active.root == path) {
                Ok(())
            } else {
                Err("Core already uses a different library".into())
            };
        }
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        *state = Some(HostCore {
            core: Core::new(platform_android::services_with_translator(
                root.clone(),
                translator,
            )),
            root,
        });
        Ok(())
    }));
    match result {
        Ok(Ok(())) => (),
        Ok(Err(message)) => throw(env, &message),
        Err(_) => throw(env, "Android core initialization panicked"),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_winecellar_app_NativeCore_nativeCall(
    mut env: JNIEnv,
    _object: JObject,
    request: JByteArray,
) -> jbyteArray {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<jbyteArray, String> {
        if env.get_array_length(&request).map_err(|e| e.to_string())? > 1024 * 1024 {
            return Err("Request exceeds 1 MiB".into());
        }
        let bytes = env.convert_byte_array(request).map_err(|e| e.to_string())?;
        let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
        let state = host().lock().map_err(|_| "Core state is poisoned")?;
        let core = &state
            .as_ref()
            .ok_or("Android core is not initialized")?
            .core;
        let reply = serde_json::to_vec(&core.handle(text)).map_err(|e| e.to_string())?;
        env.byte_array_from_slice(&reply)
            .map(|v| v.into_raw())
            .map_err(|e| e.to_string())
    }));
    match result {
        Ok(Ok(reply)) => reply,
        Ok(Err(message)) => {
            throw(&mut env, &message);
            std::ptr::null_mut()
        }
        Err(_) => {
            throw(&mut env, "Android core request panicked");
            std::ptr::null_mut()
        }
    }
}
