#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Opt-in Windows stdout/stderr compatibility experiment. Use as a launch
# wrapper only, never automatically; the original command/argv are literal.
set -eu
[ "$#" -gt 0 ] || { echo "Usage: $0 COMMAND [ARG ...]" >&2; exit 2; }
case "${WINEPREFIX:-}" in
    /*) ;;
    *) echo "A private, absolute WINEPREFIX is required" >&2; exit 2 ;;
esac
[ -d "$WINEPREFIX" ] && [ "$WINEPREFIX" != "/" ] || exit 2
umask 077
out=$(mktemp -d "$WINEPREFIX/.cellar-stdio.XXXXXXXX")
printf 'File stdio comparison: %s\n' "$out" >&2
exec "$@" >"$out/stdout.log" 2>"$out/stderr.log"
