# Relay

Control your Mac or Windows PC from your Android phone over your home network: touchpad, keyboard, media and per-app volume, your open apps and a live view of the screen.

**Website:** https://mustafaerenhizarci.github.io/relay/

<p align="center">
  <img src="docs/assets/demo-media.gif" width="240" alt="Now playing: artwork, progress, play / pause, next">
  &nbsp;
  <img src="docs/assets/demo-mixer.gif" width="240" alt="Volume of each app">
  &nbsp;
  <img src="docs/assets/demo-screen.gif" width="240" alt="Pointing on the live screen">
</p>

- **Fast:** pointer movement travels over an encrypted UDP channel, so the cursor doesn't stutter on busy Wi-Fi.
- **Light:** the desktop agent is a small Rust program that lives in your tray / menu bar.
- **Private:** LAN only, no cloud, no account. Pairing uses a QR code with certificate pinning, so nobody else on your Wi-Fi can take control.

> Status: early development (`0.x`). See the [design](docs/design/2026-12-15-relay-design.md) and the [changelog](CHANGELOG.md).

## Screenshots

| Touchpad | Now playing | App volumes | Open apps | Screen | System |
|---|---|---|---|---|---|
| <img src="docs/assets/touchpad.png" width="150"> | <img src="docs/assets/media.png" width="150"> | <img src="docs/assets/mixer.png" width="150"> | <img src="docs/assets/apps.png" width="150"> | <img src="docs/assets/screen.png" width="150"> | <img src="docs/assets/system.png" width="150"> |

<sub>Recorded against Relay's demo mode (`RELAY_DEMO=1 relay`): a made-up computer, so no real data is shown and phone input changes nothing.</sub>

## Features

| | Status |
|---|---|
| QR pairing, auto-discovery (mDNS) | 0.1 |
| Touchpad: move, click, right click, scroll, drag | 0.1 |
| Keyboard: any text (incl. non-Latin), special keys, shortcuts | 0.1 |
| Volume, mute, phone volume keys control the PC | 0.1 |
| Open apps: grid with icons, bring to front, fullscreen / maximize, quit, force quit | 0.2 |
| Multiple screens: apps grouped by screen, move a window to another screen | 0.3 |
| Media: play / pause, next, previous | 0.3 |
| Keyboard extras: typed-text preview, copy / paste, paste the phone's clipboard | 0.3 |
| Gestures: three-finger swipes (Mission Control / Task View, desktops), haptics | 0.3 |
| Computer list on launch, quick switching, custom names, reconnect without re-pairing | 0.3 |
| Automatic updates from GitHub Releases (computers install themselves; phone: one tap) | 0.4 |
| System: live CPU, memory, disk, battery and busiest apps (only while the screen is open) | 0.5 |
| Power: lock, sleep, screen off, restart, shut down, sign out | 0.5 |
| Start any installed app from the phone | 0.5 |
| Start at login (switch in the desktop window) | 0.5 |
| See the computer's screen live and control it by touch | 0.6 |
| Touchpad that feels like a MacBook trackpad: tap-then-drag, inertial scroll | 0.7 |
| Now playing with artwork and progress; volume of each app on its own | 0.8 |
| Custom shortcut buttons, presentation mode | later |
| Send files, Wake-on-LAN | later |

## Install

Download the latest assets from [Releases](../../releases):

- **Android:** `Relay-x.y.z-android.apk`
- **macOS:** `Relay-x.y.z-macos-arm64.dmg` (Apple Silicon) or `-macos-x64.dmg` (Intel)
- **Windows:** `Relay-x.y.z-windows-x64.exe`

The desktop builds are not code-signed yet:

- **macOS:** right-click `Relay.app` → **Open** the first time. Then grant **System Settings → Privacy & Security → Accessibility** to Relay (the app shows a shortcut). Per-app volume (macOS 14.2+) asks once for **Screen & System Audio Recording**.
- **Windows:** on the SmartScreen prompt choose **More info → Run anyway**, and allow Relay through the firewall on private networks.

Then open Relay on the phone and scan the QR code shown by the desktop app.

## Repository layout

```
proto/      wire protocol (single source of truth for both sides)
desktop/    Rust workspace: relay-core, relay-platform, relay-agent
android/    Kotlin + Jetpack Compose app
docs/       design and plans
```

## Development

Prerequisites: Rust (stable, via rustup), `protoc`, JDK 21+ and the Android SDK.

```sh
# desktop agent
cd desktop && cargo run -p relay-agent

# android app
cd android && ./gradlew installDebug
```

## Contributing workflow

- Branch from `main` (`feat/…`, `fix/…`, `chore/…`), use [Conventional Commits](https://www.conventionalcommits.org/), open a PR.
- Before merging, run `scripts/check.sh` locally: fmt, clippy (macOS and Windows via `cargo-xwin`), builds and Android lint. There is no GitHub CI.
- Releases are cut by [release-please](https://github.com/googleapis/release-please): merging its release PR tags the version and publishes the GitHub Release. Then build and attach the installers locally:

  ```sh
  git pull && git checkout vX.Y.Z && scripts/release.sh
  ```

  One-time setup: `rustup target add x86_64-apple-darwin x86_64-pc-windows-msvc`, `cargo install cargo-packager cargo-xwin`, `brew install llvm lld makensis protobuf`, and the Android release keystore in `~/.config/relay/` (`release.jks` + `release-keystore.txt`).

  macOS builds are signed with a self-signed **Relay Local Signing** certificate from the login keychain (its key is backed up in `~/.config/relay/sign.key`). A stable certificate keeps the Accessibility permission across updates; ad-hoc signatures tie it to one exact build. Not notarized: open the app the first time with right-click → Open.

  Automatic updates: every release carries `manifest.json` + `manifest.sig`, an Ed25519 signature made with `~/.config/relay/update-signing.key` (back it up; never commit it). Desktop agents check the latest GitHub release every 6 hours, verify the signature and the installer's SHA-256, and install once no phone is connected. The Android app downloads the new APK and shows an **Update** button; Android itself only accepts an APK signed with the same release key.
