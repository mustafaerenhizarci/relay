#!/usr/bin/env bash
# Builds every installer locally and attaches them to a GitHub Release.
# release-please (on GitHub) creates the tag and the release; this script
# fills in the assets.
#
#   git checkout v0.2.0 && scripts/release.sh            # tag = HEAD's tag
#   scripts/release.sh v0.2.0 --no-upload                # build only
#
# Needs: rustup targets aarch64/x86_64-apple-darwin + x86_64-pc-windows-msvc,
# cargo-packager, cargo-xwin, brew llvm + lld + makensis, protoc, the Android
# SDK, and the release keystore in ~/.config/relay (see README).
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"

tag="${1:-$(git describe --tags --exact-match 2>/dev/null || true)}"
upload=1
[[ "${2:-}" == "--no-upload" || "${1:-}" == "--no-upload" ]] && upload=0
[[ "$tag" == "--no-upload" ]] && tag="$(git describe --tags --exact-match 2>/dev/null || true)"
if [[ -z "$tag" ]]; then
  echo "error: HEAD is not a release tag. Run: git fetch --tags && git checkout vX.Y.Z" >&2
  exit 1
fi
if [[ "$(git rev-parse HEAD)" != "$(git rev-list -n1 "$tag")" ]]; then
  echo "error: HEAD is not at $tag. Run: git checkout $tag" >&2
  exit 1
fi
# Cargo.lock lags one version behind release-please bumps; ignore it.
if [[ -n "$(git status --porcelain -- . ':!desktop/Cargo.lock')" ]]; then
  echo "error: the working tree has uncommitted changes" >&2
  exit 1
fi
version="${tag#v}"
dist="$root/dist/$version"
rm -rf "$dist" && mkdir -p "$dist"

step() { printf '\n\033[1;34m==> %s\033[0m\n' "$*"; }
[[ -f "$HOME/.cargo/env" ]] && source "$HOME/.cargo/env"
export PATH="/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH"

package() { # <target> <format> <suffix> <ext>
  local target="$1" format="$2" suffix="$3" ext="$4"
  rm -rf desktop/target/packager
  (cd desktop && cargo packager --release -p relay-agent --target "$target" --formats "$format" --quite)
  local out
  out="$(ls desktop/target/packager/*."$ext" | head -1)"
  cp "$out" "$dist/Relay-$version-$suffix.$ext"
}

if [[ ! -f "$HOME/.config/relay/update-signing.key" ]]; then
  echo "error: ~/.config/relay/update-signing.key is missing (signs update manifests, see README)." >&2
  exit 1
fi

if ! security find-identity 2>/dev/null | grep -q "Relay Local Signing"; then
  echo "error: the 'Relay Local Signing' certificate is missing from the login keychain (see README)." >&2
  exit 1
fi

for target in aarch64-apple-darwin x86_64-apple-darwin; do
  step "macOS $target"
  (cd desktop && cargo build --release -p relay-agent --target "$target")
  package "$target" dmg "macos-${target%%-*}" dmg
  # The app bundle itself, for automatic updates.
  rm -rf desktop/target/packager
  (cd desktop && cargo packager --release -p relay-agent --target "$target" --formats app --quite)
  arch="${target%%-*}"; [[ "$arch" == aarch64 ]] && arch=arm64 || arch=x64
  tar -czf "$dist/Relay-$version-macos-$arch.app.tar.gz" -C desktop/target/packager Relay.app
done
mv "$dist/Relay-$version-macos-aarch64.dmg" "$dist/Relay-$version-macos-arm64.dmg"
mv "$dist/Relay-$version-macos-x86_64.dmg" "$dist/Relay-$version-macos-x64.dmg"

step "Windows x86_64 (cross-compiled with cargo-xwin)"
(cd desktop && cargo xwin build --release -p relay-agent --target x86_64-pc-windows-msvc)
package x86_64-pc-windows-msvc nsis windows-x64 exe

step "Android (signed release APK)"
keyinfo="$HOME/.config/relay/release-keystore.txt"
if [[ ! -f "$keyinfo" ]]; then
  echo "error: $keyinfo not found (release keystore)" >&2
  exit 1
fi
pw="$(sed -n 's/^store\/key password: //p' "$keyinfo")"
if [[ -z "${JAVA_HOME:-}" && -d "/Applications/Android Studio.app/Contents/jbr/Contents/Home" ]]; then
  export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
fi
(
  cd android
  RELAY_KEYSTORE_FILE="$HOME/.config/relay/release.jks" \
  RELAY_KEYSTORE_PASSWORD="$pw" RELAY_KEY_PASSWORD="$pw" RELAY_KEY_ALIAS=relay \
    ./gradlew --quiet assembleRelease
)
cp android/app/build/outputs/apk/release/app-release.apk "$dist/Relay-$version-android.apk"

step "Update manifest (signed with ~/.config/relay/update-signing.key)"
(cd desktop && cargo run --quiet --release -p relay-core --example sign-update -- "$dist" "$version")

step "Artifacts"
ls -lh "$dist"
if [[ "$upload" == 1 ]]; then
  step "Uploading to release $tag"
  gh release upload "$tag" "$dist"/* --clobber
  gh release view "$tag" --json url -q .url
fi
