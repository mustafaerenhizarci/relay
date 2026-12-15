#!/usr/bin/env bash
# Local quality gate, run before merging a PR (replaces waiting on PR CI).
#   scripts/check.sh            # desktop + android
#   scripts/check.sh desktop    # only the Rust workspace
#   scripts/check.sh android    # only the Android app
set -euo pipefail
cd "$(dirname "$0")/.."
what="${1:-all}"

step() { printf '\n\033[1;34m==> %s\033[0m\n' "$*"; }

if [[ "$what" == all || "$what" == desktop ]] && [[ -f desktop/Cargo.toml ]]; then
  [[ -f "$HOME/.cargo/env" ]] && source "$HOME/.cargo/env"
  step "desktop: fmt"
  (cd desktop && cargo fmt --all --check)
  step "desktop: clippy"
  (cd desktop && cargo clippy --workspace --all-targets -- -D warnings)
  step "desktop: build"
  (cd desktop && cargo build --workspace)
  if rustup target list --installed 2>/dev/null | grep -q x86_64-pc-windows-msvc; then
    step "desktop: clippy relay-platform for Windows (cross-check)"
    (cd desktop && cargo clippy -p relay-platform --target x86_64-pc-windows-msvc -- -D warnings)
  fi
fi

if [[ "$what" == all || "$what" == android ]] && [[ -f android/gradlew ]]; then
  if [[ -z "${JAVA_HOME:-}" && -d "/Applications/Android Studio.app/Contents/jbr/Contents/Home" ]]; then
    export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
  fi
  step "android: lint + assemble"
  (cd android && ./gradlew --quiet lintDebug assembleDebug)
fi

printf '\n\033[1;32mAll checks passed.\033[0m\n'
