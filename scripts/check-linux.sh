#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
cargo fmt --manifest-path core/Cargo.toml --all -- --check
cargo clippy --manifest-path core/Cargo.toml --all-targets --locked -- -D warnings
cargo test --manifest-path core/Cargo.toml --locked
cargo build --manifest-path core/Cargo.toml --release --locked
cd app
flutter pub get --enforce-lockfile
dart format --output=none --set-exit-if-changed lib test
flutter analyze --no-pub
WINE_CELLAR_TEST_CORE="$root/core/target/release/wine-cellar-core" flutter test --no-pub
flutter build linux --release --no-pub
test -x build/linux/x64/release/bundle/wine_cellar
test -x build/linux/x64/release/bundle/wine-cellar-core
