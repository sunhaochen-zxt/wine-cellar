#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
set -eu
log=$1; literal=$2; shift 2
printf 'wrapper|%s\n' "$literal" >> "$log"
exec "$@"
