#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Rebuild the native GTK runner and dynamic-colour plugin for a local
# x86_64 preview. Normal distribution still uses flutter build linux.
# GTK headers and matching runtime libraries must be present.
set -euo pipefail
[[ $# == 4 ]] || { echo "Usage: $0 FLUTTER_SDK PUB_CACHE FLUTTER_NOTICES_Z OUT" >&2; exit 2; }
sdk=$(realpath "$1"); cache=$(realpath "$2"); notices=$(realpath "$3"); out=$(realpath -m "$4")
root=$(cd "$(dirname "$0")/.." && pwd)
engine="$sdk/bin/cache/artifacts/engine/linux-x64-release"
plugin="$cache/hosted/pub.dev/dynamic_color-2.1.0/linux"
test -f "$plugin/dynamic_color_plugin.cc"
grep -q dynamic_color "$root/app/linux/flutter/generated_plugin_registrant.cc"
mkdir -p "$out/lib"
cp "$engine/libflutter_linux_gtk.so" "$out/lib/"
cp "$notices" "$out/NOTICES.Z"
read -ra cflags <<< "$(pkg-config --cflags gtk+-3.0)"
# A split, read-only SDK sysroot may omit .so symlinks; use explicit link
# flags for installed ABI-compatible runtime libraries instead of altering it.
read -ra links <<< "${CELLAR_GTK_LINK_FLAGS:-$(pkg-config --libs gtk+-3.0)}"
cxx="${CXX:-g++}"
"$cxx" -std=c++17 -O2 -DNDEBUG -fPIC -fvisibility=hidden -DFLUTTER_PLUGIN_IMPL -shared \
  "${cflags[@]}" -I"$engine" -I"$plugin/include" "$plugin/dynamic_color_plugin.cc" \
  -L"$out/lib" -lflutter_linux_gtk "${links[@]}" -Wl,-rpath,'$ORIGIN' -Wl,-z,defs \
  -o "$out/lib/libdynamic_color_plugin.so"
cd "$root/app/linux"
"$cxx" -std=c++17 -O2 -DNDEBUG -DAPPLICATION_ID='"io.github.sunhaochen_zxt.wine_cellar"' \
  "${cflags[@]}" -I"$engine" -I"$plugin/include" -I. \
  runner/main.cc runner/my_application.cc flutter/generated_plugin_registrant.cc \
  -L"$out/lib" -lflutter_linux_gtk -ldynamic_color_plugin "${links[@]}" \
  -Wl,-rpath,'$ORIGIN/lib' -Wl,-z,defs -o "$out/wine_cellar"
ldd -r "$out/wine_cellar" > "$out/ldd.txt"
if grep -E 'not found|undefined symbol' "$out/ldd.txt"; then exit 1; fi
echo "NATIVE_RUNNER_AND_DYNAMIC_COLOR_LINK_PASS"
