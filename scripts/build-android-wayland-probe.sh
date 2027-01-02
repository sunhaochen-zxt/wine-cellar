#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Build display-only diagnostic using an exact upstream Piperella source checkout.
set -euo pipefail
if [[ $# != 6 ]]; then
    echo "Usage: $0 PIPERELLA_CHECKOUT ANDROID_SDK NDK_DIR ECJ_JAR BUILD_DIR KEYSTORE" >&2; exit 2
fi
piperella=$(realpath "$1"); sdk=$(realpath "$2"); ndk=$(realpath "$3"); ecj=$(realpath "$4")
mkdir -p "$5"; out=$(realpath "$5"); key=$(realpath -m "$6")
root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/core/tests/android_wayland_probe"
required=df06380a7c3ec890baf8f8385de8237ce84541ed
[[ $(git -C "$piperella" rev-parse HEAD) == "$required" ]] || { echo "Wrong Piperella revision" >&2; exit 1; }
[[ -z $(git -C "$piperella" status --porcelain --untracked-files=no) ]] || { echo "Modified Piperella source" >&2; exit 1; }
# Build a disposable copy of the pinned upstream with the audited lifecycle fix.
# Keep the actual checkout pristine.
patched="$out/piperella-patched"
mkdir -p "$patched"
git -C "$piperella" archive HEAD | tar -x -C "$patched"
(cd "$patched" && git apply --check "$src/patches/piperella-context-recreation.patch" && git apply "$src/patches/piperella-context-recreation.patch")
buildtools="$sdk/build-tools/android-16"
[[ -x "$buildtools/aapt2" ]] || buildtools="$sdk/build-tools/36.0.0"
platform="$sdk/platforms/android-36/android.jar"
cmake="$sdk/cmake/3.22.1/bin"
llvm="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
core="$patched/android/src/main/cpp"
prebuilt="$core/prebuilts/arm64-v8a"
proto="$piperella/examples/test-app/app/src/main/cpp/protocols-client"
mkdir -p "$out/empty-aidl" "$out/classes" "$out/dex" "$out/apk/lib/arm64-v8a" "$out/apk/assets/licenses"
"$cmake/cmake" -S "$core" -B "$out/native" -G Ninja -DCMAKE_MAKE_PROGRAM="$cmake/ninja" \
    -DCMAKE_TOOLCHAIN_FILE="$ndk/build/cmake/android.toolchain.cmake" \
    -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-35 -DANDROID_STL=c++_shared \
    -DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON -DCMAKE_BUILD_TYPE=Release \
    -Daidl_source_output_dir="$out/empty-aidl"
"$cmake/cmake" --build "$out/native" -j 5
lib="$out/apk/lib/arm64-v8a"
cp "$out/native/libpiperella_compositor.so" "$lib/"
cp "$prebuilt/lib/"{libwayland-client.so,libwayland-server.so,libxkbcommon.so} "$lib/"
cp "$ndk/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so" "$lib/"
"$llvm/aarch64-linux-android35-clang" -D_GNU_SOURCE -Wall -Wextra -Werror -Os -fPIE -pie \
    -Wl,-z,max-page-size=16384 -Wl,-rpath,'$ORIGIN' \
    -I"$prebuilt/include" -I"$proto" "$src/client.c" "$proto/xdg-shell-protocol.c" \
    -L"$prebuilt/lib" -lwayland-client -o "$lib/libcellar_wl_probe.so"
"$llvm/llvm-strip" --strip-unneeded "$lib/libpiperella_compositor.so" "$lib/libcellar_wl_probe.so"
# ECJ is used in place of javac on minimal hosts.
java -jar "$ecj" -1.8 -proc:none -bootclasspath "$platform" \
  -classpath "$buildtools/core-lambda-stubs.jar" -d "$out/classes" \
  $(find "$src/java" -name '*.java' -type f | sort)
"$buildtools/d8" --lib "$platform" --min-api 36 --output "$out/dex" \
  $(find "$out/classes" -name '*.class' -type f | sort)
cp "$out/dex/classes.dex" "$out/apk/"
cp "$root/LICENSE" "$out/apk/assets/licenses/Wine-Cellar-GPL-3.0.txt"
cp "$piperella/LICENSE" "$out/apk/assets/licenses/Piperella-GPL-3.0.txt"
cp "$piperella/THIRD_PARTY_NOTICES.md" "$out/apk/assets/licenses/"
cp "$piperella/licenses/"*.txt "$out/apk/assets/licenses/"
printf 'Piperella source: https://github.com/Piperella/Piperella-Wayland-Compositor/tree/%s\nWine Cellar source and context-recreation patch: https://github.com/sunhaochen-zxt/wine-cellar/tree/android-dev/core/tests/android_wayland_probe\n' "$required" > "$out/apk/assets/licenses/SOURCE.txt"
"$buildtools/aapt2" link -o "$out/base.apk" -I "$platform" --manifest "$src/AndroidManifest.xml" --min-sdk-version 36 --target-sdk-version 36
cp "$out/base.apk" "$out/unsigned.apk"
(cd "$out/apk" && zip -q -9 "$out/unsigned.apk" classes.dex -r assets lib)
"$buildtools/zipalign" -P 16 -f 4 "$out/unsigned.apk" "$out/aligned.apk"
mkdir -p "$(dirname "$key")"
if [[ ! -f "$key" ]]; then
    keytool -genkeypair -keystore "$key" -storepass android -alias androiddebugkey -keypass android \
      -dname 'CN=Wine Cellar Wayland Diagnostic, O=Wine Cellar, C=US' -keyalg RSA -keysize 2048 -validity 10000
fi
"$buildtools/apksigner" sign --ks "$key" --ks-pass pass:android --ks-key-alias androiddebugkey \
    --key-pass pass:android --out "$out/wine-cellar-wayland-probe.apk" "$out/aligned.apk"
"$buildtools/apksigner" verify --verbose "$out/wine-cellar-wayland-probe.apk"
"$buildtools/zipalign" -c -P 16 4 "$out/wine-cellar-wayland-probe.apk"
"$buildtools/aapt2" dump badging "$out/wine-cellar-wayland-probe.apk" | head -18
sha256sum "$out/wine-cellar-wayland-probe.apk"
