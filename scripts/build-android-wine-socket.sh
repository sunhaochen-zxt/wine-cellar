#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Build only version-matched x86-64 Wine Unix client and server with upstream Android socket layout.
set -euo pipefail
[[ $# == 2 ]] || { echo "Usage: $0 WINE_10_SOURCE NEW_OUTPUT_DIR" >&2;exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
wine=$(realpath "$1");out=$(realpath -m "$2")
rev=b073859675060c9211fcbccfd90e4e87520dc2c2
[[ $(git -C "$wine" rev-parse HEAD) == "$rev" && -z $(git -C "$wine" status --porcelain --untracked-files=no) ]] || { echo "Expected clean Wine 10.0 source" >&2;exit 1; }
[[ ! -e "$out" ]] || { echo "Choose fresh output directory" >&2;exit 1; }
mkdir -p "$out"
work=$(mktemp -d)
trap 'git -C "$wine" worktree remove --force "$work/src" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT
git -C "$wine" worktree add --detach "$work/src" "$rev"
git -C "$work/src" apply "$root/core/tests/android_wine_probe/patches/wine-prefix-socket.patch"
mkdir "$work/b";cd "$work/b"
# The diagnostic keeps the publisher's PE files and other Unix DLLs.
CFLAGS="-O2 -DWINE_CELLAR_PREFIX_SOCKET" "$work/src/configure" \
 --enable-win64 --without-mingw --disable-tests --without-x --without-wayland \
 --without-vulkan --without-opengl --without-alsa --without-pulse --without-freetype --without-fontconfig
make -j"${JOBS:-4}" server/wineserver dlls/ntdll/ntdll.so
cp server/wineserver dlls/ntdll/ntdll.so "$out/"
cp "$work/src/COPYING.LIB" "$out/WINE-COPYING.LIB"
printf 'Wine 10.0 source %s\nhttps://github.com/wine-mirror/wine/tree/%s\n' "$rev" "$rev" > "$out/WINE-SOURCE.txt"
(cd "$out"; sha256sum wineserver ntdll.so > SHA256SUMS)
