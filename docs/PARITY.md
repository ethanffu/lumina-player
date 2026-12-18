# Cross-platform parity matrix (v1)

Status baseline: main `61864beb68f81a578fad9cfc1e182e5de67424bf` (2026-12-18).

This is the v1 reference for platform feature parity. It records what is actually on `main` at
the baseline commit, not planned intent. Statuses are deliberately conservative: CI compile or
headless coverage is distinguished from device runtime verification. `docs/FEATURES.md` remains
the detailed desktop feature reference, and each platform document owns its own verification
details (`docs/ANDROID.md`, `docs/IOS.md`, `docs/WINDOWS.md`, `docs/MACOS.md`,
`docs/TESTING.md` and `ohos/README.md` exist on `main`; `docs/OHOS.md` is still planned).
The living verification register is maintained in [`docs/VERIFICATION.md`](VERIFICATION.md).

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

Shared foundation work is split among active module leads via Helm: `lumina-core`, the
`lumina-platform` façade, `lumina-app`, root manifests and shared interface contracts are
Compass-owned; shared `lumina-ui` (GPUI interface, controls, modals, i18n, theme) is owned by
Prism; the shared `lumina-backend-mpv` playback-engine core is owned by Chord, while Anchor keeps
Linux EGL/headless integration (`renderer_egl`, `analysis`, `headless_playback`); mobile-only
crates and FFI contracts inside them are Keel-owned; shared CI/quality gates/shared docs are
Beacon-owned. See [`docs/OWNERSHIP.md`](OWNERSHIP.md).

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

W2/P1 basic playback loops have landed on `main` for all three mobile platforms, with CI coverage
limited to compile/test/build/package boundaries (detailed in `docs/TESTING.md`). Android (#102
merge `607ed2f`) adds the `android/**` Compose player UI, Media3 host, SAF/local and direct HTTP(S)
URL entry, transport/track/queue/settings/fullscreen handling and expanded JNI bridge contract;
`android-check` verifies host Rust checks/tests for `lumina-backend-android`/`lumina-android-bridge`,
and `android-build` verifies Gradle JVM unit tests, lint and unsigned debug APK assembly (no NDK,
emulator, signing, artifact upload or Rust bridge build). Android device/JNI/SAF/Media3/
MediaSession runtime remains unverified. iOS/iPadOS (#101 merge `5d6afa1`) adds the SwiftUI
player/library/settings UI, `AVPlayerHost`, embedded track selection, full-screen playback and
C-ABI client; `ios-simulator` verifies host Rust fmt/Clippy/tests plus an unsigned simulator
`xcodebuild` compile/link (including the Rust static-library build phase), while simulator/device
runtime, Swift XCTest execution, device cross-compile/xcframework, AVFoundation behavior and
signing remain unverified. HarmonyOS phone/tablet (#97 merge `3d3694f`) adds URL/local sources with
`ohos.permission.INTERNET`, queue management, transport, capability-gated embedded track
selection, Preferences settings persistence, adaptive/fullscreen/orientation layout and
base/dark/`zh_CN` resources; `ohos.yml` compiles the Rust crates for `aarch64-unknown-linux-ohos`,
builds the NAPI bridge and packages/verifies an unsigned HAP (including `default`/`tablet`/`2in1`
device types), while device/NAPI/AVPlayer/network/Preferences/multi-form runtime, AVSession and
signing remain unverified. HarmonyOS PC (2-in-1) has no separate platform directory or workspace
crates on `main` (`crates/lumina-platform-ohos` is not present); the shared `ohos/**` adaptive
shell declares `2in1`, packages the same P1 code in the unsigned HAP, and remains device-unverified.

## Feature matrix

### P0 — Build & Launch

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Compile in CI / unsigned app artifact | Done | Partial | Partial | Partial | Partial | Partial | Partial |
| Shared core tests pass | Done | Partial | Partial | Partial | Partial | Partial | Partial |

Notes: Linux CI builds and attaches unsigned `.deb`/`.rpm`/`.AppImage` artifacts in
`release-linux.yml`. Windows/macOS have compile checks (macOS also headless tests) and unsigned
packaging skeletons, but no CI artifact build. OHOS phone/tablet and the shared `2in1` device
declaration build an unsigned HAP in CI in `ohos.yml` (no signing or artifact upload) from the
shell documented in `ohos/README.md`; the W2/P1 loop (#97) is packaged into that HAP, but
on-device/NAPI/AVPlayer runtime remains unverified. No separate HarmonyOS PC platform directory or
`crates/lumina-platform-ohos` exists on `main`, so the HarmonyOS PC P0 cells are `Partial` from the
shared shell only and multi-form device behavior remains unverified. Android's `Partial` P0 cells
reflect host CI checks for the two Android Rust crates (`android-check` in `ci.yml`) plus the
`android-build` job's Gradle unit-test, lint and `assembleDebug` run producing an unsigned debug
APK that is not uploaded or signed; the W2/P1 Compose/Media3 loop (#102) is CI-compiled/tested but
Android device/JNI/SAF/Media3 runtime remains unverified. `crates/lumina-mobile-core` is a root
workspace member on this baseline and supplies the extracted media frame/thumbnail/probe contracts
plus host/session skeleton re-exported by `lumina-backend-mpv`, without changing platform runtime
status. Windows `windows-test` runs `lumina-platform` tests only, and macOS CI runs
`lumina-platform` and `lumina-backend-mpv` tests; shared `lumina-core`/`lumina-ui` tests run on
Linux CI. iOS's `Partial` P0 cells reflect host CI format/Clippy/tests for the two iOS Rust crates
plus an unsigned simulator `xcodebuild` build (`ios-simulator` in `cross-platform.yml`);
simulator/device runtime, AVFoundation behavior and signing remain unverified, and the W2/P1
SwiftUI/AVPlayer app (#101) links the Rust static library through its simulator build phase (no
device cross-compile/xcframework or Swift XCTest execution in CI).

### P1 — Basic playback

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Local playback (picker/URI) | Done | Unverified | Unverified | Unverified | Unverified | Unverified | Unverified |
| Network URL playback (direct HTTP/HTTPS/HLS) | Done | Unverified | Unverified | Partial | Unverified | Unverified | Unverified |
| Transport: play/pause/seek/volume/speed | Done | Unverified | Unverified | Unverified | Unverified | Unverified | Unverified |
| Audio/subtitle track switch | Done | Unverified | Unverified | Unverified | Unverified | Unverified | Unverified |
| Settings persistence | Done | Unverified | Unverified | Unverified | Unverified | Unverified | Unverified |
| Basic playlist/queue | Done | Unverified | Unverified | Unverified | Unverified | Unverified | Unverified |
| Fullscreen / rotation / window | Done | Unverified | Unverified | Unverified | Unverified | Unverified | Unverified |

Notes: Linux remains the P1 reference; its automated/headless acceptance coverage and manual
desktop checklist are in `docs/LINUX_P1_ACCEPTANCE.md` (manual Wayland/X11 checks were not executed
in the headless environment). Windows and macOS keep their existing `Unverified` cells:
`docs/WINDOWS.md` and `docs/MACOS.md` own their P1 readiness/checklists, with shared code compiled
in CI and macOS headless SW tests/Windows pure-logic suites covering code paths only; interactive
GUI/device/media-key/hardware-decode behavior remains unverified.

Android W2/P1 (#102 merge `607ed2f`) adds the `android/**` Compose player UI, SAF local picker,
direct HTTP(S) URL dialog, Media3 host, transport/queue/settings/fullscreen-orientation handling
and expanded JNI bridge contract. `android-check` verifies host Rust checks/tests and
`android-build` verifies Gradle JVM unit tests, lint and unsigned debug APK assembly; all Android
`Unverified` cells are implemented and CI-compiled/tested only. Network URL playback is `Partial`
because only direct HTTP(S) is wired (no HLS module, custom headers, yt-dlp or DRM); device/JNI/
SAF/Media3 runtime and Rust cross-compile remain **UNVERIFIED**.

iOS/iPadOS W2/P1 (#101 merge `5d6afa1`) adds the SwiftUI player/library/settings/full-screen UI,
`AVPlayerHost` local/direct HTTP(S)/HLS playback and embedded audio/subtitle selection, and the
C-ABI client; `ios-simulator` verifies host Rust fmt/Clippy/tests plus an unsigned simulator
`xcodebuild` compile/link (including the Rust static-library build phase). All iOS P1 cells are
`Unverified`: simulator/device AVFoundation runtime, Swift XCTest execution, C-ABI runtime, device
cross-compile/xcframework assembly and signing are unverified; external subtitle overlay, chapters,
screenshots and transforms remain degraded placeholders deferred to C4.

HarmonyOS phone/tablet W2/P1 (#97 merge `3d3694f`) adds URL/local sources (with
`ohos.permission.INTERNET`), queue management, transport, capability-gated embedded track
selection, Preferences settings persistence, fullscreen/orientation/adaptive layout and
base/dark/`zh_CN` resources. `ohos.yml` compiles the Rust crates for the OHOS target, builds the
NAPI bridge and packages/verifies an unsigned HAP, so all P1 cells are `Unverified`; on-device
AVPlayer/NAPI/network/track-switch/Preferences/multi-form and HTTP(S)/HLS runtime remain
**UNVERIFIED**, and external subtitles/screenshots/A-B loop remain unsupported. HarmonyOS PC
(2-in-1) has no separate platform directory or `crates/lumina-platform-ohos`; the shared
`ohos/**` shell declares `default`/`tablet`/`2in1` device types with a 720vp adaptive layout and
fullscreen/split/floating window modes, so the same P1 loop is packaged for `2in1` and marked
`Unverified` (no PC form-factor device validation).

### P2 — Core experience

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Subtitle discovery + basic styling | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |
| Media library (scan/grid/resume) | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |
| History / playlists / favorites / search | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |
| Themes / locale | Done | Unverified | Unverified | Planned | Planned | Partial | Partial |
| Background audio / mini player | Done | Unverified | Unverified | Partial | Partial | Planned | Planned |
| System media session / integration | Done | Unverified | Partial | Partial | Planned | Planned | Planned |
| Keyboard / pointer shortcuts | Done | Unverified | Unverified | Planned | Planned | Planned | Planned |

Notes: Linux P2 cells stay `Done` from workspace/headless coverage with interactive GUI/compositor
checks remaining manual. Windows has SMTC, tray, notifications, named-pipe IPC, idle inhibit,
power and always-on-top modules merged and wired, plus hosted pure-logic/Windows platform tests,
but no device validation. macOS has Now Playing/media keys, idle inhibition, always-on-top, Apple
Event file-open and Unix-socket IPC merged; menu bar (`NSStatusItem`) is planned, notifications
are a deferred no-op and native power actions are non-Linux stubs, so System media
session/integration stays `Partial`.

Mobile P2 on this baseline: Android has no external subtitle discovery or basic styling (P1 only
embeds audio/text track selection), no library scan/grid/resume UI, no history/saved-playlist/
favorites/search UI, fixed dark Material3 colors and English-only `strings.xml` (no theme/locale
switching), no mini player/PiP and no keyboard/pointer shortcuts. Its basic Media3
`MediaSessionService` skeleton (shared ExoPlayer, notification/foreground-service permissions,
service started when playing) is CI-compiled, so `Background audio / mini player` and `System
media session / integration` are `Partial`, but foreground/notification/system-control/background
runtime is **UNVERIFIED** on device. iOS P1 has `AVPlayerHost` and embedded track selection only:
no external subtitle overlay/discovery/styling, no library scan/grid/resume UI, no
history/favorites/search UI, English-only strings and no theme/locale switching, and no
keyboard/pointer shortcuts. `Info.plist` declares the background-audio mode and the contract
flags `supports_background_audio`/`supports_picture_in_picture` are true, so `Background audio /
mini player` is `Partial`, but AVAudioSession background behavior, PiP/mini player and device
runtime are unverified; `System media session / integration` is `Planned` because Now Playing/
remote-command integration is not wired in the iOS app (the "Now Playing" label is only the
in-app player tab). HarmonyOS phone/tablet and 2-in-1 have base English plus `zh_CN` strings and
light/dark color resources from #97, so `Themes / locale` is `Partial` (system resource selection
only, no in-app locale/theme switch or shared `lumina-ui` i18n reconciliation), but AVSession,
background audio/audio focus, mini player, library/history/favorites/search UI, external subtitle
discovery/styling and keyboard/pointer shortcuts remain `Planned`; the shell is foreground-only
with only `ohos.permission.INTERNET`, and all resource/runtime behavior is device-**UNVERIFIED**.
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

- `lumina-core` exposes `HwDecCapabilities`, `PlaybackBackend::hwdec_capabilities()`,
  `PlaybackCapabilities`, `BackendFeature` and `PlaybackBackend::capabilities()`; `MpvBackend`
  reports target-appropriate hwdec modes, the controller, persisted config normalization, settings
  and menus resolve/filter modes against reported capabilities, and mpv backends keep a
  conservative/full-capability result so compatibility is preserved.
- `lumina-mobile-core` provides the shared `UiCapabilitySnapshot` contract; Android and OHOS
  expose additive `uiCapabilities` JSON alongside `playbackCapabilities`, while iOS exposes
  `playbackCapabilities` only (optional `uiCapabilities` is a follow-up).
- The Android `ExoPlayerCapabilities`, iOS `IosCapabilities` and HarmonyOS `AvPlayerCapabilities`/
  `AvPlayerBackend::capabilities()` project narrow shared `PlaybackCapabilities` instead of
  `desktop_full`; the HarmonyOS backend retains conservative v1 flags and degrades or rejects
  unsupported commands with warnings/errors.

Backends (mpv, Android Media3, iOS AVPlayer, HarmonyOS AVPlayer) declare supported features.
The controller and UI consult `PlaybackBackend::capabilities()` to disable, hide or explain
unsupported actions with graceful OSD/empty states instead of hardcoding platform names; the
shared UI capability-gating work is on `main` (PR #99).

FFI/contract ownership: the mobile FFI contract surface is owned by Keel in mobile-only crates
(UniFFI single-source proposal for Swift/Kotlin; HarmonyOS keeps `napi-ohos` through
`lumina-ohos-bridge`). Shared interface contracts remain Compass-owned via Helm. The source of
truth for interfaces is [`docs/OWNERSHIP.md`](OWNERSHIP.md) and the code.
