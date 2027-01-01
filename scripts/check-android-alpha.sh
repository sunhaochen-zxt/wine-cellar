#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Validate a locally assembled, signed ARM64 alpha without executing on a phone.
set -euo pipefail
[[ $# == 2 ]] || { echo "Usage: $0 APK VERIFIED_BOX64_PROBE_APK" >&2; exit 2; }
sdk=${ANDROID_SDK_ROOT:?Set ANDROID_SDK_ROOT}; bt="$sdk/build-tools/36.0.0"
apk=$(realpath "$1"); probe=$(realpath "$2"); work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
"$bt/apksigner" verify --verbose --print-certs "$apk"
"$bt/zipalign" -c -P 16 4 "$apk"
"$bt/aapt2" dump badging "$apk" > "$work/badging"
grep -E "package: name='org.winecellar.app'" "$work/badging"
grep -E "minSdkVersion:'31'" "$work/badging"
grep -E "targetSdkVersion:'36'" "$work/badging"
grep -E "native-code: 'arm64-v8a'" "$work/badging"
"$bt/aapt2" dump permissions "$apk"
python3 - "$apk" "$probe" <<'PY'
import sys,zipfile,struct,hashlib
with zipfile.ZipFile(sys.argv[1]) as z, zipfile.ZipFile(sys.argv[2]) as probe:
 names=set(z.namelist()); prefix='lib/arm64-v8a/'
 for name in ['libapp.so','libflutter.so','libwine_cellar_core.so','libcellar_box64.so']:
  data=z.read(prefix+name); assert data[:6]==b'\x7fELF\x02\x01' and struct.unpack_from('<H',data,18)[0]==183,name
  print(name, len(data), hashlib.sha256(data).hexdigest())
 assert z.read(prefix+'libcellar_box64.so')==probe.read(prefix+'libcellar_box64.so'),'translator changed'
 assert not any(n.startswith('lib/') and not n.startswith(prefix) for n in names),'unexpected ABI'
 for name in ['assets/flutter_assets/AssetManifest.bin','assets/flutter_assets/assets/l10n/zh_CN.json','assets/box64/BOX64-LICENSE.txt','assets/box64/BOX64-SOURCE.txt','classes.dex']:
  assert name in names,name
 dex=z.read('classes.dex')
 for marker in [b'Lorg/winecellar/app/NativeCore;',b'nativeOpenWithRuntime',b'nativeCall']:
  assert marker in dex,marker
 print('APK archive preflight PASS; JNI entry names retained')
PY
sha256sum "$apk"
