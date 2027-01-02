#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
[[ $# == 1 ]] || { echo "Usage: $0 BUILD_DIR" >&2;exit 2; }
root=$(cd "$(dirname "$0")/.."&&pwd);mkdir -p "$1";work=$(mktemp -d "$(realpath "$1")/relocate.XXXXXX");trap 'rm -rf "$work"' EXIT
mkdir -p "$work/native" "$work/data/usr/opt/hangover-wine/bin"
cc -shared -fPIC -Wall -Wextra -Werror "$root/core/tests/android_hangover_probe/relocate.c" -ldl -o "$work/relocate.so"
cp /usr/bin/true "$work/native/libcellar_ho_wine.so"
ln -s "$work/native/libcellar_ho_wine.so" "$work/data/usr/opt/hangover-wine/bin/wine"
cat > "$work/test.c" <<'C'
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
int main(int n,char **v){
    if(n!=3)return 1;
    char *x=realpath(v[1],NULL),*y=realpath(v[2],NULL);
    if(!x||!y)return 2;
    int ok=strcmp(x,v[1])==0&&strcmp(y,"/usr/bin/true")==0;
    free(x);free(y);return !ok;
}
C
cc "$work/test.c" -o "$work/test"
CELLAR_NATIVE_DIR="$work/native" CELLAR_RUNTIME_ROOT="$work/data" LD_PRELOAD="$work/relocate.so" \
    "$work/test" "$work/data/usr/opt/hangover-wine/bin/wine" /usr/bin/true
echo RELOCATE_FIXTURE_PASS
