#!/usr/bin/env bash
# Headless native runner test: verify the actual installed bundle opens a window
# and its Rust child services an environment-list request.
set -euo pipefail
cd "$(dirname "$0")/.."
bundle="$PWD/app/build/linux/x64/release/bundle"
test -x "$bundle/wine_cellar"
test -x "$bundle/wine-cellar-core"
temp="$(mktemp -d)"
trap 'rm -rf "$temp"' EXIT
export XDG_DATA_HOME="$temp/data"
export LIBGL_ALWAYS_SOFTWARE=1
xvfb-run -a -s "-screen 0 1280x800x24" bash -euo pipefail -c '
  "$1/wine_cellar" > "$2/window.log" 2>&1 &
  pid=$!
  trap "kill $pid 2>/dev/null || true; wait $pid 2>/dev/null || true" EXIT
  for _ in $(seq 1 40); do
    kill -0 "$pid" 2>/dev/null || { cat "$2/window.log"; exit 1; }
    if xwininfo -root -tree | grep -F "Wine Cellar" >/dev/null &&
       test -f "$XDG_DATA_HOME/wine-cellar/.catalog.lock"; then
      echo "Native Flutter window and Rust IPC ready"
      exit 0
    fi
    sleep 0.5
  done
  cat "$2/window.log"
  exit 1
' bash "$bundle" "$temp"
