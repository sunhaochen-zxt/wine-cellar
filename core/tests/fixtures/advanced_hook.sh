#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Explicit, disposable user-selected hook; no shell evaluation of arguments.
set -eu
log=$1; phase=$2; literal=$3
printf '%s|%s|%s\n' "$phase" "$literal" "$CELLAR_PREFIX" >> "$log"
