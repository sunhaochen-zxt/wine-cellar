#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
if [[ $# != 2 ]]; then
    echo "Usage: $0 OUTPUT_DIRECTORY NDK_DIRECTORY" >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
out=$1
ndk=$2
# First supported build host is Linux x86-64. Compile to the same minimum API
# as the Android manifest, and use NDK r28+ for 16 KiB ELF alignment.
bin="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
cc="$bin/aarch64-linux-android28-clang"
[[ -x "$cc" ]] || { echo "Missing Android NDK ARM64 compiler: $cc" >&2; exit 1; }
export CC_aarch64_linux_android="$cc"
export AR_aarch64_linux_android="$bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$cc"
# Keep deterministic locked source dependencies; allow caller to set CARGO_HOME.
cd "$root"
cargo build --locked --manifest-path core/Cargo.toml --target aarch64-linux-android --release --lib
target_dir=${CARGO_TARGET_DIR:-"$root/core/target"}
mkdir -p "$out/arm64-v8a"
install -m 0755 "$target_dir/aarch64-linux-android/release/libwine_cellar_core.so" "$out/arm64-v8a/libwine_cellar_core.so"
