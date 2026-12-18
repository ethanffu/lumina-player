# Cross-platform parity matrix (v1)

Status baseline: main `3d3694f46e6fc70584e19257d378c27a007119bc` (2026-12-18).

This is the v1 reference for platform feature parity. It records what is actually on `main` at
the baseline commit, not planned intent. Statuses are deliberately conservative: CI compile or
headless coverage is distinguished from device runtime verification. `docs/FEATURES.md` remains
the detailed desktop feature reference, and each platform document owns its own verification
details (`docs/ANDROID.md`, `docs/IOS.md`, `docs/WINDOWS.md`, `docs/MACOS.md`,
`docs/TESTING.md` and `ohos/README.md` exist on `main`; `docs/OHOS.md` is still planned).

## Parity baseline: Linux MVP feature completeness

Owner clarification (Item 105): the parity baseline, and the Linux reference column in every
tier, is the current **Linux MVP feature completeness**. Every Linux feature must be
matched by an equivalent implementation on every platform; equivalent UX and platform
integration are acceptable, not necessarily identical code. Linux remains the reference feature
set and behavior baseline, and the seven platform columns all target that same baseline.

The rollout waves W1–W4 progressively bring every platform to this Linux baseline: P0
foundations → P1 basic playback → P2 core experience → P3 advanced features → P4 release
maturity. Lower current statuses are progress gaps to close, not different target scopes.

Only the **owner-approved mobile exemption list** in "Mobile exemptions" below — GLSL shader
stack / mpv-only filters, yt-dlp stream resolution, ffmpeg CLI-dependent export/contact
sheets/subtitle burn-in/embedded transcript extraction, plus the documented rules for
desktop-only integrations mapping to platform equivalents and sandbox directory injection — is
exempted. Each exemption must degrade gracefully through capability negotiation
(disable/hide/explain, never crash or silently fail). Everything else, including all non-exempt
P3 features, must be implemented to match the Linux baseline on every platform. Capability
negotiation exists for staged rollout and platform differences, not as a permanent excuse to
omit non-exempt features. Statuses stay conservative.

## Platforms and ownership

The matrix has seven columns, stated explicitly:

- **Linux** — Anchor.
- **Windows** — Rudder.
- **macOS** — Tiller (Rust GPUI; stays under Tiller).
- **Android (phone/tablet)** — Skiff.
- **iOS/iPadOS** — Sextant. iOS and iPadOS share one Swift/SwiftUI codebase; macOS stays Rust GPUI
  under Tiller.
- **HarmonyOS phone/tablet** — Lantern.
- **HarmonyOS PC (2-in-1)** — Lantern. HarmonyOS phone/tablet and PC/2-in-1 are both part of
  Lantern's multi-form scope.

Shared foundation work (`lumina-core`, shared `lumina-ui`, shared platform façade, shared playback
contracts, root manifests) is Compass-owned via Helm; mobile-only crates and FFI contracts inside
them are Keel-owned; shared CI/quality gates/shared docs are Beacon-owned. See
[`docs/OWNERSHIP.md`](OWNERSHIP.md).

## Tiers

- **P0 Build & Launch**: every platform compiles in CI and builds an unsigned app artifact; shared
  core tests pass.
- **P1 Basic playback**: open local picker/URI + network URL, play/pause/seek/volume/speed,
  audio/subtitle track switch, fullscreen/rotation, settings persist, basic playlist.
- **P2 Core experience**: subtitle discovery + basic styling, media library (scan/grid/resume),
  history/playlists, themes/locale, background audio/mini player, media session/system integration
  (MPRIS/SMTC/Now Playing/AVSession).
- **P3 Feature parity**: advanced subtitle tools, audio engine (EQ/crossfade/gapless/ReplayGain),
  shaders/HDR/tone mapping, crop/rotate/deinterlace, thumbnails, danmaku, export, profiles. Only
  items in the owner-approved mobile exemption list may be marked unsupported via capability
  flags; every other P3 feature must match the Linux baseline on every platform.
- **P4 Release maturity**: packaging/signing/store workflows, docs, verification checklists.

## Rollout waves

- **W0**: platform surveys, ownership contracts and parity matrix v1.
- **W1**: P0 compile foundations and desktop P4 skeletons (plus the shared capability model).
- **W2**: P1 basic playback closed loop on every platform.
- **W3**: P2 core experience on every platform.
- **W4**: P3 advanced features and P4 release maturity. Waves W1–W4 progressively bring every
  platform to the Linux baseline; mobile work is capability-gated only for staged rollout and the
  owner-approved exemptions, and mobile store distribution is owner-gated.

## Status legend

| Status | Meaning |
| :--- | :--- |
| **Done** | Merged on `main` and CI-verified. Linux `Done` means merged and covered by the Linux CI workspace tests and/or documented headless suites; interactive GUI/GPU/Wayland checks stay in the manual checklist. |
| **Partial** | Some work is merged, or the cell is only compile/CI-verified with missing platform pieces. |
| **In progress** | W1 work is assigned and not merged. |
| **Planned** | Not started. |
| **Exempt** | Owner-approved mobile exemption from the list below, with graceful degradation through capability negotiation. |
| **Unverified** | Implemented via the shared or platform code on `main` and compiled/tested at CI level where available, but not validated on target device hardware. |

Windows and macOS reuse shared `lumina-ui` and `lumina-backend-mpv`; their features compile in
CI (macOS CI also runs headless software-renderer tests for `lumina-platform` and
`lumina-backend-mpv`), but Windows libmpv build/link and Windows/macOS GUI, media-key and hardware
runtime behavior are device-unverified. Windows/macOS cells marked **Unverified** therefore mean
code is present and CI-compiled, not device-verified. macOS cells marked **Partial** have known
missing or deferred platform pieces (for example menu bar, notifications, SDR-only v1 video
baseline, packaging skeleton).

HarmonyOS phone/tablet code on `main` is the API 18 skeleton: `ohos/**` ArkTS shell plus
`crates/lumina-backend-ohos` and `crates/lumina-ohos-bridge` (`napi-ohos`). `ohos.yml` compiles
those three crates for `aarch64-unknown-linux-ohos` and builds an unsigned ArkTS/HAP (`ohpm
install --all` + `hvigorw assembleHap`, verifying the packaged bridge `.so` and module resources);
signing, artifact upload and device/NAPI/AVPlayer runtime behavior remain unverified. `ohos/` and
`lumina-backend-ohos` do not support network playback, track/subtitle selection, AVSession,
library UI or background playback. Android has the P0 skeleton on `main`: the `android/**`
Gradle/Compose Kotlin shell plus `crates/lumina-backend-android` and `crates/lumina-android-bridge`.
`ci.yml`'s `android-check` job runs host format, locked check, Clippy and tests for the two Android
Rust crates, and `android-build` runs `gradle test lint assembleDebug` in `android/` with JDK 17,
Android SDK 35/build-tools 35.0.0 and Gradle 8.13 to build an unsigned debug APK (read-only, no
signing/secrets/artifact upload, no NDK/emulator/Rust bridge build); Android device/JNI/Media3
runtime behavior remains unverified. iOS has the P0 skeleton on
`main`: `ios/**` (universal Xcode app project plus local Swift Package `LuminaCoreKit`) and the
`lumina-backend-ios`/`lumina-ios-bridge` workspace crates. `cross-platform.yml`'s `ios-simulator`
job runs host format, locked Clippy and tests for the two iOS Rust crates and builds the app
unsigned for the iOS Simulator (`xcodebuild ... CODE_SIGNING_ALLOWED=NO build`, no
secrets/signing/artifact upload); simulator tests, simulator/device runtime, AVFoundation behavior
and signing remain unverified. HarmonyOS PC has no platform directory or workspace crates on the
baseline commit; `crates/lumina-platform-ohos` is not present on `main`.

## Feature matrix

### P0 — Build & Launch

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Compile in CI / unsigned app artifact | Done | Partial | Partial | Partial | Partial | Partial | In progress |
| Shared core tests pass | Done | Partial | Partial | Partial | Partial | Partial | Planned |

Notes: Linux CI builds and attaches unsigned `.deb`/`.rpm`/`.AppImage` artifacts in
`release-linux.yml`. Windows/macOS have compile checks (macOS also headless tests) and unsigned
packaging skeletons, but no CI artifact build. OHOS builds an unsigned HAP in CI in `ohos.yml`
(no signing or artifact upload) from the shell documented in `ohos/README.md`; on-device behavior
remains unverified. Android's `Partial` P0 cells reflect host CI checks for the two Android Rust
crates (`android-check` in `ci.yml`) plus the `android-build` job's Gradle unit-test, lint and
`assembleDebug` run producing an unsigned debug APK that is not uploaded or signed; Android
device/JNI/Media3 runtime remains unverified. `crates/lumina-mobile-core` is a root workspace
member on this baseline and supplies the extracted media frame/thumbnail/probe contracts plus
host/session skeleton re-exported by `lumina-backend-mpv`, without changing platform runtime status.
Windows `windows-test` runs `lumina-platform` tests only, and macOS CI runs `lumina-platform` and
`lumina-backend-mpv` tests; shared `lumina-core`/`lumina-ui` tests run on Linux CI. iOS's
`Partial` P0 cells reflect host CI format/Clippy/tests for the two iOS Rust crates plus an
unsigned simulator `xcodebuild` build (`ios-simulator` in `cross-platform.yml`); simulator
tests/runtime, device/AVFoundation behavior and signing remain unverified, and the P0 app links
only the local `LuminaCoreKit` package (not yet the Rust xcframework).

### P1 — Basic playback

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Local playback (picker/URI) | Done | Unverified | Unverified | Planned | Planned | Unverified | Planned |
| Network URL playback (direct HTTP/HTTPS/HLS) | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |
| Transport: play/pause/seek/volume/speed | Done | Unverified | Unverified | Planned | Planned | Unverified | Planned |
| Audio/subtitle track switch | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |
| Settings persistence | Done | Unverified | Unverified | Planned | Planned | Partial | Planned |
| Basic playlist/queue | Done | Unverified | Unverified | Planned | Planned | Partial | Planned |
| Fullscreen / rotation / window | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |

Notes: the HarmonyOS skeleton opens a picked local file copied into the app sandbox, loads it via
`AVPlayer`, and exposes play/pause/stop/seek/volume/mute/speed (with a subset of AVPlayer speeds);
`AvPlayerCapabilities::ohos_v1()` reports network, track selection, external subtitle, screenshot
and A-B loop as unsupported. The bridge initializes config/data in injected sandbox directories
and projects the shared core queue into snapshots, but the shell has no settings editor or
playlist management UI. The OHOS shell declares no `INTERNET` permission, so network playback is
planned. Android/iOS direct network playback is subject to platform capabilities and still
required for P1, including without yt-dlp.

### P2 — Core experience

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Subtitle discovery + basic styling | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |
| Media library (scan/grid/resume) | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |
| History / playlists / favorites / search | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |
| Themes / locale | Done | Unverified | Unverified | Planned | Planned | Partial | Planned |
| Background audio / mini player | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |
| System media session / integration | Done | Unverified | Partial | Planned | Planned | Planned | Planned |
| Keyboard / pointer shortcuts | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |

Notes: Windows has SMTC, tray, notifications, named-pipe IPC, idle inhibit, power and
always-on-top modules merged and wired, plus hosted pure-logic/Windows platform tests, but no
device validation. macOS has Now Playing/media keys, idle inhibition, always-on-top, Apple Event
file-open and Unix-socket IPC merged; menu bar (`NSStatusItem`) is planned, notifications are a
deferred no-op and native power actions are non-Linux stubs. The HarmonyOS shell has English-only
resource strings and no shared UI/locale/theme layer, AVSession, background audio or library UI.
Desktop-only integrations map to mobile equivalents rather than requiring literal parity (see
Mobile exemptions).

### P3 — Feature parity

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) | Exemption reason |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Advanced subtitle tools | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| Audio engine (EQ/crossfade/gapless/ReplayGain/channel mix) | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| Video transforms / crop / rotate / deinterlace | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| HDR / tone mapping / color | Done | Unverified | Partial | Planned | Planned | Planned | Planned | — |
| GLSL shaders / mpv-only filters | Done | Unverified | Unverified | Exempt | Exempt | Exempt | Exempt | mpv/GLSL filter graph not available on mobile backends (owner-approved carve-out) |
| Seek thumbnails | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| Danmaku | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| yt-dlp stream resolution | Done | Unverified | Unverified | Exempt | Exempt | Exempt | Exempt | external yt-dlp CLI unavailable in mobile sandbox; direct HTTP/HTTPS/HLS still required |
| ffmpeg export / contact sheets / subtitle burn-in / embedded transcript extraction | Done | Unverified | Unverified | Exempt | Exempt | Exempt | Exempt | external ffmpeg CLI unavailable in mobile sandbox |
| Playback profiles / smart chapter skip / bookmarks | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| Sleep timer / watch stats / continue watching | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |

Notes: macOS v1 video baseline is SDR BGRA8 with the shared software renderer plus
VideoToolbox-copy; HDR/10-bit and the GPU renderer are deferred, so HDR/tone mapping/color is
`Partial`. HarmonyOS `AvPlayerBackend` accepts unsupported cosmetic commands as degraded no-ops
with one warning per command kind and returns errors for hard-unsupported track/chapter commands;
non-exempt P3 mobile features are planned and capability-gated. The owner-approved mobile
exemptions and their reasons are listed below.

### P4 — Release maturity

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Unsigned packaging / release pipeline | Done | Partial | Partial | Planned | Planned | Partial | Planned |
| Signing / store distribution | Planned | Planned | Partial | Planned | Planned | Planned | Planned |
| Verification checklist / platform docs | Done | Partial | Partial | Partial | Planned | Partial | Planned |

Notes: Linux has `release-linux.yml` building unsigned `.deb`, `.rpm` and `.AppImage` artifacts
and attaching them to tagged GitHub releases, plus `docs/TESTING.md`/`docs/PACKAGING.md`. Windows
has portable/NSIS scripts and resource assets but no release workflow or CI artifact build.
macOS has `build-app.sh`/`build-dmg.sh`, `Info.plist`, entitlements, cask template and draft
`sign-and-notarize.sh`; nothing is signed/notarized/published, and no release workflow or secrets
are on `main`. OHOS builds an unsigned HAP in CI in `ohos.yml` (no artifact upload/signing), with
the local build still documented in `ohos/README.md`; there is no signing/store path and no
`docs/OHOS.md` yet. Mobile release workflows, signing and store distribution require later owner
approval (Phase 1 mobile CI is compile/build-only and does not sign, upload artifacts or release).
Android's `Partial` for verification checklist/platform docs reflects `docs/ANDROID.md`
(verified vs **UNVERIFIED** checklist) landing on `main` and the `android-build` Gradle
test/lint/`assembleDebug` CI check in `ci.yml` (PR #93, merge `a743b83`); Android device/JNI/Media3
runtime, signing, store distribution and the release workflow remain **UNVERIFIED**/planned, and
the unsigned debug APK is not uploaded or signed.

## Mobile exemptions (owner-approved 2026-12-18)

This is the **only owner-approved exemption list**; no exemptions may be added silently, and
changing it requires owner approval. Mobile platforms must mark only the following as
unsupported through capability flags with graceful degradation — disable or hide the affected
control, or explain it through capability negotiation, and never crash or silently fail —
instead of attempting desktop-only implementations:

- **GLSL shader stack / mpv-only filters**: debanding, motion interpolation and libmpv filter
  graphs (`@lumina_*` filters, shader stacks, mpv-only options). Reason: mpv/GLSL filter graph
  not available on mobile backends (owner-approved carve-out).
- **yt-dlp stream resolution**: playlist/stream resolution through yt-dlp. Reason: external
  yt-dlp CLI unavailable in mobile sandbox; direct HTTP/HTTPS/HLS playback must still work
  without yt-dlp.
- **ffmpeg CLI-dependent features**: clip/GIF/WebP export, contact sheets, subtitle burn-in and
  embedded transcript extraction. Reason: external ffmpeg CLI unavailable in mobile sandbox.

Additional rules (part of the approved exemption rules, not a license to add further
exemptions):

- Desktop-only integrations map to platform equivalents rather than literal parity: MPRIS, SMTC,
  tray/menu-bar, EWMH pin and Unix IPC map to AVSession, Now Playing/MediaSession/notification
  controls and platform single-instance handling.
- Mobile sandbox config/data/temp directories must be injected by the host with no XDG
  assumptions (the OHOS bridge `init` options already inject `dataDir`/`configDir` and set the
  core overrides; hosts supply sandbox paths).
- Exemptions must disable or hide the affected control, or explain it through capability
  negotiation; they must never crash or silently fail. Mobile must still meet the P1/P2 core
  experience and all non-exempt P3 features to the Linux baseline.
- Platform docs own per-platform verification details; they cannot add exemptions beyond this
  owner-approved list.

## Capability negotiation

Existing on the baseline commit:

- `lumina-core` exposes `HwDecCapabilities` and `PlaybackBackend::hwdec_capabilities()`;
  `MpvBackend` reports target-appropriate modes, and the controller, persisted config
  normalization, settings and menus resolve/filter modes against reported capabilities.
- The OHOS skeleton has crate-local `AvPlayerCapabilities`/`AvPlayerBackend::capabilities()` with
  conservative v1 flags, and degrades or rejects unsupported commands with warnings/errors.

In progress (W1, Compass Item 101 / T2): the shared capability model adds
`PlaybackCapabilities` and `BackendFeature` with `PlaybackBackend::capabilities()`. Existing mpv
backends get a conservative default/full-capability result so compatibility is preserved, and the
existing `HwDecCapabilities`/`hwdec_capabilities()` contract is extended alongside it. These
symbols are not on the baseline commit yet and are marked **In progress** in this v1 document.

Backends (mpv, Android Media3, iOS AVPlayer, HarmonyOS AVPlayer) declare supported features.
The controller and UI consult `PlaybackBackend::capabilities()` to disable, hide or explain
unsupported actions with graceful OSD/empty states instead of hardcoding platform names.

FFI/contract ownership: the mobile FFI contract surface is owned by Keel in mobile-only crates
(UniFFI single-source proposal for Swift/Kotlin; HarmonyOS keeps `napi-ohos` through
`lumina-ohos-bridge`). Shared interface contracts remain Compass-owned via Helm. The source of
truth for interfaces is [`docs/OWNERSHIP.md`](OWNERSHIP.md) and the code.
