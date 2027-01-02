#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Bundled beside wine-cellar-core. The core performs the complete preflight,
# exact preview, session/mount checks and typed confirmation.
set -eu
cd "$(dirname "$0")"
if [ ! -x ./wine-cellar-core ]; then
    printf '%s\n' 'Run this script from the extracted Linux Wine Cellar bundle.' >&2
    exit 1
fi
exec ./wine-cellar-core --cli storage cleanup "$@"
