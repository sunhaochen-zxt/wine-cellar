#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Reuses V5 runner payload, replacing only the tested compositor, Java and
# manifest. Same diagnostic signer is mandatory for data-preserving upgrade.
set -euo pipefail
[[ $# == 6 ]] || { echo "Usage: $0 V5_APK SDK ECJ OUT KEYSTORE COMPOSITOR" >&2;exit 2; }
base=$(realpath "$1");sdk=$(realpath "$2");ecj=$(realpath "$3");mkdir -p "$4";out=$(realpath "$4");key=$(realpath "$5");compositor=$(realpath "$6");[[ -f "$key" ]]
root=$(cd "$(dirname "$0")/.."&&pwd)
src="$root/core/tests/android_hangover_probe"
bridge="$root/core/tests/android_wayland_probe/java/com/piperella/compositor"
echo "957af31d06367b357e5f7bdcbde49e0ca8acb4ca0199a1b791b318ca5b0b4882  $base"|sha256sum -c -
bt="$sdk/build-tools/android-16";[[ -x "$bt/aapt2" ]]||bt="$sdk/build-tools/36.0.0"
platform="$sdk/platforms/android-36/android.jar"
mkdir -p "$out/apk" "$out/classes" "$out/dex"
unzip -oq "$base" 'lib/arm64-v8a/*' 'assets/*' -d "$out/apk"
cp "$compositor" "$out/apk/lib/arm64-v8a/libpiperella_compositor.so"
readelf -h "$compositor" | grep 'AArch64' >/dev/null
for symbol in nativeCommitUtf8 nativeImeEpoch; do
    readelf -Ws "$compositor" | grep "Java_com_piperella_compositor_CompositorEngine_$symbol" >/dev/null
done
for method in nativeDispatchMotion nativeDispatchKey nativeDispatchScroll; do
    readelf -Ws "$out/apk/lib/arm64-v8a/libpiperella_compositor.so" | grep "Java_com_piperella_compositor_SurfaceProvider_$method" >/dev/null
done
java -jar "$ecj" -1.8 -proc:none -bootclasspath "$platform" -classpath "$bt/core-lambda-stubs.jar" \
  -d "$out/classes" "$bridge/CompositorEngine.java" "$bridge/SurfaceProvider.java" $(find "$src/java" -name '*.java' -type f|sort)
"$bt/d8" --lib "$platform" --min-api 36 --output "$out/dex" $(find "$out/classes" -name '*.class' -type f|sort)
cp "$out/dex/classes.dex" "$out/apk/"
"$bt/aapt2" link -o "$out/base.apk" -I "$platform" --manifest "$src/AndroidManifest.xml" --min-sdk-version 36 --target-sdk-version 36
cp "$out/base.apk" "$out/unsigned.apk"
(cd "$out/apk" && zip -q -9 "$out/unsigned.apk" classes.dex -r assets lib)
"$bt/zipalign" -P 16 -f 4 "$out/unsigned.apk" "$out/aligned.apk"
"$bt/apksigner" sign --ks "$key" --ks-pass pass:android --ks-key-alias androiddebugkey --key-pass pass:android --out "$out/wine-cellar-wayland-input-v6.apk" "$out/aligned.apk"
"$bt/apksigner" verify --verbose "$out/wine-cellar-wayland-input-v6.apk"
"$bt/zipalign" -c -P 16 4 "$out/wine-cellar-wayland-input-v6.apk"
python3 - "$base" "$out/wine-cellar-wayland-input-v6.apk" <<'PY'
import hashlib,sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as a,zipfile.ZipFile(sys.argv[2]) as b:
    def payload(z):
        return {n:hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist() if not n.endswith('/') and n.startswith(('assets/','lib/'))}
    assert b.testzip() is None
    old,new=payload(a),payload(b)
    assert old.keys()==new.keys()
    changed=[n for n in old if old[n]!=new[n]]
    assert changed==['lib/arm64-v8a/libpiperella_compositor.so'],changed
    print('UNCHANGED_RUNNER_ASSETS',len(old)-1,'COMPOSITOR_CHANGED',len(changed))
PY
"$bt/aapt2" dump badging "$out/wine-cellar-wayland-input-v6.apk" | head -12
sha256sum "$out/wine-cellar-wayland-input-v6.apk"
