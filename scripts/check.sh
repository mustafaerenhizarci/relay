#!/usr/bin/env bash
# Local quality gate, run before merging a PR (there is no GitHub CI).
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
  if command -v cargo-xwin >/dev/null; then
    step "desktop: clippy for Windows (cargo-xwin)"
    export PATH="/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH"
    (cd desktop && cargo xwin clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings)
  else
    echo "skipping the Windows check: cargo install cargo-xwin (and brew install llvm lld)"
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
