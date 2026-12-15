# Kumanda — Design

- Status: draft, awaiting owner approval
- Date: 2026-12-15
- Name: "Kumanda" (Turkish for "remote control"). Builder's call: Palmdeck, CouchPilot and Deskmote are already taken by similar projects. The name can still change cheaply before 1.0.

## 1. Intent

Control my macOS and Windows computers from my Android phone while I am at home, **looking at the computer's screen** (same room, e.g. from the couch or bed). It must feel instant and look polished: UI/UX is the top priority. The desktop side must be very light on RAM and CPU, so it is written in Rust.

## 2. Goals

1. Touchpad: move, click, right-click, scroll, drag, with no perceptible lag.
2. Keyboard: type any text (including Turkish characters) plus special keys and shortcuts.
3. Volume: set, step, mute. While the app is open, the phone's hardware volume keys control the PC volume.
4. Apps: see the running apps (with icons), close them, bring one to the front, make it fullscreen.
5. Extras (later versions): media keys, power actions (sleep/lock/shutdown), shared clipboard, custom shortcut buttons, presentation mode, sending files from phone to PC, Wake-on-LAN.
6. A professional repo: SemVer, Conventional Commits, PR-based workflow, a GitHub Release with installable artifacts for every version.

## 3. Non-goals

- Streaming the screen to the phone (the user sees the screen directly).
- Use over the internet or via a cloud relay. LAN only.
- iOS, Linux, or controlling more than one computer at a time (pairing with several computers is allowed, but you control one at a time).
- Controlling the Windows login/UAC secure desktop.
- App store distribution, code signing and notarization (paid certificates). Artifacts ship unsigned for now.

## 4. Anti-goals (failure even if it "works")

- A laggy or "rubber-band" cursor.
- Anyone else on the same Wi-Fi being able to control the computer.
- The desktop agent using more than ~30 MB RSS while idle, or noticeable CPU while idle.
- A generic, cluttered UI full of tiny buttons.

## 5. Constraints

- Desktop agent in Rust; one codebase for macOS (Apple Silicon and Intel) and Windows 10/11 (x64).
- Android: native Kotlin + Jetpack Compose + Material 3; minSdk 28 (needed for ChaCha20-Poly1305 in `javax.crypto`).
- macOS needs the user to grant the Accessibility permission (input injection, window control). Granting it is part of onboarding.
- Unsigned builds: Gatekeeper and SmartScreen warn on first launch. The macOS app is ad-hoc signed with a stable bundle id, so the Accessibility permission survives updates as far as possible. The README documents the first-run steps.

## 6. Approaches considered (transport)

| | Approach | Trade-off |
|---|---|---|
| A | One WebSocket over TLS for everything | Simplest, but TCP head-of-line blocking makes the cursor stutter on lossy Wi-Fi |
| **B** | **TLS/TCP for commands + encrypted UDP for pointer/scroll** | **Smoothest cursor; a bit more work (two channels, session key)** |
| C | QUIC for everything | Elegant, but Android has no mature QUIC library: high dependency risk |

**Chosen: B.** The owner handed the technical choices to the builder; B is the only option that serves the anti-goal "laggy cursor" without dependency risk.

## 7. Architecture

```
┌──────────── Android (Kotlin/Compose) ────────────┐        ┌──────── Desktop agent (Rust) ────────┐
│ UI: Touchpad | Apps | Media | More               │  mDNS  │ tray/menu-bar icon + small Slint     │
│ ViewModels → ConnectionManager                   │◄──────►│ window (pairing QR, settings, perms) │
│   ├─ TLS socket (control, protobuf, len-prefixed)│  TCP   │ core: session, protocol, crypto      │
│   └─ UDP socket (pointer, ChaCha20-Poly1305)     │  UDP   │ platform::{macos, windows}           │
└──────────────────────────────────────────────────┘        └──────────────────────────────────────┘
```

### 7.1 Repo layout (monorepo, single version)

```
kumanda/
├─ proto/kumanda.proto            # single source of truth for the protocol
├─ desktop/                       # Cargo workspace
│  ├─ crates/kumanda-core/        # protocol (prost), session, crypto, pairing store
│  ├─ crates/kumanda-platform/    # trait Platform + macos/ + windows/ implementations
│  └─ crates/kumanda-agent/       # binary: tokio runtime, tray, Slint UI, mDNS
├─ android/                       # Gradle project, generates Kotlin from proto/
├─ docs/
└─ .github/workflows/             # ci.yml, release-please.yml, release-artifacts.yml
```

### 7.2 Discovery and pairing

- The agent advertises `_kumanda._tcp.local` over mDNS (crate `mdns-sd`); Android discovers it with `NsdManager`. Manual IP entry is the fallback.
- On first run the agent generates a long-lived self-signed TLS key pair (`rcgen`) and stores it in the OS config dir.
- Pairing: the agent window shows a QR code with `kumanda://pair?host=…&port=…&fp=<sha256 cert fingerprint>&code=<one-time 128-bit secret>`. The phone scans it, connects over TLS, **pins the fingerprint**, and presents the one-time code. The agent issues a long-lived device token, stored in Android Keystore-backed storage. The agent keeps a list of paired devices that can be revoked from its window.
- Unpaired connections are dropped after the TLS handshake; nothing is controllable without a valid token.

### 7.3 Channels

- **Control (TCP + TLS 1.3, `rustls` / Android `SSLSocket` with a pinned trust manager):** length-prefixed protobuf frames, `TCP_NODELAY`. Carries hello/version, auth, keyboard, clicks, volume, apps, power, etc. Every request has an id; responses and server pushes (volume changed, app list changed) share the stream.
- **Pointer (UDP):** after auth the agent sends a random 256-bit session key over TLS. The phone sends pointer-move/scroll deltas as UDP datagrams: `seq (u32) | nonce | ChaCha20-Poly1305(ciphertext)`. The agent drops stale or replayed sequence numbers. The phone sends at the touch event rate (≤120 Hz), coalescing deltas per frame. If UDP is blocked (detected by a missing ack heartbeat), deltas fall back to the TCP channel automatically.
- **Protocol versioning:** `Hello{protocol_version, app_version}`. A major mismatch leads to a clear "please update" screen on the phone.

### 7.4 Platform layer (`trait Platform`)

| Capability | macOS | Windows |
|---|---|---|
| Pointer/click/scroll | `CGEventPost` (pixel-precise continuous scroll) | `SendInput` (`MOUSEEVENTF_*`, high-res wheel) |
| Text | `CGEventKeyboardSetUnicodeString` (layout-independent, so Turkish works) | `SendInput` + `KEYEVENTF_UNICODE` |
| Special keys/shortcuts | virtual keycodes via `CGEvent` | virtual keys via `SendInput` |
| Volume get/set/mute + change events | CoreAudio default output device (`VirtualMainVolume`, property listener) | `IAudioEndpointVolume` + `IAudioEndpointVolumeCallback` |
| Running apps + icons | `NSWorkspace.runningApplications` (regular activation policy), icon → PNG | `EnumWindows` (visible, not tool windows, not DWM-cloaked), grouped by process; icon via `SHGetFileInfo`/`WM_GETICON` → PNG |
| Bring to front | `NSRunningApplication.activate` + `AXRaise` of the main window | `SetForegroundWindow` with the foreground-lock workaround (`AllowSetForegroundWindow` / synthetic Alt) and restore if minimized |
| Fullscreen | AX attribute `AXFullScreen = true` (native fullscreen); fallback: zoom to the screen's visible frame | toggle maximize (`ShowWindow`); a "fullscreen (F11)" action for browsers and players |
| Close / force quit | `terminate` / `forceTerminate` | `WM_CLOSE` to the app's windows / `TerminateProcess` |
| Media keys | `NX_KEYTYPE_*` system-defined events | `VK_MEDIA_*` |
| Power | sleep / lock / shutdown via system APIs | `SetSuspendState` / `LockWorkStation` / `ExitWindowsEx` |

Rust crates: `objc2` family + `core-graphics` + `coreaudio-sys` + `accessibility-sys` (macOS), `windows` (Windows), `tokio`, `rustls`, `prost`, `chacha20poly1305`, `mdns-sd`, `rcgen`, `tray-icon`, `slint`, `qrcode`, `tracing`.

Known limitations: "now playing" track info is not available on macOS 15.4+ for third-party apps (MediaRemote is restricted), so the media panel offers controls only, with the track card on Windows only. Windows cannot control elevated (admin) windows unless the agent is elevated too.

### 7.5 Desktop agent UX

- Lives in the tray/menu bar; launches at login (toggle). The menu shows the connection state and paired device, plus "Pair new phone…", "Settings", "Quit".
- Small Slint window: pairing QR, paired devices (revoke), permissions checklist on macOS (Accessibility: shows the status and opens the right System Settings pane), launch-at-login, pointer speed.
- A first-run onboarding walks through firewall + permissions + pairing.

### 7.6 Android UX

Bottom navigation with four tabs; the Touchpad opens by default (the main use case is controlling the visible screen).

```
┌───────────────────────────┐
│ ● MacBook Pro       🔊 42 │  ← connected computer (tap: switch), volume chip
├───────────────────────────┤
│                           │
│        touch surface      │  1 finger: move · tap: click
│   (full-bleed, haptics)   │  2-finger tap: right click · 2-finger drag: scroll
│                           │  tap-and-hold then drag: drag · 3-finger swipe: app switch
│                           │
├───────────────────────────┤
│  [ L ]   [⌨]    [ R ]     │  ← optional physical-style buttons, keyboard toggle
├───────────────────────────┤
│ Touchpad  Apps  Media More│
└───────────────────────────┘
```

- **Keyboard:** the system IME over the touchpad plus a row of modifier/special keys (Esc, Tab, Ctrl/⌘, Alt/⌥, arrows, F-keys sheet). Text is sent as committed text and diffs, so autocorrect and Turkish work.
- **Apps:** a grid/list of running apps with real icons. Tap: bring to front. Long-press or swipe: Fullscreen, Close, Force quit (with undo-style confirmation for force quit).
- **Media:** a large volume slider + mute, play/pause/next/prev, and a track card where available.
- **More:** power actions (with confirmation), later clipboard, shortcuts, presentation mode, file send.
- Hardware volume keys control the PC volume while the app is in the foreground. Haptics on clicks. Dark/light theme with Material You dynamic color. Smooth reconnect: a non-blocking "reconnecting…" banner, never a modal.

## 8. Versioning, workflow, releases

- **SemVer, one version for the whole repo** (agent and Android always ship together; the protocol version is separate and checked at runtime). `0.x` until the core goals are done; `1.0.0` when they are polished.
- `main` is protected; work happens on `feat/…`, `fix/…`, `chore/…` branches → PR → CI green → squash merge by the owner.
- Conventional Commits. **release-please** (simple release type, `extra-files` bumping `desktop/Cargo.toml` workspace version and `android/gradle.properties` `VERSION_NAME`) keeps `CHANGELOG.md` and opens a release PR; merging it tags `vX.Y.Z` and creates the GitHub Release.
- On release, GitHub Actions builds and attaches: `Kumanda-X.Y.Z-macos-arm64.dmg`, `-macos-x64.dmg`, `-windows-x64.msi` (via `cargo-wix` or `cargo-packager`), and `kumanda-X.Y.Z.apk` signed with a release keystore from GitHub Secrets.
- CI on every PR: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` on macOS + Windows runners; Android `lint` + `assembleDebug`; proto codegen consistency.
- Per the owner's preference, no automated tests unless asked, beyond what CI already runs; protocol/crypto unit tests in `kumanda-core` are the exception worth proposing.

## 9. Roadmap

| Version | Scope |
|---|---|
| 0.1.0 | Repo, CI, release pipeline; discovery + QR pairing + TLS; touchpad (move/click/right-click/scroll/drag); keyboard; volume (+ hardware keys); tray + pairing window. macOS first, Windows in the same release if feasible |
| 0.2.0 | Apps: list with icons, bring to front, fullscreen, close/force quit; Windows parity guaranteed |
| 0.3.0 | Media keys + volume panel polish, power actions, onboarding polish |
| 0.4.0 | Shared clipboard, custom shortcut buttons, presentation mode |
| 0.5.0 | File send phone → PC, Wake-on-LAN, multiple paired computers |
| 1.0.0 | UX polish pass, performance budget verified, docs |

## 10. Left to the builder

- Exact proto message design, error codes, and the reconnect/backoff policy.
- The MSI tool choice (`cargo-wix` vs `cargo-packager`) and DMG tooling.
- Gesture tuning (acceleration curve, tap thresholds) and visual design details within Material 3.
- Whether Slint or a tray-menu-only UI suffices for settings in 0.1 (Slint preferred).

## 11. Open

- Development prerequisite: Rust toolchain (`rustup`) is not installed on the dev Mac; Gradle comes via the wrapper; Android SDK/NDK are present. Installing rustup needs the owner's explicit approval.
- Windows builds are verified on CI; real-device testing on Windows is done by the owner.
