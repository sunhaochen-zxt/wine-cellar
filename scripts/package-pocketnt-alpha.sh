#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Reuse the verified original native Linux runner/engine. New Dart AOT and Rust
# core are passed explicitly; original Flutter asset files must match.
set -euo pipefail
[[ $# == 4 || $# == 5 ]] || { echo "Usage: $0 BASE_RELEASE_TAR FLUTTER_SDK APP_AOT_SO OUT [NATIVE_PREVIEW_DIR]" >&2;exit 2; }
base=$(realpath "$1");sdk=$(realpath "$2");aot=$(realpath "$3")
root=$(cd "$(dirname "$0")/.."&&pwd);out=$(realpath -m "$4")
native=
if [[ $# == 5 ]]; then native=$(realpath "$5"); fi
cd "$root"
git diff --quiet HEAD -- && git diff --cached --quiet HEAD --
# A transitive plugin requires a freshly linked runner even when the Dart
# frontend has not opted into dynamic colour yet.
if grep -q dynamic_color app/linux/flutter/generated_plugins.cmake; then
  [[ -n "$native" ]] || { echo "Rebuilt GTK launcher, plugin and notices required" >&2; exit 2; }
  test -x "$native/wine_cellar"
  test -f "$native/lib/libdynamic_color_plugin.so"
  cmp "$native/lib/libflutter_linux_gtk.so" "$sdk/bin/cache/artifacts/engine/linux-x64-release/libflutter_linux_gtk.so"
  readelf -d "$native/wine_cellar" > "$native/runner.dynamic.txt"
  grep -q 'libdynamic_color_plugin.so' "$native/runner.dynamic.txt"
  python3 - "$native/NOTICES.Z" <<'PY'
import gzip, sys
notices = gzip.decompress(open(sys.argv[1], 'rb').read()).decode()
assert all(p in notices for p in ('material_3_expressive', 'dynamic_color', 'motor', 'fixed_ticker', 'material_new_shapes'))
PY
fi
echo "ecb5983c88995cf5391ac45262000b716283696785cdcb589fb0d6ee39e21e11  $base"|sha256sum -c -
mkdir -p "$out"
temp=$(mktemp -d "$out/.alpha-XXXXXXXX");trap 'rm -rf "$temp"' EXIT
tar -xzf "$base" -C "$temp"
old="$temp/wine-cellar-linux-x86_64-669f7c4062e8"
(cd "$old"; sha256sum -c SHA256SUMS >/dev/null)
cmp "$old/lib/libflutter_linux_gtk.so" "$sdk/bin/cache/artifacts/engine/linux-x64-release/libflutter_linux_gtk.so"
# The asset manifest still references the same catalog path; ship the new
# translation catalog together with its matching application AOT.
cmp "$old/wine-cellar-cli" app/linux/wine-cellar-cli
name=wine-cellar-pocketnt-alpha-linux-x64
mv "$old" "$temp/$name";d="$temp/$name"
cp "$aot" "$d/lib/libapp.so"
cp app/assets/l10n/zh_CN.json "$d/data/flutter_assets/assets/l10n/zh_CN.json"
cp app/assets/fonts/CellarHanUI-Regular.otf "$d/data/flutter_assets/assets/fonts/CellarHanUI-Regular.otf"
# Use current Flutter-generated manifests and copy the exact local icon assets.
# The original base bundle did not contain the Solar vectors.
assets=app/build/unit_test_assets
test -s "$assets/FontManifest.json"
test -s "$assets/AssetManifest.bin"
diff -qr app/assets/icons "$assets/assets/icons"
cp "$assets/FontManifest.json" "$assets/AssetManifest.bin" "$d/data/flutter_assets/"
mkdir -p "$d/data/flutter_assets/assets/icons"
cp -a app/assets/icons/. "$d/data/flutter_assets/assets/icons/"
if [[ -n "$native" ]]; then
  cp "$native/wine_cellar" "$d/wine_cellar"
  cp "$native/lib/libdynamic_color_plugin.so" "$d/lib/libdynamic_color_plugin.so"
  cp "$assets/NOTICES.Z" "$d/data/flutter_assets/NOTICES.Z"
fi
cp core/target/release/wine-cellar-core "$d/wine-cellar-core"
cp "$sdk/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf" "$d/data/flutter_assets/fonts/MaterialIcons-Regular.otf"
cp docs/POCKETNT_ALPHA.md "$d/POCKETNT-ALPHA.md"
cp docs/TEST_DATA_RESET.md "$d/TEST-DATA-RESET.md"
install -m 755 scripts/cleanup-test-data.sh "$d/cleanup-test-data.sh"
install -m 755 scripts/diagnose-file-stdio.sh "$d/diagnose-file-stdio.sh"
tree=$(git rev-parse HEAD^{tree})
printf 'PocketNT engine Alpha (Linux x86-64).\nLaunch ./start-pocketnt-alpha.sh.\nSource tree: %s\nSee POCKETNT-ALPHA.md. Run ./cleanup-test-data.sh after closing all managers to reset test libraries.\n' "$tree">"$d/README-LINUX.txt"
cat > "$d/start-pocketnt-alpha.sh" <<'LAUNCH'
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
data="${XDG_DATA_HOME:-$HOME/.local/share}/wine-cellar-pocketnt-alpha"
exec ./wine_cellar --data-dir "$data" "$@"
LAUNCH
chmod +x "$d/start-pocketnt-alpha.sh"
(cd "$d";find . -type f ! -name SHA256SUMS -print0 | LC_ALL=C sort -z | xargs -0 sha256sum > SHA256SUMS;sha256sum -c SHA256SUMS >/dev/null)
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -C "$temp" -cf - "$name"|gzip -n -9 > "$out/$name.tar.gz"
git archive --format=tar --prefix=wine-cellar-pocketnt-alpha-source/ HEAD|gzip -n -9 >"$out/wine-cellar-pocketnt-alpha-source.tar.gz"
(cd "$out";sha256sum "$name.tar.gz" wine-cellar-pocketnt-alpha-source.tar.gz > SHA256SUMS;cat SHA256SUMS)
