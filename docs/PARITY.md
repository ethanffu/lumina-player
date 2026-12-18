# Cross-platform parity matrix (v1)

Status baseline for this W0 tracking update: main
`e18258358ee7daeba3a63639dc74dafd9279f93f` (2026-12-18). Feature statuses are unchanged from
the v1 baseline `61864beb68f81a578fad9cfc1e182e5de67424bf` and remain deliberately conservative.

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

## Row-to-deliverable ownership mapping

This mapping ties every parity row/feature group to its owning bot/lead and deliverable path or
platform document, consistent with [`docs/OWNERSHIP.md`](OWNERSHIP.md). Linux remains the reference
baseline; platform docs own per-platform verification details and cannot add exemptions beyond the
owner-approved list in this document.

### Lead and platform deliverable roots

| Lead bot | Parity deliverable roots and docs |
| :--- | :--- |
| **Compass** | `crates/lumina-core/**`, `crates/lumina-platform/{Cargo.toml,src/lib.rs,src/dialog.rs,src/power.rs,src/ipc.rs}`, `crates/lumina-app/{Cargo.toml,src/main.rs}`, root `Cargo.toml`/`Cargo.lock`/`.cargo/**`, shared interface contracts, `assets/icons/**` |
| **Prism** | `crates/lumina-ui/**` (GPUI interface, controls, modals, i18n, theme, capability-gating UI, keymap, mini player and overlays) |
| **Chord** | `crates/lumina-backend-mpv/{Cargo.toml,src/lib.rs,src/frame.rs,src/engine/**,src/thumbnail.rs,src/video_probe.rs,src/renderer_sw.rs}` |
| **Keel** | `crates/lumina-mobile-core/**` (platform-agnostic media contracts, host/session skeleton, `UiCapabilitySnapshot`; future mobile-only crates and FFI contracts inside Keel-owned crates) |
| **Beacon** | `.github/workflows/{ci,cross-platform,ohos,quality}.yml`, shared quality/config gates, shared docs `docs/{ARCHITECTURE,CONFIGURATION,FEATURES,KEYBINDINGS,PARITY,TESTING,VERIFICATION}.md` and the other shared docs listed in `docs/OWNERSHIP.md` |
| **Anchor (Linux)** | Linux modules in `crates/lumina-platform/src/{mpris,inhibit,niri,notify_desktop,tray,watcher,window}.rs` and tests; `crates/lumina-backend-mpv/{src/renderer_egl.rs,src/analysis.rs,tests/headless_playback.rs}`; `packaging/**` Linux content, `assets/linux/**`, `docs/PACKAGING.md`, `.github/workflows/release-linux.yml`, `.github/scripts/check-release-versions.sh`, `crates/lumina-app/debian/**`; Linux acceptance content in `docs/LINUX_P1_ACCEPTANCE.md`/`docs/LINUX_P2_ACCEPTANCE.md` |
| **Rudder (Windows)** | `crates/lumina-platform/src/windows/**`, `crates/lumina-platform/tests/windows_*.rs`, `assets/windows/**`, `packaging/windows/**`, `.github/workflows/release-windows.yml`, `docs/WINDOWS.md`; `crates/lumina-backend-mpv/src/renderer_windows.rs` and `crates/lumina-app/src/windows.rs`/`src/platform/windows/**` are planned |
| **Tiller (macOS)** | `crates/lumina-platform/src/macos/**`, `crates/lumina-app/src/macos.rs`, `assets/macos/**`, `packaging/macos/**`, `.github/workflows/release-macos.yml`, `docs/MACOS.md`; `crates/lumina-backend-mpv/src/renderer_macos.rs` and `crates/lumina-app/src/platform/macos/**` are planned |
| **Skiff (Android)** | `android/**`, `crates/lumina-backend-android/**`, `crates/lumina-android-bridge/**`, `packaging/android/**`, `docs/ANDROID.md`; `assets/android/**` and `.github/workflows/release-android.yml` are planned |
| **Sextant (iOS/iPadOS)** | `ios/**`, `crates/lumina-backend-ios/**`, `crates/lumina-ios-bridge/**`, `packaging/ios/**`, `docs/IOS.md`, gated draft `.github/workflows/release-ios.yml`; `assets/ios/**` is planned |
| **Lantern (HarmonyOS phone/tablet/PC)** | `ohos/**`, `crates/lumina-backend-ohos/**`, `crates/lumina-ohos-bridge/**`, `ohos/README.md`; `crates/lumina-platform-ohos/**`, `packaging/ohos/**`, `assets/ohos/**`, `.github/workflows/release-ohos.yml` and `docs/OHOS.md` are planned |

For the P2/P3 gap-row mobile cells below, the platform deliverable roots are Android `android/**`
plus `crates/lumina-backend-android/**`/`crates/lumina-android-bridge/**` (`docs/ANDROID.md`),
iOS/iPadOS `ios/**` plus `crates/lumina-backend-ios/**`/`crates/lumina-ios-bridge/**`
(`docs/IOS.md`), and HarmonyOS phone/tablet/PC `ohos/**` plus
`crates/lumina-backend-ohos/**`/`crates/lumina-ohos-bridge/**` (`ohos/README.md`; `docs/OHOS.md`
planned). All mobile security/runtime/signing boundaries stay as stated in each platform doc.

### P0, P1 and P4 row mapping

| Parity row | Owning lead(s) | Deliverable paths / docs | Program wave |
| :--- | :--- | :--- | :--- |
| P0 Compile in CI / unsigned app artifact | Beacon (CI), Compass/Prism/Chord/Keel (shared crates), all platform leads | `.github/workflows/{ci,cross-platform,ohos}.yml`; `crates/**`; platform roots above; `docs/TESTING.md`, `docs/VERIFICATION.md` | Baseline; W-C P4 unsigned packaging checks; every wave keeps CI green |
| P0 Shared core tests pass | Compass, Prism, Chord, Keel; Beacon CI | `crates/lumina-{core,ui,backend-mpv,mobile-core}/**` tests; `.github/workflows/ci.yml`; `docs/TESTING.md` | Baseline; W0 shared contracts; every wave adds tests |
| P1 Local playback (picker/URI) | Compass (core contracts), Chord (mpv engine), Prism (UI), platform leads | `crates/lumina-core/src/{backend.rs,playlist.rs,state,storage.rs}`; `crates/lumina-backend-mpv/src/{lib.rs,engine/**}`; `crates/lumina-ui/src/{player,modals}/**`; platform roots and platform docs | P1 baseline (landed W2); no W-A/W-B reassignment in W0 |
| P1 Network URL playback (direct HTTP/HTTPS/HLS) | Compass, Chord, Prism, platform leads | `crates/lumina-core/src/{config.rs,stream.rs,backend.rs}`; `crates/lumina-backend-mpv/src/engine/**`; `crates/lumina-ui/src/modals/**`; platform roots and platform docs | P1 baseline; Android Partial remains direct HTTP(S) only |
| P1 Transport: play/pause/seek/volume/speed | Compass, Chord, Prism, platform leads | `crates/lumina-core/src/{state/**,backend.rs,config.rs}`; `crates/lumina-backend-mpv/src/engine/**`; `crates/lumina-ui/src/{controls,player}/**`; platform roots | P1 baseline |
| P1 Audio/subtitle track switch | Compass, Chord, Prism, platform leads | `crates/lumina-core/src/{backend.rs,subtitles.rs}`; `crates/lumina-backend-mpv/src/engine/**`; `crates/lumina-ui/src/{player,controls}/**`; platform roots | P1 baseline |
| P1 Settings persistence | Compass, Prism, platform leads | `crates/lumina-core/src/{config.rs,storage.rs}`; `crates/lumina-ui/src/modals/**`, `i18n.rs`; platform host paths inject sandbox config/data directories | P1 baseline |
| P1 Basic playlist/queue | Compass, Prism, platform leads | `crates/lumina-core/src/{playlist.rs,storage.rs,state/**}`; `crates/lumina-ui/src/{sidebar.rs,player}/**`; platform roots | P1 baseline |
| P1 Fullscreen / rotation / window | Prism, Compass (façade/app wiring), Anchor, Rudder, Tiller, Skiff, Sextant, Lantern | `crates/lumina-ui/src/{player,mini_player.rs,gestures.rs}`; `crates/lumina-platform/src/{lib.rs,ipc.rs}`; `crates/lumina-app/src/main.rs`; platform roots (including OHOS `2in1` adaptive shell) | P1 baseline; HarmonyOS PC `2in1` remains shared-shell only |
| P4 Unsigned packaging / release pipeline | Anchor, Rudder, Tiller, Skiff, Sextant, Lantern; Beacon (shared CI/docs review) | Platform packaging/assets roots and release workflows above; `docs/PACKAGING.md`; `docs/TESTING.md`; no artifact upload/signing in shared PR CI | W-C P4 docs/unsigned packaging checks; mobile release workflows remain owner-gated |
| P4 Signing / store distribution | Platform leads; owner-gated | `docs/MACOS.md`, `docs/WINDOWS.md`, `docs/ANDROID.md`, `docs/IOS.md`, `ohos/README.md`, planned `docs/OHOS.md`; no signing material on main | Owner-gated out of W-A/W-B/W-C scope |
| P4 Verification checklist / platform docs | Beacon (shared register/docs), platform leads (platform docs), Anchor (Linux acceptance content) | `docs/{PARITY,TESTING,VERIFICATION}.md`; `docs/{WINDOWS,MACOS,ANDROID,IOS}.md`; `ohos/README.md`; `docs/LINUX_P1_ACCEPTANCE.md`/`docs/LINUX_P2_ACCEPTANCE.md` | W0 baseline; W-D register/PARITY updates after each merged wave; W-C desktop docs checks |

### P2/P3 gap-row mapping to owner, deliverable and wave

Mobile P2 gap rows are **W-A**; mobile P3 non-exempt gap rows and the exemption degrade audit
are **W-B**; Windows/macOS desktop gap rows are **W-C** (including macOS menu bar/notifications/
power and macOS HDR/10-bit/GPU renderer work, which is in scope this round). Current matrix
statuses are unchanged by this mapping.

| Gap row | Shared lead — deliverable | Mobile owners — deliverable (wave) | Desktop gap owners — deliverable (wave) |
| :--- | :--- | :--- | :--- |
| P2 Subtitle discovery + basic styling | Compass `crates/lumina-core/src/{subtitles.rs,subtitles/**,sub_search.rs}`; Prism `crates/lumina-ui/src/{player,modals/**,i18n.rs}`; Chord `crates/lumina-backend-mpv/src/engine/**` | Skiff Android roots (W-A); Sextant iOS roots (W-A); Lantern OHOS roots (W-A) | Rudder `crates/lumina-platform/src/windows/**`/`docs/WINDOWS.md` (W-C parity audit); Tiller `crates/lumina-platform/src/macos/**`/`crates/lumina-app/src/macos.rs`/`docs/MACOS.md` (W-C parity audit) |
| P2 Media library (scan/grid/resume) | Compass `crates/lumina-core/src/{library.rs,storage.rs,config.rs}`; Prism `crates/lumina-ui/src/{library_grid.rs,library_groups.rs,sidebar.rs}`; Chord `crates/lumina-backend-mpv/src/{thumbnail.rs,video_probe.rs}`; Keel `crates/lumina-mobile-core/src/media/**` | Skiff Android roots (W-A); Sextant iOS roots (W-A); Lantern OHOS roots (W-A) | Rudder Windows roots (W-C audit); Tiller macOS roots (W-C audit) |
| P2 History / playlists / favorites / search | Compass `crates/lumina-core/src/{storage.rs,playlist.rs,library.rs,config.rs}`; Prism `crates/lumina-ui/src/{sidebar.rs,library_grid.rs,modals/**}` | Skiff Android roots (W-A); Sextant iOS roots (W-A); Lantern OHOS roots (W-A) | Rudder Windows roots (W-C audit); Tiller macOS roots (W-C audit) |
| P2 Themes / locale | Prism `crates/lumina-ui/src/{theme.rs,i18n.rs}`; Compass `crates/lumina-core/src/config.rs` | Skiff Android roots (W-A); Sextant iOS roots (W-A); Lantern OHOS roots (W-A) | Rudder Windows roots (W-C audit); Tiller macOS roots (W-C audit) |
| P2 Background audio / mini player | Prism `crates/lumina-ui/src/{mini_player.rs,player/**}`; Chord `crates/lumina-backend-mpv/src/engine/**`; Keel `crates/lumina-mobile-core/src/{host.rs,session.rs,ui_capabilities.rs}` | Skiff Android roots (W-A); Sextant iOS roots (W-A); Lantern OHOS roots (W-A) | Rudder Windows roots (W-C audit); Tiller macOS roots (W-C audit) |
| P2 System media session / integration | Compass `crates/lumina-platform/src/{lib.rs,ipc.rs}`/`crates/lumina-app/src/main.rs`; Anchor Linux MPRIS/tray/inhibit modules (reference); Prism `crates/lumina-ui/src/i18n.rs` | Skiff `android/**` Media3 `MediaSessionService` + Android roots (W-A); Sextant `ios/**` Now Playing/AVAudioSession + iOS roots (W-A); Lantern `ohos/**` AVSession + OHOS roots (W-A) | Rudder `crates/lumina-platform/src/windows/**` SMTC/tray/IPC (W-C audit); Tiller `crates/lumina-platform/src/macos/**` + `crates/lumina-app/src/macos.rs` menu bar/notifications/power/Now Playing (W-C) |
| P2 Keyboard / pointer shortcuts | Prism `crates/lumina-ui/src/{keymap.rs,controls/**,modals/**}` | Skiff Android roots (W-A); Sextant iOS roots (W-A); Lantern OHOS roots (W-A) | Rudder Windows roots (W-C audit); Tiller macOS roots (W-C audit) |
| P3 Advanced subtitle tools | Compass `crates/lumina-core/src/{subtitles.rs,subtitles/**,cue.rs,sub_search.rs}`; Prism `crates/lumina-ui/src/{player,modals,controls}/**`; Chord `crates/lumina-backend-mpv/src/engine/**` | Skiff Android roots (W-B); Sextant iOS roots (W-B); Lantern OHOS roots (W-B) | Rudder Windows roots (W-C P3 audit/closure); Tiller macOS roots (W-C P3 audit/closure) |
| P3 Audio engine (EQ/crossfade/gapless/ReplayGain/channel mix) | Compass `crates/lumina-core/src/{config.rs,state/**}`; Chord `crates/lumina-backend-mpv/src/engine/**`; Prism `crates/lumina-ui/src/{audio_view.rs,modals/**}` | Skiff Android roots (W-B); Sextant iOS roots (W-B); Lantern OHOS roots (W-B) | Rudder Windows roots (W-C); Tiller macOS roots (W-C) |
| P3 Video transforms / crop / rotate / deinterlace | Compass `crates/lumina-core/src/{config.rs,backend.rs}`; Chord `crates/lumina-backend-mpv/src/{renderer_sw.rs,engine/**}`; Prism `crates/lumina-ui/src/{video_canvas.rs,modals/**}` | Skiff Android roots (W-B); Sextant iOS roots (W-B); Lantern OHOS roots (W-B) | Rudder Windows roots (W-C); Tiller macOS roots (W-C) |
| P3 HDR / tone mapping / color | Compass `crates/lumina-core/src/{config.rs,backend.rs}`; Chord `crates/lumina-backend-mpv/src/{renderer_sw.rs,engine/**}`; Prism `crates/lumina-ui/src/{osd.rs,modals/**}` | Skiff Android roots (W-B); Sextant iOS roots (W-B); Lantern OHOS roots (W-B) | Tiller + Chord/Compass via Helm: macOS HDR/10-bit and GPU renderer in scope (W-C), `crates/lumina-platform/src/macos/**`/`crates/lumina-app/src/macos.rs`/`docs/MACOS.md` + shared playback-engine work; Rudder Windows roots (W-C audit) |
| P3 GLSL shaders / mpv-only filters (Exempt) | Compass `crates/lumina-core/src/{backend.rs,platform_capabilities.rs}`; Chord `crates/lumina-backend-mpv/src/engine/**` (mpv reference); Prism `crates/lumina-ui/src/{capabilities.rs,modals/**,i18n.rs}`; Keel `crates/lumina-mobile-core/src/ui_capabilities.rs` | Skiff Android roots (W-B exemption degrade audit); Sextant iOS roots (W-B exemption degrade audit); Lantern OHOS roots (W-B exemption degrade audit) | Rudder Windows roots (W-C audit); Tiller macOS roots (W-C audit); Linux reference via Anchor/Chord |
| P3 Seek thumbnails | Keel `crates/lumina-mobile-core/src/media/thumbnail.rs`; Chord `crates/lumina-backend-mpv/src/{thumbnail.rs,engine/**}`; Prism `crates/lumina-ui/src/{controls,player,library_grid.rs}` | Skiff Android roots (W-B); Sextant iOS roots (W-B); Lantern OHOS roots (W-B) | Rudder Windows roots (W-C); Tiller macOS roots (W-C) |
| P3 Danmaku | Compass `crates/lumina-core/src/danmaku.rs`; Prism `crates/lumina-ui/src/{danmaku_overlay.rs,modals/**}` | Skiff Android roots (W-B); Sextant iOS roots (W-B); Lantern OHOS roots (W-B) | Rudder Windows roots (W-C); Tiller macOS roots (W-C) |
| P3 yt-dlp stream resolution (Exempt) | Compass `crates/lumina-core/src/{stream.rs,config.rs}`; Prism `crates/lumina-ui/src/{modals/**,i18n.rs}` capability gating | Skiff Android roots (W-B exemption degrade audit); Sextant iOS roots (W-B exemption degrade audit); Lantern OHOS roots (W-B exemption degrade audit) | Rudder Windows roots (W-C audit); Tiller macOS roots (W-C audit); Linux reference via Anchor/Compass |
| P3 ffmpeg export / contact sheets / subtitle burn-in / embedded transcript extraction (Exempt) | Compass `crates/lumina-core/src/{export.rs,contact_sheet_text.rs,subtitles.rs,subtitles/**,process.rs}`; Chord `crates/lumina-backend-mpv/src/engine/**`; Prism `crates/lumina-ui/src/{modals/**,transcript_panel.rs,i18n.rs}` | Skiff Android roots (W-B exemption degrade audit); Sextant iOS roots (W-B exemption degrade audit); Lantern OHOS roots (W-B exemption degrade audit) | Rudder Windows roots (W-C audit); Tiller macOS roots (W-C audit); Linux reference via Anchor/Compass |
| P3 Playback profiles / smart chapter skip / bookmarks | Compass `crates/lumina-core/src/{profiles.rs,chapters.rs,bookmark_export.rs,config.rs,storage.rs}`; Prism `crates/lumina-ui/src/{player,modals,controls}/**` | Skiff Android roots (W-B); Sextant iOS roots (W-B); Lantern OHOS roots (W-B) | Rudder Windows roots (W-C); Tiller macOS roots (W-C) |
| P3 Sleep timer / watch stats / continue watching | Compass `crates/lumina-core/src/{state/**,storage.rs,config.rs}`; Prism `crates/lumina-ui/src/{stats_overlay.rs,player,modals}/**` | Skiff Android roots (W-B); Sextant iOS roots (W-B); Lantern OHOS roots (W-B) | Rudder Windows roots (W-C); Tiller macOS roots (W-C) |

Signing/store distribution and release credentials remain owner-gated and are not part of W-A, W-B or
W-C deliverables. The owner-approved mobile exemption list below is unchanged; W-B includes its
degrade audit so exempt controls disable/hide/explain cleanly without crashing or silently failing.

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

## Parity program waves (W0, owner-approved)

The owner-approved parity program (Helm item 9: four phases W0/W-A/W-B/W-C plus cross-cutting
W-D/W-E follow-through) runs on the current `main` line and supersedes ad-hoc P2/P3 gap tracking. It is separate from the historical rollout waves W1–W4
above, which remain the status vocabulary for landed work. The execution waves are:

- **W0 — contracts and tracking first**: shared contracts, ownership and row-to-deliverable
  mapping, verification register fields and CI test expectations (`docs/PARITY.md`,
  `docs/TESTING.md`, `docs/VERIFICATION.md`, and shared contract PRs). W0 does not change feature
  statuses.
- **W-A — mobile P2 parity**: Android (Skiff), iOS/iPadOS (Sextant) and HarmonyOS phone/tablet/PC
  (Lantern) close P2 core-experience gaps; shared contracts go through Compass/Prism/Chord/Keel
  and shared CI/docs through Beacon.
- **W-B — mobile P3 non-exempt parity**: mobile P3 features not on the owner-approved exemption
  list below, plus the exemption degrade audit (capability negotiation disables/hides/explains
  without crashing or silently failing).
- **W-C — desktop gaps**: macOS menu bar/notifications/power actions (Tiller); macOS HDR/10-bit
  and GPU renderer are in scope this round; Windows/macOS P3 code-level parity audit and gap
  closure (Rudder/Tiller); P4 documentation and unsigned packaging checks (platform owners with
  Beacon shared docs/CI). Signing and store distribution remain owner-gated and out of scope.
- **W-D — verification register and PARITY updates**: Beacon updates `docs/VERIFICATION.md` and
  `docs/PARITY.md` row statuses/evidence after each merged wave PR, with CI run + commit + date.
- **W-E — bug discovery and fixes**: defects found during waves are fixed by the owning bot with
  regression tests; Helm routes any needed status/evidence update back to Beacon (W-D).

Program scope is all owner-approved parity work, including macOS HDR/10-bit/GPU renderer in W-C;
only signing/store distribution and release credentials are owner-gated out of scope. Current
matrix statuses stay honest and conservative until implementation and CI/device evidence exist.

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
