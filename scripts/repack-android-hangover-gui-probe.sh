#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Fast data-preserving upgrade: keep all V6 native libraries and add two
# deterministic Windows GUI probe assets. No Android native code changes.
set -euo pipefail
[[ $# == 6 ]] || { echo "Usage: $0 V6_APK SDK NDK ECJ OUT KEYSTORE">&2;exit 2; }
base=$(realpath "$1");sdk=$(realpath "$2");ndk=$(realpath "$3");ecj=$(realpath "$4")
mkdir -p "$5";out=$(realpath "$5");key=$(realpath "$6");[[ -f "$key" ]]
root=$(cd "$(dirname "$0")/.."&&pwd);src="$root/core/tests/android_hangover_probe"
bridge="$root/core/tests/android_wayland_probe/java/com/piperella/compositor"
echo "2e39dff688170d3dd59a4e914806df6b7e1daa2e1ae1787d9f8a95139295e69c  $base"|sha256sum -c -
bt="$sdk/build-tools/android-16";[[ -x "$bt/aapt2" ]]||bt="$sdk/build-tools/36.0.0"
platform="$sdk/platforms/android-36/android.jar"
mkdir -p "$out/apk" "$out/classes" "$out/dex"
unzip -oq "$base" 'lib/arm64-v8a/*' 'assets/*' -d "$out/apk"
"$root/scripts/build-android-gui-pe-probes.sh" "$ndk" "$out/gui-pe"
mkdir -p "$out/apk/assets/gui-probes"
cp "$out/gui-pe"/cellar-gui-*.exe "$out/apk/assets/gui-probes/"
java -jar "$ecj" -1.8 -proc:none -bootclasspath "$platform" -classpath "$bt/core-lambda-stubs.jar" \
  -d "$out/classes" "$bridge/CompositorEngine.java" "$bridge/SurfaceProvider.java" $(find "$src/java" -name '*.java' -type f|sort)
"$bt/d8" --lib "$platform" --min-api 36 --output "$out/dex" $(find "$out/classes" -name '*.class' -type f|sort)
cp "$out/dex/classes.dex" "$out/apk/"
"$bt/aapt2" link -o "$out/base.apk" -I "$platform" --manifest "$src/AndroidManifest.xml" --min-sdk-version 36 --target-sdk-version 36
cp "$out/base.apk" "$out/unsigned.apk"
(cd "$out/apk" && zip -q -9 "$out/unsigned.apk" classes.dex -r assets lib)
"$bt/zipalign" -P 16 -f 4 "$out/unsigned.apk" "$out/aligned.apk"
apk="$out/wine-cellar-wayland-gui-v7.apk"
"$bt/apksigner" sign --ks "$key" --ks-pass pass:android --ks-key-alias androiddebugkey --key-pass pass:android --out "$apk" "$out/aligned.apk"
"$bt/apksigner" verify --verbose "$apk"
"$bt/zipalign" -c -P 16 4 "$apk"
test "$("$bt/apksigner" verify --print-certs "$base"|grep 'certificate SHA-256 digest:')" = "$("$bt/apksigner" verify --print-certs "$apk"|grep 'certificate SHA-256 digest:')"
python3 - "$base" "$apk" "$out/gui-pe" <<'PY'
import hashlib,sys,zipfile,pathlib
with zipfile.ZipFile(sys.argv[1]) as a,zipfile.ZipFile(sys.argv[2]) as b:
    def payload(z):
        return {n:hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist() if not n.endswith('/') and n.startswith(('assets/','lib/'))}
    assert b.testzip() is None
    old,new=payload(a),payload(b)
    assert all(new.get(n)==v for n,v in old.items())
    added=set(new)-set(old)
    assert added=={'assets/gui-probes/cellar-gui-x86.exe','assets/gui-probes/cellar-gui-x64.exe'}
    for n in added:assert b.read(n)==(pathlib.Path(sys.argv[3])/n.rsplit('/',1)[1]).read_bytes()
    print('PAYLOAD_IDENTICAL',len(old),'NEW_GUI_ASSETS',len(added))
PY
"$bt/aapt2" dump badging "$apk"|head -12
sha256sum "$apk"
