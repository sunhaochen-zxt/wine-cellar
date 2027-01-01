#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Build a target-36 independent diagnostic with a patched MIT licensed Box64.
set -euo pipefail
if [[ $# != 2 ]]; then
    echo "Usage: $0 BOX64_SOURCE OUTPUT_APK" >&2
    echo "Set ANDROID_SDK_ROOT, JAVA_HOME; optional fresh BOX64_BUILD_DIR and JOBS" >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/core/tests/android_box64_probe"
box=$(realpath "$1")
expected=585183f5d39a8d19a62ca65f8f7ac8d5acda6703
[[ "$(git -C "$box" rev-parse HEAD)" == "$expected" ]] || {
    echo "Expected upstream Box64 v0.4.6 commit $expected" >&2; exit 1;
}
[[ -z "$(git -C "$box" status --porcelain --untracked-files=no)" ]] || {
    echo "Box64 source has tracked modifications" >&2; exit 1;
}
out=$(realpath -m "$2")
[[ ! -e "$out" ]] || { echo "Refusing to overwrite $out" >&2; exit 1; }
mkdir -p "$(dirname "$out")"
sdk=${ANDROID_SDK_ROOT:?Set ANDROID_SDK_ROOT}
java=${JAVA_HOME:?Set JAVA_HOME}
ndk="$sdk/ndk/28.2.13676358"
bin="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
bt="$sdk/build-tools/36.0.0"
jar="$sdk/platforms/android-36/android.jar"
work=$(mktemp -d)
# Patch an isolated worktree; the upstream checkout is never edited.
upstream="$box"
trap 'git -C "$upstream" worktree remove --force "$work/box64-src" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT
git -C "$upstream" worktree add --detach "$work/box64-src" "$expected"
box="$work/box64-src"
git -C "$box" apply --check "$src/patches/0001-android-keep-glibc-start-main.patch"
git -C "$box" apply "$src/patches/0001-android-keep-glibc-start-main.patch"
git -C "$box" apply --check "$src/patches/0002-android-glibc-basic-compat.patch"
git -C "$box" apply "$src/patches/0002-android-glibc-basic-compat.patch"
cc -Wall -Wextra -Werror -I "$box/src/include" "$src/host_ctype.c" -o "$work/host_ctype"
"$work/host_ctype"
export PATH="$java/bin:$PATH"
build=${BOX64_BUILD_DIR:-"$work/box64-build"}
[[ ! -f "$build/CMakeCache.txt" ]] || { echo "Choose a fresh build directory for the isolated source worktree" >&2; exit 1; }
cmake -S "$box" -B "$build" -G Ninja \
    -DCMAKE_TOOLCHAIN_FILE="$ndk/build/cmake/android.toolchain.cmake" \
    -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-31 -DANDROID=ON \
    -DARM_DYNAREC=ON -DBAD_SIGNAL=ON -DCMAKE_BUILD_TYPE=Release \
    -DHAVE_TRACE=OFF -DCI=OFF -DNO_LIB_INSTALL=ON -DNO_CONF_INSTALL=ON \
    -DCMAKE_EXE_LINKER_FLAGS=-Wl,--export-dynamic
cmake --build "$build" --target box64 -j"${JOBS:-4}"
mkdir -p "$work"/{classes,dex,lib/arm64-v8a,assets}
cp "$build/box64" "$work/lib/arm64-v8a/libcellar_box64.so"
"$bin/llvm-strip" "$work/lib/arm64-v8a/libcellar_box64.so"
"$bin/llvm-readelf" -lW "$work/lib/arm64-v8a/libcellar_box64.so" | grep -E 'INTERP|LOAD'
"$bin/llvm-readelf" -d "$work/lib/arm64-v8a/libcellar_box64.so" | grep NEEDED
# Reject a build missing either entry point in the dynamic symbol table.
"$bin/llvm-nm" -D --defined-only "$work/lib/arm64-v8a/libcellar_box64.so" > "$work/box64-symbols"
grep -E ' T my___libc_init$' "$work/box64-symbols"
grep -E ' T my___libc_start_main$' "$work/box64-symbols"
for symbol in my___errno_location my___assert_fail my___assert_perror_fail my___ctype_b_loc my___ctype_tolower_loc my___ctype_toupper_loc; do
    grep -E " T ${symbol}\$" "$work/box64-symbols"
done
# Linux x86-64 build host: create actual x86-64 guest binaries (not ARM64).
cc -std=c17 -Wall -Wextra -Werror -O2 -fPIE -pie -march=x86-64 -pthread \
    "$src/guest.c" -o "$work/assets/guest_glibc"
cc -nostdlib -static -Wl,--build-id=none "$src/guest_syscalls.S" -o "$work/assets/guest_syscalls"
CELLAR_TRANSLATOR_VALUE='x86 guest' "$work/assets/guest_glibc" 'with spaces' '测试 🍷' ''
"$work/assets/guest_syscalls"
# A Bionic x86-64 guest exercises the independent Android entry point.
"$bin/x86_64-linux-android31-clang" -std=c17 -Wall -Wextra -Werror -O2 \
    -fPIE -pie -march=x86-64 -pthread "$src/guest.c" -o "$work/assets/guest_bionic"
cp "$src/patches/"*.patch "$work/assets/"
cp "$box/LICENSE" "$work/assets/BOX64-LICENSE.txt"
printf 'Box64 v0.4.6, commit %s; local experimental guest glibc entry-point and basic Bionic compatibility patches\nhttps://github.com/ptitSeb/box64/tree/%s\n' "$expected" "$expected" > "$work/assets/BOX64-SOURCE.txt"
javac --release 17 -encoding UTF-8 -cp "$jar" -d "$work/classes" \
    "$src/org/winecellar/translatorprobe/TranslatorActivity.java"
"$bt/d8" --release --min-api 31 --lib "$jar" --output "$work/dex" \
    "$work/classes/org/winecellar/translatorprobe/TranslatorActivity.class"
"$bt/aapt2" link -o "$work/unsigned.apk" --manifest "$src/AndroidManifest.xml" -I "$jar" -A "$work/assets"
python3 - "$work" <<'PY'
import pathlib, sys, zipfile
root=pathlib.Path(sys.argv[1])
with zipfile.ZipFile(root/'unsigned.apk','a',compression=zipfile.ZIP_DEFLATED,compresslevel=9) as z:
    z.write(root/'dex/classes.dex','classes.dex')
    # extractNativeLibs=true: compressed installed native executable is valid.
    z.write(root/'lib/arm64-v8a/libcellar_box64.so','lib/arm64-v8a/libcellar_box64.so')
PY
"$bt/zipalign" -P 16 -f 4 "$work/unsigned.apk" "$work/aligned.apk"
keytool -genkeypair -keystore "$work/probe.jks" -storepass android -keypass android \
    -alias probe -dname "CN=Wine Cellar CPU Development Probe" -keyalg RSA -keysize 2048 -validity 3650 -noprompt
"$bt/apksigner" sign --ks "$work/probe.jks" --ks-pass pass:android \
    --key-pass pass:android --out "$out" "$work/aligned.apk"
"$bt/apksigner" verify --verbose "$out"
"$bt/zipalign" -c -P 16 4 "$out"
"$bt/aapt2" dump badging "$out" | head -20
"$bt/aapt2" dump permissions "$out"
sha256sum "$out"
