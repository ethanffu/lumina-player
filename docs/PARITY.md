# Cross-platform parity matrix (v1)

Status baseline for this W-D parity/verification sync: main
`09a6533f7ce61b84a230b7a9bbff0960c1b617a3` (2026-12-19 UTC; superseded tracked baselines
`76694a488b909ae69ed3cc2a7d47cb64f154abbe`,
`bf7dc3191620b003fabadf18c40ee5fe045eca06` and
`8d85e37d81e19fbcfc397960f42bf276817e9de6`, prior W-D baseline
`47a1be27f56aa85f06e1c8e97cca0c3ac99183bf`). This updates the W0 v1 tracking baseline
`e18258358ee7daeba3a63639dc74dafd9279f93f` (2026-12-18) and historical v1 baseline
`61864beb68f81a578fad9cfc1e182e5de67424bf` for merged W0/W-A1/W-A2/W-C wave PRs and shared
catalog/docs work including W-A2 iOS #154, Windows D3d11va engine wiring #155, macOS parity
follow-up #156 and Windows custom manifest/embed-resource #158; statuses remain deliberately
conservative and device/runtime/signing behavior stays **UNVERIFIED**.

This is the v1 reference for platform feature parity. It records what is actually on `main` at
the baseline commit, not planned intent. Statuses are deliberately conservative: CI compile or
headless coverage is distinguished from device runtime verification. `docs/FEATURES.md` remains
the detailed desktop feature reference, and each platform document owns its own verification
details (`docs/ANDROID.md`, `docs/IOS.md`, `docs/WINDOWS.md`, `docs/MACOS.md`,
`docs/TESTING.md`, `ohos/README.md` and [`docs/OHOS.md`](OHOS.md) exist on `main`).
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
| **Anchor (Linux)** | Linux modules in `crates/lumina-platform/src/{mpris,inhibit,niri,notify_desktop,tray,watcher,window}.rs` and tests; `crates/lumina-backend-mpv/{src/renderer_egl.rs,src/analysis.rs,tests/headless_playback.rs}`; current Linux packaging directories `packaging/{arch,appimage,docker,scripts}/**` (planned `packaging/linux/**`), `assets/linux/**`, `docs/PACKAGING.md`, `.github/workflows/release-linux.yml`, `.github/scripts/check-release-versions.sh`, `crates/lumina-app/debian/**`; Linux acceptance content in `docs/LINUX_P1_ACCEPTANCE.md`/`docs/LINUX_P2_ACCEPTANCE.md` |
| **Rudder (Windows)** | `crates/lumina-platform/src/windows/**`, `crates/lumina-platform/tests/windows_*.rs`, `assets/windows/**`, `packaging/windows/**`, `.github/workflows/release-windows.yml`, `docs/WINDOWS.md`; `crates/lumina-backend-mpv/src/renderer_windows.rs` is landed and wired in PR #143; `crates/lumina-app/src/windows.rs`/`src/platform/windows/**` are planned |
| **Tiller (macOS)** | `crates/lumina-platform/src/macos/**`, `crates/lumina-app/src/macos.rs`, `assets/macos/**`, `packaging/macos/**`, `.github/workflows/release-macos.yml`, `docs/MACOS.md`; `crates/lumina-backend-mpv/src/renderer_macos.rs` is landed and wired in PR #139; `crates/lumina-app/src/platform/macos/**` is planned |
| **Skiff (Android)** | `android/**`, `crates/lumina-backend-android/**`, `crates/lumina-android-bridge/**`, `packaging/android/**`, `docs/ANDROID.md`; `assets/android/**` and `.github/workflows/release-android.yml` are planned |
| **Sextant (iOS/iPadOS)** | `ios/**`, `crates/lumina-backend-ios/**`, `crates/lumina-ios-bridge/**`, `packaging/ios/**`, `docs/IOS.md`, gated draft `.github/workflows/release-ios.yml`; `assets/ios/**` is planned |
| **Lantern (HarmonyOS phone/tablet/PC)** | `ohos/**`, `crates/lumina-backend-ohos/**`, `crates/lumina-ohos-bridge/**`, `ohos/README.md`, and [`docs/OHOS.md`](OHOS.md) (shared-doc entry created in W-D, platform content owned by Lantern); `crates/lumina-platform-ohos/**`, `packaging/ohos/**`, `assets/ohos/**` and `.github/workflows/release-ohos.yml` remain planned |

For the P2/P3 gap-row mobile cells below, the platform deliverable roots are Android `android/**`
plus `crates/lumina-backend-android/**`/`crates/lumina-android-bridge/**` (`docs/ANDROID.md`),
iOS/iPadOS `ios/**` plus `crates/lumina-backend-ios/**`/`crates/lumina-ios-bridge/**`
(`docs/IOS.md`), and HarmonyOS phone/tablet/PC `ohos/**` plus
`crates/lumina-backend-ohos/**`/`crates/lumina-ohos-bridge/**` (`ohos/README.md`; [`docs/OHOS.md`](OHOS.md)).
All mobile security/runtime/signing boundaries stay as stated in each platform doc.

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
| P4 Signing / store distribution | Platform leads; owner-gated | `docs/MACOS.md`, `docs/WINDOWS.md`, `docs/ANDROID.md`, `docs/IOS.md`, `ohos/README.md`, `docs/OHOS.md`; no signing material on main | Owner-gated out of W-A/W-B/W-C scope |
| P4 Verification checklist / platform docs | Beacon (shared register/docs), platform leads (platform docs), Anchor (Linux acceptance content) | `docs/{PARITY,TESTING,VERIFICATION}.md`; `docs/{WINDOWS,MACOS,ANDROID,IOS,OHOS}.md`; `ohos/README.md`; `docs/LINUX_P1_ACCEPTANCE.md`/`docs/LINUX_P2_ACCEPTANCE.md` | W0 baseline; W-D register/PARITY updates after each merged wave; W-C desktop docs checks |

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

At the W-D sync baseline `09a6533` (2026-12-19; prior tracked baselines `76694a4`, `bf7dc31` and
`8d85e37`), merged wave PRs are recorded with CI evidence in [`docs/VERIFICATION.md`](VERIFICATION.md):
W0 docs/contracts (#114–#117, #120, #122, #124, #125), CI hooks (#119, #138), W-A1 Android
(#128), iOS (#133) and HarmonyOS (#134), W-A2 Android (#148), HarmonyOS phone/tablet/PC (#147)
and iOS (#154, replacing closed #150), shared W-A2 catalog keys (#149, #151), W-C macOS menu bar/
notifications/power (#121, #126), Metal EDR renderer/HDR policy (#130, #139), headless Metal
smoke-assertion fix (#141) and macOS parity follow-up #156 (notification artwork, renderer
capability honesty, docs refresh), Windows shared engine/tray/helper/SMTC/GPU work (#127, #129,
#131, #132, #135, #136, #137, #140, #142, #143, #146), Windows `D3d11va` hwdec capability wiring
(#155) and Windows custom application manifest/embed-resource build support (#158). iOS W-A2 is
merged via #154; #150 remains closed and not merged. Device/emulator runtime and signing/store
distribution remain **UNVERIFIED**.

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
status. Windows `windows-test` runs fmt, targeted Clippy, `lumina-platform` tests and
`lumina-mobile-core` tests (PR #119, merge `f0610db`), and since PR #138 (merge `54358b4`) also
runs the Windows-clean `lumina-core` lib tests (eight Unix-specific tests explicitly skipped) plus
the `app_paths`, `platform_capabilities` and `shared_contracts_models` integration targets;
full workspace Clippy and `lumina-ui` test binaries remain out of scope on `windows-latest`.
macOS CI runs `lumina-platform` and `lumina-backend-mpv` headless tests; shared
`lumina-core`/`lumina-ui` tests run on Linux CI. iOS's `Partial` P0 cells reflect host CI
format/Clippy/tests for the two iOS Rust crates, an unsigned simulator `xcodebuild` compile/link
and the unsigned simulator LuminaCoreKit SwiftPM XCTest run (`ios-simulator` in
`cross-platform.yml`, added by PR #119, merge `f0610db`; 8 tests, 0 failures at PR #119 run
`50428468420`). Device cross-compile/xcframework assembly, simulator/device runtime, AVFoundation
behavior, device Swift runtime and signing remain unverified, and the W2/P1 SwiftUI/AVPlayer app
(#101) links the Rust static library through its simulator build phase.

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
C-ABI client; `ios-simulator` verifies host Rust fmt/Clippy/tests, an unsigned simulator
`xcodebuild` compile/link (including the Rust static-library build phase) and the LuminaCoreKit
SwiftPM XCTest suite, without launching the app. All iOS P1 cells are `Unverified`: simulator and
device AVFoundation runtime, C-ABI runtime, device cross-compile/xcframework assembly and signing
are unverified; W-A1 #133 adds external subtitle discovery/styled overlay for external documents
(runtime UNVERIFIED), while chapters, screenshots and transforms remain degraded placeholders.

HarmonyOS phone/tablet W2/P1 (#97 merge `3d3694f`) adds URL/local sources (with
`ohos.permission.INTERNET`), queue management, transport, capability-gated embedded track
selection, Preferences settings persistence, fullscreen/orientation/adaptive layout and
base/dark/`zh_CN` resources. `ohos.yml` compiles the Rust crates for the OHOS target, builds the
NAPI bridge and packages/verifies an unsigned HAP, so all P1 cells are `Unverified`; on-device
AVPlayer/NAPI/network/track-switch/Preferences/multi-form and HTTP(S)/HLS runtime remain
**UNVERIFIED**, and screenshots/A-B loop remain unsupported (W-A1 #134 adds external subtitle
discovery/styled overlay, runtime UNVERIFIED). HarmonyOS PC
(2-in-1) has no separate platform directory or `crates/lumina-platform-ohos`; the shared
`ohos/**` shell declares `default`/`tablet`/`2in1` device types with a 720vp adaptive layout and
fullscreen/split/floating window modes, so the same P1 loop is packaged for `2in1` and marked
`Unverified` (no PC form-factor device validation).

### P2 — Core experience

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Subtitle discovery + basic styling | Done | Unverified | Unverified | Partial | Unverified | Unverified | Unverified |
| Media library (scan/grid/resume) | Done | Unverified | Unverified | Unverified | Unverified | Unverified | Unverified |
| History / playlists / favorites / search | Done | Unverified | Unverified | Unverified | Unverified | Unverified | Unverified |
| Themes / locale | Done | Unverified | Unverified | Unverified | Unverified | Unverified | Unverified |
| Background audio / mini player | Done | Unverified | Unverified | Partial | Partial | Planned | Planned |
| System media session / integration | Done | Unverified | Unverified | Partial | Planned | Planned | Planned |
| Keyboard / pointer shortcuts | Done | Unverified | Unverified | Unverified | Unverified | Unverified | Unverified |

Notes: Linux P2 cells stay `Done` from workspace/headless coverage with interactive GUI/compositor
checks remaining manual. Windows P2 code (SMTC, tray, notifications, named-pipe IPC, idle inhibit,
window visibility/raise, power, always-on-top, subtitle font fallback, capability-honest UI gating
and the shared D3D11VA/GPU-only contract) is merged (#127, #129, #131, #132, #135, #136, #137,
#140, #142 SMTC `art_url` forwarding) and CI-compiled/tested on `windows-test`, but all Windows
device/runtime behavior remains **UNVERIFIED**. macOS Now Playing/media keys, idle inhibition,
always-on-top, Apple Event file-open, Unix-socket IPC, menu bar status item, track-change
notifications and native power actions are implemented (#121, merge `1dab663`) and wired into the
shared platform bridge/power facades (#126, merge `4710830`), and #156 (head `1f2b2f4`, merge
`76694a4`) attaches stat-checked/decoded cached local artwork to legacy track notifications
(`ARTWORK_PATH_SUPPORTED=true`); these compile in `macOS compile check`, while macOS P2 system
integration is `Unverified` (implemented and CI-compiled, not validated on Mac hardware, including
notification artwork delivery).

Android W-A1 (#128, merge `7e71828`) adds external subtitle parsing/discovery/basic Media3
styling (SRT/VTT/ASS/SSA; SAF/`content://` sidecar auto-discovery unsupported with an explained
manual SAF picker; Media3 `SubtitleView` basic styling only), System/Dark/Light + six-accent theme
and System/English/`简体中文` locale persistence with shared catalog sync, focus-aware
keyboard/pointer shortcuts, honest 35-flag parity/exemption capability projection and fixed deny
exemption UI. Android W-A2 (#148, merge `db35ea5`) adds SAF document-tree/local folder scanning
and grid/list library with resume, history, saved playlists/M3U, favorites, global search, queue
sort/reverse/deduplicate and honest P2 content capability projection. `ci.yml` current main run
`50491570359` on `09a6533` has `Android crates check` and `Android Gradle build check` success;
PR #148 head `aa29d88` checks pass (`ci.yml` `50450728119`, `cross-platform.yml` `50450728116`,
`ohos.yml` `50450728107`, `quality.yml` `50450728171`). Subtitle discovery remains `Partial`
(SAF/`content://` sidecar auto-discovery unsupported); themes/locale, shortcuts, media library and
history/playlists/favorites/search are `Unverified` (code merged and host Rust/JVM/Robolectric
tests pass; device/JNI/SAF/Media3/input/persistence runtime **UNVERIFIED**). MediaStore collection
scanning, smart/custom playlists, library tags/watched state, artist/album grouping, thumbnails,
background audio/mini player beyond the basic Media3 `MediaSessionService` skeleton and full
media-session runtime remain deferred/`Planned`/`Partial`; `docs/ANDROID.md` owns platform limits.

iOS W-A1 (#133, merge `fc3932f`) implements external subtitle discovery/parsing (SRT/VTT/ASS/SSA)
with a styled SwiftUI overlay, themes/locale catalog/accent tokens, keyboard/pointer shortcuts and
the shared 35-flag parity/exemption capability projection. PR #133 head `fb800ba` checks pass
(`ci.yml` `50443681411`, `cross-platform.yml` `50443681414`, `ohos.yml` `50443681395`,
`quality.yml` `50443681458`), and current main `cross-platform.yml` run `50491570371` on
`09a6533` passes `iOS simulator build check`. Subtitle discovery/styling, themes/locale and
shortcuts are `Unverified`: host Rust tests, simulator compile/link and LuminaCoreKit SwiftPM
XCTest are CI-only and no simulator/device app runtime, styled overlay rendering, folder-picker
security-scope retention or hardware-keyboard behavior was validated on Apple hardware.
W-A2 iOS merged via replacement PR #154 (head `09c09a6`, merge `e56e31e`, merged
2026-12-19T12:44:18Z; branch `ethanffu/sextant-wa2-ios-p2-a2` restored after #150 was **closed and
not merged** at 2026-12-19T07:06:25Z with head `11a7a5d` and no merge commit). PR #154 head
checks pass (`ci.yml` `50486907604`, `cross-platform.yml` `50486907581`, `ohos.yml`
`50486907554`, `quality.yml` `50486907614`), adding iOS library scan/resume, history, saved
playlists/M3U, favorites, built-in smart playlists, global search, queue sort/reverse/deduplicate
and honest P2 capability projection. Library/history/playlists/favorites/search are `Unverified`:
code, host Rust tests, simulator compile/link and LuminaCoreKit XCTest are CI-only, with no
simulator/device app runtime. Remaining P2 gaps include custom smart-playlist rule editing not
exposed, placeholder artwork/thumbnails only (no seek thumbnails), synchronous scan/bounded
metadata probe follow-ups, and background audio/PiP/media-session integration still absent;
`Background audio / mini player` stays `Partial` (Info.plist mode declared only; capability reports
background audio unsupported) and `System media session / integration` stays `Planned` (Now
Playing/AVAudioSession not wired). Fixed deny exemptions remain unsupported capability flags and
all simulator/device AVFoundation/rendering/security-scope/SQLite/keyboard/appearance runtime
remains **UNVERIFIED**; `docs/IOS.md` owns platform limits.

HarmonyOS phone/tablet and 2-in-1 W-A1 (#134, merge `bffa71d`) implements external sidecar
discovery/parsing via shared core, an ArkUI overlay with basic styling persisted to `config.toml`
(embedded AVPlayer subtitle tracks cannot be styled/hidden; outline is border-approximated; ASS
override/bilingual/P3 tools absent), in-app theme/locale/accent persistence with Prism catalog
keys plus namespaced `ohos.*` local additions, 18 discoverable keyboard/remote shortcuts with
text-input/picker focus isolation, and additive parity/p2/platform/exemption capability metadata
preserving old wire fields. HarmonyOS W-A2 (#147, merge `c4fdfac`) adds Rust content contracts
and ArkUI Library/History/Saved/Favorites/Search tabs, smart playlists, tags, M3U import/export
and honest P2 capability projection; native video-frame thumbnails are absent
(`thumbnail.available` false, placeholder tiles). `ohos.yml` current main run `50491570397` on
`09a6533` has both jobs success; PR #147 head `888ddda` checks pass (`ci.yml` `50452121325`,
`cross-platform.yml` `50452121306`, `ohos.yml` `50452121343`, `quality.yml` `50452121386`).
Subtitle discovery/styling, themes/locale, shortcuts, media library and history/playlists/
favorites/search are `Unverified` on both HarmonyOS columns; background audio/mini player,
AVSession and media-session integration remain `Planned`. All device/NAPI/AVPlayer/sandbox
persistence/multi-form runtime remains **UNVERIFIED**; `ohos/README.md` owns platform limits.
[`docs/OHOS.md`](OHOS.md) is the shared HarmonyOS summary, but on `main` it predates #147 (last
touched by #145) and still states that media library/history/playlists/favorites/search are not
implemented; it is stale pending Lantern refresh and does not override the merged #147/#149/#151
evidence above. Shared catalog keys from #149/#151 are additive only and do not change desktop
runtime. Desktop-only integrations map to mobile equivalents rather than requiring literal
parity (see Mobile exemptions).

### P3 — Feature parity

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) | Exemption reason |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Advanced subtitle tools | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| Audio engine (EQ/crossfade/gapless/ReplayGain/channel mix) | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| Video transforms / crop / rotate / deinterlace | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| HDR / tone mapping / color | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| GLSL shaders / mpv-only filters | Done | Unverified | Unverified | Exempt | Exempt | Exempt | Exempt | mpv/GLSL filter graph not available on mobile backends (owner-approved carve-out) |
| Seek thumbnails | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| Danmaku | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| yt-dlp stream resolution | Done | Unverified | Unverified | Exempt | Exempt | Exempt | Exempt | external yt-dlp CLI unavailable in mobile sandbox; direct HTTP/HTTPS/HLS still required |
| ffmpeg export / contact sheets / subtitle burn-in / embedded transcript extraction | Done | Unverified | Unverified | Exempt | Exempt | Exempt | Exempt | external ffmpeg CLI unavailable in mobile sandbox |
| Playback profiles / smart chapter skip / bookmarks | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |
| Sleep timer / watch stats / continue watching | Done | Unverified | Unverified | Planned | Planned | Planned | Planned | — |

Notes: macOS's pre-wave v1 video baseline was SDR BGRA8 with the shared software renderer plus
VideoToolbox-copy. W-C adds the VideoToolbox-copy + IOSurface/Metal EDR renderer and HDR
render/fallback policy (#130, merge `cc11941`) and wires `RendererKind::Metal` into the shared
dispatch with software-renderer fallback (#139, merge `40fadfa`); #141 (merge `3cd70cd`) updates
the headless smoke assertion to accept the Metal renderer. `macOS compile check` passes on
current main `cross-platform.yml` run `50491570371` (`09a6533`), so macOS HDR/tone mapping/color
is `Unverified` (code merged and CI-compiled, Mac hardware/EDR runtime **UNVERIFIED**). #156
(head `1f2b2f4`, merge `76694a4`) adds pure `RendererRuntimeState` live capability reporting so
detached/downgraded/fatal renderer states no longer claim HDR/EDR/10-bit output; device EDR/Metal
runtime remains **UNVERIFIED**. Windows
shared engine/capability honesty, subtitle font fallback, renderer/PCM hooks, named-pipe PCM
analysis availability, WGL renderer module, SMTC artwork field and `art_url` forwarding, WGL
renderer shared-dispatch wiring with `RendererKind::WglPbo`/`SwRenderer` fallback, the `WglPbo`
reporting fix and the shared D3D11VA/GPU-only capability contract are merged (#129, #131, #135,
#136, #137, #140, #142, #143, #146); `lumina-mobile-core` mirrors `D3d11va` (#144), and #155
(head `68efa48`, merge `bf7dc31`) advertises Windows `AutoSafe`/`D3d11va`/`Off` from
`MpvBackend::hwdec_capabilities` via pure host tests and hosted CI. Windows P3 cells remain
`Unverified` with Windows GPU/D3D11VA `d3d11va-copy`/WGL/PCM device runtime **UNVERIFIED**.
W-B mobile P3 non-exempt work is not merged; HarmonyOS `AvPlayerBackend` accepts unsupported
cosmetic commands as degraded no-ops with one warning per command kind and returns errors for
hard-unsupported track/chapter commands; non-exempt P3 mobile features remain planned and
capability-gated, while the owner-approved exemptions are fixed deny flags with explained degrade
UI (#128/#134). The owner-approved mobile exemptions and their reasons are listed below.

### P4 — Release maturity

| Feature group | Linux | Windows | macOS | Android (phone/tablet) | iOS/iPadOS | HarmonyOS phone/tablet | HarmonyOS PC (2-in-1) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Unsigned packaging / release pipeline | Done | Partial | Partial | Planned | Planned | Partial | Planned |
| Signing / store distribution | Planned | Planned | Partial | Planned | Planned | Planned | Planned |
| Verification checklist / platform docs | Done | Partial | Partial | Partial | Partial | Partial | Partial |

Notes: Linux has `release-linux.yml` building unsigned `.deb`, `.rpm` and `.AppImage` artifacts
and attaching them to tagged GitHub releases, plus `docs/TESTING.md`/`docs/PACKAGING.md`. Windows
has portable/NSIS scripts and resource assets but no release workflow or CI artifact build.
macOS has `build-app.sh`/`build-dmg.sh`, `Info.plist`, entitlements, cask template and draft
`sign-and-notarize.sh`; nothing is signed/notarized/published, and no release workflow or secrets
are on `main`. OHOS builds an unsigned HAP in CI in `ohos.yml` (no artifact upload/signing), with
the local build still documented in `ohos/README.md` and the shared [`docs/OHOS.md`](OHOS.md)
status/verification summary (which predates #147 and is pending Lantern refresh); there is no
signing/store path. Tiller's macOS parity follow-up #156 refreshed `docs/MACOS.md` with a P3
acceptance matrix/manual runbook and honest renderer/notification-artwork status. Mobile release workflows, signing and store distribution require later owner
approval (Phase 1 mobile CI is compile/build-only and does not sign, upload artifacts or release).
Android's `Partial` for verification checklist/platform docs reflects `docs/ANDROID.md` (verified
vs **UNVERIFIED** checklist) landing on `main` and the `android-build` Gradle test/lint/`assembleDebug`
CI check in `ci.yml` (PR #93, merge `a743b83`; W-A1 #128 and W-A2 #148 extend host/JVM/Robolectric
tests); Android device/JNI/Media3 runtime, signing, store distribution and the release workflow
remain **UNVERIFIED**/planned, and the unsigned debug APK is not uploaded or signed. iOS's
`Partial` for verification checklist/platform docs reflects merged W-A1 #133 and W-A2 #154
updating `docs/IOS.md` with an implemented-vs-**UNVERIFIED** capability matrix and checklist;
simulator and device app runtime and signing remain **UNVERIFIED**. HarmonyOS phone/tablet and PC verification
docs are `Partial`: `ohos/README.md` and `docs/OHOS.md` cover the shared shell and unsigned HAP
packaging with no device/PC validation, signing, install or store path, though `docs/OHOS.md`
predates #147 and is pending Lantern refresh.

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
  `PlaybackCapabilities`, `BackendFeature` and `PlaybackBackend::capabilities()`; PR #140 adds
  `HwDecMode::D3d11va` (`d3d11va-copy`, aliases `d3d11va-copy`/`d3d11`/`d3d11-va`),
  `BackendFeature::GPU_ONLY`, `PlaybackCapabilities::{desktop_software,without_gpu_only}` and
  matching parity helpers, and makes config normalization drop GPU-only settings whose backing
  feature is absent. `MpvBackend` reports target-appropriate hwdec modes (Linux `vaapi`/`nvdec`/
  `vulkan`; macOS `videotoolbox`; Windows now `auto-safe`/`d3d11va`/`off` via shared engine #155
  with no runtime probe; OHOS/other currently `auto-safe`/`off`), the controller, persisted config
  normalization, settings and menus resolve/filter modes against reported capabilities, the
  desktop Linux baseline remains `desktop_full`, and software-rendered backends can opt into
  `desktop_software` honesty. `lumina-mobile-core` mirrors `D3d11va` in its mobile FFI/UI
  capability model (#144).
- `lumina-mobile-core` provides the shared `UiCapabilitySnapshot` contract; Android and OHOS
  expose additive `uiCapabilities` JSON alongside `playbackCapabilities`, plus the shared mobile
  parity/exemption wire payloads consumed by #128/#134 and extended with W-A1/W-A2 capability
  projections (#133/#147/#148/#154), and iOS emits `uiCapabilities`, `parityCapabilities`,
  `p2Capabilities` and `exemptions` from the shared mobile-core types via merged W-A1 #133 and
  W-A2 #154.
- The Android `ExoPlayerCapabilities`, iOS `IosCapabilities` and HarmonyOS `AvPlayerCapabilities`/
  `AvPlayerBackend::capabilities()` project narrow shared `PlaybackCapabilities` instead of
  `desktop_full`; the HarmonyOS backend retains conservative v1 flags, advertises implemented P2
  subtitle/appearance and W-A2 content features, and degrades or rejects unsupported commands
  with warnings/errors. Android W-A1/W-A2 and iOS W-A1/W-A2 capability projections declare only
  implemented P2 features; custom smart-playlist rule editing, placeholder thumbnails,
  background audio/media session and P3 flags remain false or capability-gated.

Backends (mpv, Android Media3, iOS AVPlayer, HarmonyOS AVPlayer) declare supported features.
The controller and UI consult `PlaybackBackend::capabilities()` to disable, hide or explain
unsupported actions with graceful OSD/empty states instead of hardcoding platform names; the
shared UI capability-gating work is on `main` (PR #99).

FFI/contract ownership: the mobile FFI contract surface is owned by Keel in mobile-only crates
(UniFFI single-source proposal for Swift/Kotlin; HarmonyOS keeps `napi-ohos` through
`lumina-ohos-bridge`). Shared interface contracts remain Compass-owned via Helm. The source of
truth for interfaces is [`docs/OWNERSHIP.md`](OWNERSHIP.md) and the code.
