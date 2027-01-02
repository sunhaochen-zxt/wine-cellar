#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Use the already-installed NDK LLVM to build freestanding Windows PE images.
set -euo pipefail
[[ $# == 2 ]] || { echo "Usage: $0 NDK OUTPUT">&2;exit 2; }
root=$(cd "$(dirname "$0")/.."&&pwd);ndk=$(realpath "$1");mkdir -p "$2";out=$(realpath "$2")
llvm="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
src="$root/core/tests/android_hangover_probe/guest/gui_pe.c"
for m in x86 x64;do
  d="$out/$m";mkdir -p "$d"
  if [[ "$m" == x86 ]];then
    target=i686-pc-windows-msvc;machine=x86;dllmachine=i386
    printf 'LIBRARY USER32.dll\nEXPORTS\nMessageBoxW@16\n' > "$d/user32.def"
    printf 'LIBRARY KERNEL32.dll\nEXPORTS\nExitProcess@4\n' > "$d/kernel32.def"
  else
    target=x86_64-pc-windows-msvc;machine=x64;dllmachine=i386:x86-64
    printf 'LIBRARY USER32.dll\nEXPORTS\nMessageBoxW\n' > "$d/user32.def"
    printf 'LIBRARY KERNEL32.dll\nEXPORTS\nExitProcess\n' > "$d/kernel32.def"
  fi
  "$llvm/llvm-dlltool" -m "$dllmachine" -k -d "$d/user32.def" -l "$d/user32.lib"
  "$llvm/llvm-dlltool" -m "$dllmachine" -k -d "$d/kernel32.def" -l "$d/kernel32.lib"
  "$llvm/clang" --target="$target" -ffreestanding -fno-stack-protector -O2 -Wall -Wextra -Werror -c "$src" -o "$d/gui.obj"
  "$llvm/lld-link" /machine:"$machine" /subsystem:windows /entry:entry /nodefaultlib /Brepro /out:"$out/cellar-gui-$m.exe" "$d/gui.obj" "$d/user32.lib" "$d/kernel32.lib"
  "$llvm/llvm-readobj" --file-headers --coff-imports "$out/cellar-gui-$m.exe"|grep -E 'Machine:|Subsystem:|Name: (USER32|KERNEL32)|Symbol: (MessageBoxW|ExitProcess)'
done
sha256sum "$out"/cellar-gui-*.exe
