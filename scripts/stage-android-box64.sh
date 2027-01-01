#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Extract only the verified package-installed ARM64 translator from a locally
# built CPU probe APK; no writable-runtime executable or third-party download.
set -euo pipefail
[[ $# == 4 ]] || { echo "Usage: $0 CPU_PROBE_APK EXPECTED_SHA256 JNI_DIR ASSETS_DIR" >&2;exit 2; }
apk=$(realpath "$1");expected="$2";out=$(realpath -m "$3"); notices=$(realpath -m "$4")
[[ "$expected" =~ ^[a-f0-9]{64}$ ]] || exit 2
echo "$expected  $apk" | sha256sum -c
mkdir -p "$out/arm64-v8a"
temp=$(mktemp);trap 'rm -f "$temp"' EXIT
unzip -p "$apk" lib/arm64-v8a/libcellar_box64.so > "$temp"
python3 - "$temp" <<'PY'
import sys,struct
p=open(sys.argv[1],'rb').read(64)
assert p[:6]==b'\x7fELF\x02\x01' and struct.unpack_from('<H',p,18)[0]==183
PY
cp "$temp" "$out/arm64-v8a/libcellar_box64.so"

mkdir -p "$notices/box64"
for name in BOX64-LICENSE.txt BOX64-SOURCE.txt; do
    unzip -p "$apk" "assets/$name" > "$notices/box64/$name"
done
# The exact device-tested Bionic probe used older asset names for the same
# two checked-in patches. Preserve notices and reject any different patch.
repo=$(cd "$(dirname "$0")/.." && pwd)
patches="$repo/core/tests/android_box64_probe/patches"
for pair in '0001-android-keep-glibc-start-main.patch:BOX64-PATCH.diff' '0002-android-glibc-basic-compat.patch:BOX64-GLIBC-PATCH.diff'; do
    name=${pair%%:*}; legacy=${pair#*:}
    if ! unzip -p "$apk" "assets/$name" > "$temp" 2>/dev/null; then
        unzip -p "$apk" "assets/$legacy" > "$temp"
    fi
    cmp "$temp" "$patches/$name"
    cp "$temp" "$notices/box64/$name"
done
