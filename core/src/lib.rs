// SPDX-License-Identifier: GPL-3.0-only
#[cfg(unix)]
pub mod component_store;
#[cfg(target_os = "linux")]
mod component_upstream;
#[cfg(target_os = "linux")]
pub mod component_usage;
pub mod components;
pub mod contracts;
#[cfg(target_os = "linux")]
pub mod daemon_linux;
#[cfg(target_os = "linux")]
mod deletion_linux;
pub mod dependency;
pub mod domain;
#[cfg(unix)]
pub mod dxvk_activation;
#[cfg(unix)]
pub mod dxvk_integrity;
#[cfg(target_os = "linux")]
pub mod game_tools;
pub mod launch;
pub mod launch_settings;
pub mod native_tools;
#[cfg(target_os = "linux")]
pub mod platform_linux;
pub mod portable;
#[cfg(target_os = "linux")]
pub mod portable_linux;
#[cfg(target_os = "linux")]
mod prefix_diagnostics;
#[cfg(target_os = "linux")]
pub mod process_linux;
pub mod programs;
#[cfg(target_os = "linux")]
mod programs_linux;
pub mod protocol;
#[cfg(unix)]
pub mod runner_binding;
#[cfg(unix)]
pub mod runner_integrity;
#[cfg(target_os = "linux")]
mod session_history;
mod file_lock;
pub mod storage;

#[cfg(target_os = "linux")]
pub mod prefix_lock;
#[cfg(target_os = "linux")]
pub mod snapshot_linux;
pub mod snapshots;

#[cfg(target_os = "linux")]
pub mod snapshot_tree;

#[cfg(target_os = "linux")]
pub mod runner_migration_linux;

#[cfg(target_os = "linux")]
pub mod cli_linux;
#[cfg(target_os = "linux")]
mod desktop_linux;

pub mod prefix_config;
#[cfg(target_os = "linux")]
mod prefix_config_linux;

#[cfg(any(target_os = "android", feature = "android-jni-smoke"))]
mod android_jni;

#[cfg(any(target_os = "android", test, feature = "android-jni-smoke"))]
mod hangover_probe;
#[cfg(any(target_os = "android", test, feature = "android-jni-smoke"))]
mod platform_android;

#[cfg(any(target_os = "android", test, feature = "android-jni-smoke"))]
mod android_runner;

#[cfg(any(target_os = "android", test, feature = "android-jni-smoke"))]
mod android_runtime;

#[cfg(any(target_os = "android", test, feature = "android-jni-smoke"))]
mod android_process;

#[cfg(any(target_os = "android", test, feature = "android-jni-smoke"))]
mod android_prefix;

#[cfg(any(target_os = "android", test, feature = "android-jni-smoke"))]
mod android_display;
