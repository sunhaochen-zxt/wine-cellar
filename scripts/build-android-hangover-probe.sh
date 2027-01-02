#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# A separate graphical runner test. All native Wine/Termux ELFs are APK libraries.
set -euo pipefail
[[ $# == 9 ]] || { echo "Usage: $0 WAYLAND_APK SDK NDK ECJ NATIVE_STAGE ARCHIVE BUILD_DIR KEYSTORE PIPERELLA_CHECKOUT" >&2;exit 2; }
wayland=$(realpath "$1");sdk=$(realpath "$2");ndk=$(realpath "$3");ecj=$(realpath "$4");stage=$(realpath "$5");archive=$(realpath "$6");mkdir -p "$7";out=$(realpath "$7");key=$(realpath -m "$8");piperella=$(realpath "$9")
root=$(cd "$(dirname "$0")/.."&&pwd);src="$root/core/tests/android_hangover_probe";bridge="$root/core/tests/android_wayland_probe/java/com/piperella/compositor/CompositorEngine.java"
echo "f08ad301f83dd12be25cb07442e39ff9ee32a2e63a4bee8937c9089878df4347  $wayland"|sha256sum -c -
echo "09cc7c2f43a1607d64b5f79e916939d0fefc8e1d094d09aee923abc4b8608793  $archive"|sha256sum -c -
buildtools="$sdk/build-tools/android-16";[[ -x "$buildtools/aapt2" ]]||buildtools="$sdk/build-tools/36.0.0"
platform="$sdk/platforms/android-36/android.jar";llvm="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
mkdir -p "$out/apk/lib/arm64-v8a" "$out/apk/assets" "$out/classes" "$out/dex"
# Reuse the exact device-tested, repaired compositor and its own dependencies.
unzip -oq "$wayland" 'lib/arm64-v8a/*' 'assets/licenses/*' -d "$out/apk"
rm -f "$out/apk/lib/arm64-v8a/libcellar_wl_probe.so"
# Rebuild the same pinned compositor with the proven recovery patch plus
# correct viewport validation for newly attached client buffers.
[[ $(git -C "$piperella" rev-parse HEAD) == df06380a7c3ec890baf8f8385de8237ce84541ed ]]
patched="$out/piperella-patched"
mkdir -p "$patched" "$out/empty-aidl"
git -C "$piperella" archive HEAD | tar -x -C "$patched"
(cd "$patched" && git apply "$root/core/tests/android_wayland_probe/patches/piperella-context-recreation.patch" && git apply "$src/viewport-pending-buffer.patch" && git apply "$src/text-input-focus.patch")
cmake="$sdk/cmake/3.22.1/bin"
"$cmake/cmake" -S "$patched/android/src/main/cpp" -B "$out/piperella-build" -G Ninja -DCMAKE_MAKE_PROGRAM="$cmake/ninja"     -DCMAKE_TOOLCHAIN_FILE="$ndk/build/cmake/android.toolchain.cmake" -DANDROID_ABI=arm64-v8a     -DANDROID_PLATFORM=android-35 -DANDROID_STL=c++_shared -DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON     -DCMAKE_BUILD_TYPE=Release -Daidl_source_output_dir="$out/empty-aidl"
"$cmake/cmake" --build "$out/piperella-build" -j 5
cp "$out/piperella-build/libpiperella_compositor.so" "$out/apk/lib/arm64-v8a/"
"$llvm/llvm-strip" --strip-unneeded "$out/apk/lib/arm64-v8a/libpiperella_compositor.so"

cp "$stage/lib/arm64-v8a/"*.so "$out/apk/lib/arm64-v8a/"
cp "$stage/assets/native-layout.tsv" "$out/apk/assets/"
cp -r "$stage/assets/preflight-nls" "$out/apk/assets/"
"$root/scripts/build-android-gui-pe-probes.sh" "$ndk" "$out/gui-pe"
mkdir -p "$out/apk/assets/gui-probes"
cp "$out/gui-pe"/cellar-gui-*.exe "$out/apk/assets/gui-probes/"
"$llvm/aarch64-linux-android35-clang" -shared -fPIC -O2 -Wall -Wextra -Werror -Wl,-z,max-page-size=16384 \
    "$src/relocate.c" -ldl -o "$out/apk/lib/arm64-v8a/libcellar_ho_relocate.so"
"$root/scripts/build-android-core.sh" "$out/apk/lib" "$ndk"
"$llvm/llvm-strip" --strip-unneeded "$out/apk/lib/arm64-v8a/libwine_cellar_core.so"
java -jar "$ecj" -1.8 -proc:none -bootclasspath "$platform" -classpath "$buildtools/core-lambda-stubs.jar" \
    -d "$out/classes" "$bridge" "$(dirname "$bridge")/SurfaceProvider.java" $(find "$src/java" -name '*.java' -type f|sort)
"$buildtools/d8" --lib "$platform" --min-api 36 --output "$out/dex" $(find "$out/classes" -name '*.class' -type f|sort)
cp "$out/dex/classes.dex" "$out/apk/"
printf 'Hangover builder: https://github.com/piperella/Piperella-Hangover-Bionic/releases/tag/hangover-bionic-11.9-build19\nWine/Hangover: https://github.com/AndreRH/hangover\nTermux package sources: https://github.com/termux/termux-packages\n' > "$out/apk/assets/licenses/HANGOVER-SOURCE.txt"
"$buildtools/aapt2" link -o "$out/base.apk" -I "$platform" --manifest "$src/AndroidManifest.xml" --min-sdk-version 36 --target-sdk-version 36
cp "$out/base.apk" "$out/unsigned.apk"
(cd "$out/apk"&&zip -q -9 "$out/unsigned.apk" classes.dex -r assets lib)
"$buildtools/zipalign" -P 16 -f 4 "$out/unsigned.apk" "$out/aligned.apk"
mkdir -p "$(dirname "$key")"
if [[ ! -f "$key" ]];then keytool -genkeypair -keystore "$key" -storepass android -alias androiddebugkey -keypass android -dname 'CN=Wine Cellar Hangover Diagnostic,O=Wine Cellar,C=US' -keyalg RSA -keysize 2048 -validity 10000;fi
"$buildtools/apksigner" sign --ks "$key" --ks-pass pass:android --ks-key-alias androiddebugkey --key-pass pass:android --out "$out/wine-cellar-hangover-probe.apk" "$out/aligned.apk"
"$buildtools/apksigner" verify --verbose "$out/wine-cellar-hangover-probe.apk"
"$buildtools/zipalign" -c -P 16 4 "$out/wine-cellar-hangover-probe.apk"
"$buildtools/aapt2" dump badging "$out/wine-cellar-hangover-probe.apk"|head -18
sha256sum "$out/wine-cellar-hangover-probe.apk"
