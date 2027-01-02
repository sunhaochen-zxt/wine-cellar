#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Package an existing, locally validated Linux release without writing outside
# an explicitly named new output directory. No installation or network use.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
if [ "$#" -ne 1 ]; then
  echo "Usage: scripts/package-linux.sh /absolute/new-output-directory" >&2
  exit 2
fi
out="$1"
case "$out" in
  /*) ;;
  *) echo "Use an absolute output directory" >&2; exit 2 ;;
esac
if ! git diff --quiet HEAD -- || ! git diff --cached --quiet HEAD --; then
  echo "Commit tracked changes before packaging a source tree" >&2
  exit 2
fi
bundle="$root/app/build/linux/x64/release/bundle"
core="$root/core/target/release/wine-cellar-core"
out="$(realpath -m -- "$out")"
case "$out/" in
  "$bundle/"*) echo "Output must not be inside the release bundle" >&2; exit 2 ;;
esac
for path in wine_cellar wine-cellar-core wine-cellar-cli cleanup-test-data.sh diagnose-file-stdio.sh lib/libapp.so lib/libflutter_linux_gtk.so data/icudtl.dat data/flutter_assets/NOTICES.Z; do
  test -s "$bundle/$path" || { echo "Missing release file: $path" >&2; exit 2; }
done
test -x "$bundle/wine_cellar"
test -x "$bundle/wine-cellar-core"
test -x "$bundle/wine-cellar-cli"
test -x "$bundle/cleanup-test-data.sh"
test -x "$bundle/diagnose-file-stdio.sh"
cmp "$core" "$bundle/wine-cellar-core" || { echo "Bundled core differs from standalone release" >&2; exit 2; }
# The Flutter Linux bundle is made up of regular files/directories. Avoid
# dereferencing symlinks or including device nodes or special permission bits.
if [ -n "$(find "$bundle" ! -type d ! -type f -print -quit)" ] ||
   [ -n "$(find "$bundle" -perm /6000 -print -quit)" ]; then
  echo "Unexpected object or unsafe permission in release bundle" >&2
  exit 2
fi
tree="$(git rev-parse HEAD^{tree})"
short="${tree:0:12}"
name="wine-cellar-linux-x86_64-$short"
mkdir -- "$out"
tmp="$(mktemp -d "$out/.pack.XXXXXXXX")"
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/$name"
cp -a "$bundle/." "$tmp/$name/"
cp LICENSE "$tmp/$name/LICENSE"
cp docs/TEST_DATA_RESET.md "$tmp/$name/TEST-DATA-RESET.md"
cat >"$tmp/$name/README-LINUX.txt" <<DOC
Wine Cellar Linux x86-64 development preview

Extract the complete archive and run ./wine_cellar from this directory.
Keep data/, lib/, and wine-cellar-core alongside it. A GTK 3 desktop
and host Wine dependencies are required; Wine runners and graphics
packages are separate components. No root or system-wide installation is
required. See the source README and docs/LINUX_COMPATIBILITY.md for
requirements and limitations. Wine prefixes are not a security sandbox.

Source tree at packaging time: $tree
Corresponding tracked source is in the companion source archive.
This identifier records the source tree at packaging time, not an
independent attestation of how the existing binaries were built.
The application stores user data separately; deleting the extracted
program directory does not uninstall any Windows environments.
Close all managers and run ./cleanup-test-data.sh to preview and explicitly
reset test libraries. See TEST-DATA-RESET.md.
DOC
(
  cd "$tmp/$name"
  find . -type f ! -name SHA256SUMS -print0 | LC_ALL=C sort -z | xargs -0 sha256sum > SHA256SUMS
  sha256sum -c SHA256SUMS >/dev/null
)
# Normalize tar metadata; the byte-for-byte payload itself is unchanged.
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -C "$tmp" -cf - "$name" |
  gzip -n -9 > "$tmp/$name.tar.gz"
git archive --format=tar --prefix="wine-cellar-source-$short/" HEAD |
  gzip -n -9 > "$tmp/wine-cellar-source-$short.tar.gz"
mv -- "$tmp/$name.tar.gz" "$tmp/wine-cellar-source-$short.tar.gz" "$out/"
(
  cd "$out"
  sha256sum "$name.tar.gz" "wine-cellar-source-$short.tar.gz" > SHA256SUMS
)
printf 'Packaged %s (source tree %s)\n' "$name" "$tree"
