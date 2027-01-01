#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Build a small, independent target-36 Android diagnostic using only SDK/NDK
# tools. It is not the Wine Cellar APK and does not bundle Wine.
set -euo pipefail
if [[ $# != 1 ]]; then
    echo "Usage: $0 OUTPUT_APK (set ANDROID_SDK_ROOT and JAVA_HOME)" >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/core/tests/android_runtime_probe"
sdk=${ANDROID_SDK_ROOT:?Set ANDROID_SDK_ROOT}
java=${JAVA_HOME:?Set JAVA_HOME}
out=$(realpath -m "$1")
[[ ! -e "$out" ]] || { echo "Refusing to overwrite $out" >&2; exit 1; }
mkdir -p "$(dirname "$out")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export PATH="$java/bin:$PATH"
bt="$sdk/build-tools/36.0.0"
ndk="$sdk/ndk/28.2.13676358/toolchains/llvm/prebuilt/linux-x86_64/bin"
jar="$sdk/platforms/android-36/android.jar"
mkdir -p "$work"/{classes,dex,lib/arm64-v8a}
# Native executable (PIE) is installed into PackageManager's nativeLibraryDir.
# Do not execute native files extracted to an app's writable filesDir.
"$ndk/aarch64-linux-android28-clang" -std=c17 -D_GNU_SOURCE -Wall -Wextra -Werror \
    -fPIE -pie -O2 -Wl,-z,relro,-z,now -o "$work/lib/arm64-v8a/libcellar_probe.so" "$src/probe.c" -ldl
"$ndk/llvm-strip" "$work/lib/arm64-v8a/libcellar_probe.so"
"$ndk/llvm-readelf" -lW "$work/lib/arm64-v8a/libcellar_probe.so" | grep -E 'INTERP|LOAD'
javac --release 17 -encoding UTF-8 -cp "$jar" -d "$work/classes" \
    "$src/org/winecellar/runtimeprobe/ProbeActivity.java"
"$bt/d8" --release --min-api 28 --lib "$jar" --output "$work/dex" \
    "$work/classes/org/winecellar/runtimeprobe/ProbeActivity.class"
"$bt/aapt2" link -o "$work/unsigned.apk" --manifest "$src/AndroidManifest.xml" -I "$jar"
python3 - "$work" <<'PY'
import sys, zipfile, pathlib
root=pathlib.Path(sys.argv[1])
with zipfile.ZipFile(root/'unsigned.apk','a',compression=zipfile.ZIP_STORED) as z:
    z.write(root/'dex/classes.dex','classes.dex')
    z.write(root/'lib/arm64-v8a/libcellar_probe.so','lib/arm64-v8a/libcellar_probe.so')
PY
"$bt/zipalign" -P 16 -f 4 "$work/unsigned.apk" "$work/aligned.apk"
keytool -genkeypair -keystore "$work/probe.jks" -storepass android -keypass android \
    -alias probe -dname "CN=Wine Cellar Development Probe" -keyalg RSA -keysize 2048 -validity 3650 -noprompt
"$bt/apksigner" sign --ks "$work/probe.jks" --ks-pass pass:android \
    --key-pass pass:android --out "$out" "$work/aligned.apk"
"$bt/apksigner" verify --verbose "$out"
"$bt/zipalign" -c -P 16 4 "$out"
"$bt/aapt2" dump badging "$out" | head -20
sha256sum "$out"
