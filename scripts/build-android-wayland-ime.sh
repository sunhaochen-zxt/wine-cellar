#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Build only the updated compositor, not the already verified runner payload.
set -euo pipefail
[[ $# == 4 ]] || { echo "Usage: $0 PIPERELLA SDK NDK OUT">&2;exit 2; }
root=$(cd "$(dirname "$0")/.."&&pwd)
p=$(realpath "$1");sdk=$(realpath "$2");ndk=$(realpath "$3")
mkdir -p "$4";out=$(realpath "$4")
[[ $(git -C "$p" rev-parse HEAD) == df06380a7c3ec890baf8f8385de8237ce84541ed ]]
patched="$out/piperella-patched";mkdir -p "$patched" "$out/empty-aidl"
git -C "$p" archive HEAD | tar -x -C "$patched"
(cd "$patched" && git apply "$root/core/tests/android_wayland_probe/patches/piperella-context-recreation.patch" &&
 git apply "$root/core/tests/android_hangover_probe/viewport-pending-buffer.patch" &&
 git apply "$root/core/tests/android_hangover_probe/text-input-focus.patch")
c="$sdk/cmake/3.22.1/bin"
"$c/cmake" -S "$patched/android/src/main/cpp" -B "$out/piperella-build" -G Ninja -DCMAKE_MAKE_PROGRAM="$c/ninja" \
 -DCMAKE_TOOLCHAIN_FILE="$ndk/build/cmake/android.toolchain.cmake" -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-35 \
 -DANDROID_STL=c++_shared -DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON -DCMAKE_BUILD_TYPE=Release -Daidl_source_output_dir="$out/empty-aidl"
"$c/cmake" --build "$out/piperella-build" -j 6
cp "$out/piperella-build/libpiperella_compositor.so" "$out/libpiperella_compositor.so"
"$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip" --strip-unneeded "$out/libpiperella_compositor.so"
