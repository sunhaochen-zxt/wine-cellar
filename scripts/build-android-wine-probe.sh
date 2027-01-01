#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Standalone app imports one exact Wine archive through SAF; no runtime download inside app.
set -euo pipefail
[[ $# == 7 ]] || { echo "Usage: $0 BOX64_PROBE_2_APK PATCHED_WINE_DIR XZ_JAR XZ_LICENSE GCC_RUNTIME GCC_COPYRIGHT NEW_APK" >&2;exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/core/tests/android_wine_probe"
box=$(realpath "$1"); wine=$(realpath "$2"); xz=$(realpath "$3"); xzlicense=$(realpath "$4"); gcc=$(realpath "$5"); gcccopyright=$(realpath "$6"); out=$(realpath -m "$7")
[[ ! -e "$out" ]] || { echo "Refusing to overwrite output" >&2;exit 1; }
echo "${BOX64_PROBE_SHA256:?Set tested or locally built compatibility CPU probe APK SHA-256}  $box" | sha256sum -c
echo "95c63c1a55b22dd6453890a419cc1a640f790bbf7d8ae82db1e30aefefb08888  $xz" | sha256sum -c
echo "30c61ab012a4241bed033725a09b61f5fdd3bb7df95ee852d0b096520524c7af  $gcc" | sha256sum -c
(cd "$wine";sha256sum -c SHA256SUMS)
sdk=${ANDROID_SDK_ROOT:?Set ANDROID_SDK_ROOT};export PATH="${JAVA_HOME:?Set JAVA_HOME}/bin:$PATH"
bin="$sdk/ndk/28.2.13676358/toolchains/llvm/prebuilt/linux-x86_64/bin";bt="$sdk/build-tools/36.0.0";jar="$sdk/platforms/android-36/android.jar"
work=$(mktemp -d);trap 'rm -rf "$work"' EXIT
mkdir -p "$(dirname "$out")" "$work"/{classes,dex,lib/arm64-v8a,assets}
"$bt/apksigner" verify "$box"
unzip -p "$box" lib/arm64-v8a/libcellar_box64.so > "$work/lib/arm64-v8a/libcellar_box64.so"
unzip -p "$box" assets/BOX64-LICENSE.txt > "$work/assets/BOX64-LICENSE.txt"
unzip -p "$box" assets/BOX64-SOURCE.txt > "$work/assets/BOX64-SOURCE.txt"
unzip -p "$box" assets/0001-android-keep-glibc-start-main.patch > "$work/assets/BOX64-PATCH.diff"
unzip -p "$box" assets/0002-android-glibc-basic-compat.patch > "$work/assets/BOX64-GLIBC-PATCH.diff"
cmp "$work/assets/BOX64-PATCH.diff" "$root/core/tests/android_box64_probe/patches/0001-android-keep-glibc-start-main.patch"
cmp "$work/assets/BOX64-GLIBC-PATCH.diff" "$root/core/tests/android_box64_probe/patches/0002-android-glibc-basic-compat.patch"
"$bin/llvm-nm" --defined-only -D "$work/lib/arm64-v8a/libcellar_box64.so" > "$work/symbols"
for symbol in my___libc_init my___libc_start_main my___errno_location my___assert_fail my___assert_perror_fail my___ctype_b_loc my___ctype_tolower_loc my___ctype_toupper_loc; do
    grep -E " T ${symbol}\$" "$work/symbols"
done
cc -O2 -Wall -Wextra -Werror -pthread "$src/guest_glibc_abi.c" -o "$work/assets/guest_glibc_abi"
LC_ALL=C "$work/assets/guest_glibc_abi"
cp "$wine"/{wineserver,ntdll.so,WINE-COPYING.LIB,WINE-SOURCE.txt,SHA256SUMS} "$work/assets/"
cp "$src/patches/wine-prefix-socket.patch" "$work/assets/"
cp "$gcc" "$work/assets/libgcc_s.so.1";cp "$gcccopyright" "$work/assets/GCC-COPYRIGHT.txt"
printf 'Debian libgcc-s1 14.2.0-19\nSource: https://sources.debian.org/src/gcc-14/14.2.0-19/\n' > "$work/assets/GCC-SOURCE.txt"
cp "$xzlicense" "$work/assets/XZ-LICENSE.txt"
printf 'XZ for Java 1.10 (0BSD) https://github.com/tukaani-project/xz-java/tree/v1.10\n' > "$work/assets/XZ-SOURCE.txt"
printf 'LIBRARY kernel32.dll\nEXPORTS\nGetStdHandle\nWriteFile\nExitProcess\n' > "$work/x64.def"
printf 'LIBRARY kernel32.dll\nEXPORTS\nGetStdHandle@4\nWriteFile@20\nExitProcess@4\n' > "$work/x86.def"
"$bin/llvm-dlltool" -m i386:x86-64 -d "$work/x64.def" -l "$work/kernel64.lib"
"$bin/llvm-dlltool" -m i386 -k -d "$work/x86.def" -l "$work/kernel32.lib"
"$bin/clang" --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -c "$src/guest_pe.c" -o "$work/pe64.obj"
"$bin/lld-link" /subsystem:console /entry:entry /nodefaultlib /machine:x64 /out:"$work/assets/pe64.exe" "$work/pe64.obj" "$work/kernel64.lib"
"$bin/clang" --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -c "$src/guest_pe.c" -o "$work/pe32.obj"
"$bin/lld-link" /subsystem:console /entry:entry /nodefaultlib /machine:x86 /out:"$work/assets/pe32.exe" "$work/pe32.obj" "$work/kernel32.lib"
# Exclude Java 9 multi-release optimizations and module descriptors from Android dex.
python3 - "$xz" "$work/xz-android.jar" <<'PY'
import sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as src,zipfile.ZipFile(sys.argv[2],'w',compression=zipfile.ZIP_DEFLATED) as dst:
    for name in src.namelist():
        if name.startswith('org/tukaani/') and name.endswith('.class'): dst.writestr(name,src.read(name))
PY
javac --release 17 -cp "$jar:$work/xz-android.jar" -d "$work/classes" "$src"/org/winecellar/wineprobe/*.java
mapfile -t classes < <(find "$work/classes" -type f -name '*.class')
"$bt/d8" --release --min-api 31 --lib "$jar" --output "$work/dex" "${classes[@]}" "$work/xz-android.jar"
"$bt/aapt2" link -o "$work/unsigned.apk" --manifest "$src/AndroidManifest.xml" -I "$jar" -A "$work/assets"
python3 - "$work" <<'PY'
from pathlib import Path
import zipfile,sys
p=Path(sys.argv[1])
with zipfile.ZipFile(p/'unsigned.apk','a',compression=zipfile.ZIP_DEFLATED,compresslevel=9) as z:
    for dex in sorted((p/'dex').glob('*.dex')): z.write(dex,dex.name)
    z.write(p/'lib/arm64-v8a/libcellar_box64.so','lib/arm64-v8a/libcellar_box64.so')
PY
"$bt/zipalign" -P 16 -f 4 "$work/unsigned.apk" "$work/aligned.apk"
# An optional private local development key supports in-place probe updates.
# Never publish or include it in the delivered ZIP.
key=${WINE_PROBE_KEYSTORE:-"$work/probe.jks"}
if [[ ! -f "$key" ]]; then
    mkdir -p "$(dirname "$key")"
    (umask 077;keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias probe -dname "CN=Wine Cellar Wine Development Probe" -keyalg RSA -keysize 2048 -validity 3650 -noprompt)
fi
"$bt/apksigner" sign --ks "$key" --ks-pass pass:android --key-pass pass:android --out "$out" "$work/aligned.apk"
"$bt/apksigner" verify --verbose "$out"
"$bt/zipalign" -c -P 16 4 "$out"
"$bt/aapt2" dump badging "$out" | head -16
"$bt/aapt2" dump permissions "$out"
sha256sum "$out"
