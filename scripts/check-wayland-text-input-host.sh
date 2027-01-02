#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
[[ $# == 2 ]] || { echo "Usage: $0 PINNED_PIPERELLA_CHECKOUT OUTPUT">&2;exit 2; }
root=$(cd "$(dirname "$0")/.."&&pwd)
p=$(realpath "$1");mkdir -p "$2";out=$(realpath "$2")
[[ $(git -C "$p" rev-parse HEAD) == df06380a7c3ec890baf8f8385de8237ce84541ed ]]
src="$root/core/tests/android_hangover_probe"; host="$src/host/text-input"
mkdir -p "$out/patched"
git -C "$p" archive HEAD | tar -x -C "$out/patched"
(cd "$out/patched" && git apply "$src/text-input-focus.patch")
cpp="$out/patched/android/src/main/cpp"
cp "$host/test.cpp" "$host/labwc.h" "$cpp/text_input.cpp" "$out/"
inc="$cpp/prebuilts/arm64-v8a/include";protos="$cpp/protocols"
cc -I"$inc" -I"$protos" -c "$protos/text-input-protocol.c" -o "$out/protocol.o"
g++ -std=c++17 -Wall -Wextra -Werror -I"$host" -I"$inc" -I"$protos" "$out/test.cpp" "$out/protocol.o" -Wl,-l:libwayland-server.so.0 -o "$out/test"
"$out/test"
