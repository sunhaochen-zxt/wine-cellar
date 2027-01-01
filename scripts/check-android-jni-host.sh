#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cargo build --locked --manifest-path core/Cargo.toml --lib --features android-jni-smoke
javac -encoding UTF-8 -d "$work" core/tests/android_jni/org/winecellar/app/NativeCore.java
target=${CARGO_TARGET_DIR:-"$root/core/target"}
java -cp "$work" org.winecellar.app.NativeCore "$target/debug/libwine_cellar_core.so" "$work/library"
