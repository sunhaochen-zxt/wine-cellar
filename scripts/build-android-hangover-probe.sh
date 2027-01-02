#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# A separate graphical runner test. All native Wine/Termux ELFs are APK libraries.
set -euo pipefail
[[ $# == 8 ]] || { echo "Usage: $0 WAYLAND_APK SDK NDK ECJ NATIVE_STAGE ARCHIVE BUILD_DIR KEYSTORE" >&2;exit 2; }
wayland=$(realpath "$1");sdk=$(realpath "$2");ndk=$(realpath "$3");ecj=$(realpath "$4");stage=$(realpath "$5");archive=$(realpath "$6");mkdir -p "$7";out=$(realpath "$7");key=$(realpath -m "$8")
root=$(cd "$(dirname "$0")/.."&&pwd);src="$root/core/tests/android_hangover_probe";bridge="$root/core/tests/android_wayland_probe/java/com/piperella/compositor/CompositorEngine.java"
echo "f08ad301f83dd12be25cb07442e39ff9ee32a2e63a4bee8937c9089878df4347  $wayland"|sha256sum -c -
echo "09cc7c2f43a1607d64b5f79e916939d0fefc8e1d094d09aee923abc4b8608793  $archive"|sha256sum -c -
buildtools="$sdk/build-tools/android-16";[[ -x "$buildtools/aapt2" ]]||buildtools="$sdk/build-tools/36.0.0"
platform="$sdk/platforms/android-36/android.jar";llvm="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
mkdir -p "$out/apk/lib/arm64-v8a" "$out/apk/assets" "$out/classes" "$out/dex"
# Reuse the exact device-tested, repaired compositor and its own dependencies.
unzip -oq "$wayland" 'lib/arm64-v8a/*' 'assets/licenses/*' -d "$out/apk"
rm -f "$out/apk/lib/arm64-v8a/libcellar_wl_probe.so"
cp "$stage/lib/arm64-v8a/"*.so "$out/apk/lib/arm64-v8a/"
cp "$stage/assets/native-layout.tsv" "$out/apk/assets/"
cp -r "$stage/assets/preflight-nls" "$out/apk/assets/"
"$llvm/aarch64-linux-android35-clang" -shared -fPIC -O2 -Wall -Wextra -Werror -Wl,-z,max-page-size=16384 \
    "$src/relocate.c" -ldl -o "$out/apk/lib/arm64-v8a/libcellar_ho_relocate.so"
"$root/scripts/build-android-core.sh" "$out/apk/lib" "$ndk"
"$llvm/llvm-strip" --strip-unneeded "$out/apk/lib/arm64-v8a/libwine_cellar_core.so"
java -jar "$ecj" -1.8 -proc:none -bootclasspath "$platform" -classpath "$buildtools/core-lambda-stubs.jar" \
    -d "$out/classes" "$bridge" $(find "$src/java" -name '*.java' -type f|sort)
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
