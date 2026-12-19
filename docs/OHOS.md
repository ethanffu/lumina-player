# HarmonyOS (phone, tablet and PC/2-in-1)

> **Status: implementation compiled/packaged in CI only; device runtime, signing and store
> behavior are UNVERIFIED.** There is no HarmonyOS device/emulator, signing profile, install/launch
> validation or release workflow on `main`. Every runtime claim below is **UNVERIFIED**; the full
> platform detail remains in Lantern-owned [`ohos/README.md`](../ohos/README.md).

This Lantern-owned summary covers the HarmonyOS phone/tablet/PC columns of
[`docs/PARITY.md`](PARITY.md) and [`docs/VERIFICATION.md`](VERIFICATION.md); Beacon owns the shared
verification/parity register entries and updates them through the W-D flow. Platform ownership and
verification boundaries follow [`docs/OWNERSHIP.md`](OWNERSHIP.md); `ohos/README.md` remains the
detailed Lantern-owned platform reference and this page references it rather than replacing it.

## Ownership and scope

- **Platform lead:** Lantern owns HarmonyOS phone, tablet and PC/2-in-1 scope: `ohos/**`
  (Stage/ArkTS shell, EntryAbility, resources, hvigor files, native glue),
  `crates/lumina-backend-ohos/**` (pure-Rust AVPlayer contract/DTOs/capabilities) and
  `crates/lumina-ohos-bridge/**` (NAPI cdylib).
- **Shared docs/CI:** `docs/PARITY.md`, `docs/VERIFICATION.md` and `docs/TESTING.md` are updated
  by Beacon through the W-D register flow; the shared `.github/workflows/ohos.yml` compile/package
  workflow is Beacon-owned. This page summarizes the platform scope from PR #134 (W-A1),
  PR #147 (W-A2) and `ohos/README.md`.
- **Still planned:** `crates/lumina-platform-ohos/**` (no separate HarmonyOS PC platform crate or
  directory exists on `main`), `packaging/ohos/**`, `assets/ohos/**` and
  `.github/workflows/release-ohos.yml` (requires later owner approval). Signing, certificates,
  Huawei account, store distribution, telemetry and background playback are out of scope.
- **Package identity:** bundle name `io.github.ethanffu.luminaplayer`, app label `Lumina Player`,
  version `0.1.0`; HarmonyOS 5.0+ (NEXT) Stage shell built against API 18 (SDK `5.1.0(18)`),
  `modelVersion` `5.1.0`, declaring phone (`default`), tablet (`tablet`) and PC/2-in-1 (`2in1`)
  form factors in the shared shell.
- **Permission scope (P1):** `entry/src/main/module.json5` declares only
  `ohos.permission.INTERNET` (reason `reason_internet`, `usedScene` `EntryAbility`/`inuse`) for
  network URL playback. No storage, media-library or background (`KEEP_BACKGROUND_RUNNING` /
  `backgroundModes`) permission is requested.

## Current status

Statuses use the verification register definitions in
[`docs/VERIFICATION.md`](VERIFICATION.md): CI compile/package evidence is never treated as device
runtime verification.

| Area | Code / CI status on `main` | Device/runtime status |
| :--- | :--- | :--- |
| P0 OHOS-target Rust check (`lumina-core`, `lumina-backend-ohos`, `lumina-ohos-bridge`) | **VERIFIED (CI only)** — `OHOS compile check` in `ohos.yml` | Not device runtime verification |
| P0 NAPI bridge `.so` build + unsigned debug HAP packaging/content check | **VERIFIED (CI packaging only)** — `OHOS ArkTS/HAP unsigned build` in `ohos.yml` (`ohpm install`, `hvigorw assembleHap`, unzip content check; unsigned, no upload/install) | Signing, install, launch and NAPI loading on device **UNVERIFIED** |
| P1 basic playback loop (#97 merge `3d3694f`) | Implemented in source and CI-compiled/packaged; external single-instance/background/AVSession and P3 features not included | **UNVERIFIED** on device (AVPlayer/NAPI/surface/Preferences/picker/multi-form) |
| P2 core experience A1 (#134 merge `bffa71d`) | Subtitle discovery/basic styling, theme/locale and keyboard/pointer/remote shortcuts implemented and consumed by the shell; host Rust contract tests and OHOS compile/HAP packaging pass in CI | **UNVERIFIED** on device (see limitations below) |
| P2 core experience A2 (W-A2 #147 merge `c4fdfac`) | Media library (scan/grid/resume), history, saved playlists/M3U import-export, favorites/tags and global search implemented in `lumina-backend-ohos::content`, `lumina-ohos-bridge` and the ArkTS content browser; host Rust contract tests and OHOS compile/HAP packaging pass in CI | **UNVERIFIED** on device (library/content browser, SQLite persistence, M3U `base_dir` resolution and picker flows) |
| P2 remaining items | Background audio/mini-player and AVSession/media session are not implemented | **UNVERIFIED** (planned) |
| P3 non-exempt features | Not implemented; capability-gated. Owner-approved exemptions (GLSL shaders/mpv filters, yt-dlp resolution, ffmpeg CLI export/contact sheets/subtitle burn-in/embedded transcript extraction) are fixed deny flags with explained/disabled UI controls | **UNVERIFIED** |
| P4 unsigned packaging / release pipeline | `ohos.yml` builds and verifies an unsigned HAP only; no release workflow, artifact upload or signing | Signing/install/store distribution **UNVERIFIED** |
| HarmonyOS PC (2-in-1) | Shared shell declares `deviceTypes: ["default", "tablet", "2in1"]` with adaptive layout/fullscreen/split/floating modes; same code packaged in the unsigned HAP, no separate PC platform crate | Device/PC form-factor runtime, split/free-window, rotation/safe-area behavior **UNVERIFIED** |

## Implemented scope summary

### P1 basic playback (source baseline, #97 merge `3d3694f`)

- Stage/ArkTS shell renders an adaptive `GridRow`/`GridCol` layout with an `XComponent` surface and
  one `media.AVPlayer` host managed through the synchronous JSON-over-NAPI `lumina_ohos_bridge`
  module (`liblumina_ohos_bridge.so`).
- Local document picker copies media into `${filesDir}/media/`; URL input supports `file://`,
  `http://` and `https://` with `http`/`https` gated on `supports_network` and the approved
  `INTERNET` permission; queue management, transport, seek slider, volume/mute/speed, capability-
  gated audio/subtitle track selection, fullscreen/orientation/adaptive layout, safe-area
  expansion and Preferences persistence (`volume`, `muted`, `speed`, `repeat`, `last_url`) are
  wired. Startup restores the persisted queue without auto-play.
- `AvPlayerHost.ets` owns AVPlayer lifecycle, callbacks, sequential operation execution and
  `pollAvCommands`/`onAvPlayerEvent` wire flow; `EntryAbility.ets` injects sandbox
  `dataDir`/`configDir` paths through `bridge.init` and tracks window size changes.
- Known P1 limits: no background audio/AVSession/audio focus, no external subtitle overlay yet in
  P1 alone, only the single `INTERNET` permission, and no signing/install path.

### P2 core experience A1 (#134 merge `bffa71d`)

1. **External subtitle discovery + basic styling**
   - `lumina-backend-ohos::subtitles` reuses `lumina_core::playlist::discover_external_subtitles`
     for exact/fuzzy/language sidecars (`.srt`, `.vtt`, `.ass`, `.ssa`); `discover_external_subtitles`,
     `add_external_subtitle`, `set_subtitle_style`, `set_subtitle_visibility`,
     `set_subtitle_auto_load`, `set_subtitle_delay` and `set_subtitle_codepage` bridge actions are
     wired.
   - Synthetic external tracks publish merged `TracksUpdated`; shared `PlaybackController` parses
     SRT/VTT/ASS/SSA (encoding auto-detection) and exposes `active_subtitle_cue` plus
     `subtitle_cue_changed`; discovery emits `subtitles_discovered` and populates
     `subtitle_candidates`.
   - ArkUI overlay renders the active external cue with scale/position/color/outline/background
     opacity/bold; the panel supports discovery, sidecar picker import into the sandbox, candidate
     selection, visibility toggle and persisted style editing. Auto-load honors shared
     `SubtitleConfig::auto_load` (projected as `subtitle_auto_load`) and exposes a capability-gated
     On/Off toggle backed by `set_subtitle_auto_load {auto_load}`; the toggle disables with the
     section's unavailable explanation when subtitle discovery is unsupported.
   - Honest limits: AVPlayer embedded/muxed subtitles cannot be styled or hidden by the app
     (deselecting the embedded track is the only native control); outline is border-approximated
     (no glyph outline/shadow engine); ASS overrides, italic styling, bilingual/secondary
     subtitles, cue seeking, online search/download and codepage UI remain absent/P3. Network URIs
     and file descriptors have no scannable directory and return an empty candidate list.
2. **Themes / locale**
   - `update_appearance` patches and persists shared `Config`/`AppearanceConfig` (`language`
     `system|en|zh_cn`, `theme_mode` `system|dark|light`, six Prism accent palettes and clamped HUD
     settings); `snapshot().appearance` restores persisted values on startup.
   - `common/ThemeTokens.ets` mirrors Prism `theme_tokens.tsv` accent ids with exact ARGB values
     (including solid alpha `0xE6` and soft/border alphas; sky `softBg` `#3860B1FB`).
     `common/Localization.ets` uses Prism catalog stable ids for every existing key and explicitly
     namespaced `ohos.*` keys for OHOS-only additions pending a Prism catalog request via Helm.
     Switching language updates all P1 and P2 shell labels/controls; `system` resolves through the
     `locale_probe` OHOS resource (`base=en`, `zh_CN=zh_cn`). P1 resource strings use shared Prism
     catalog ids where exact matches exist and mirrored `ohos.p1.*` local keys otherwise (host tests
     lock EN/`简体中文` parity; only `locale_probe` still reads OS-locale `app.string.*`).
3. **Keyboard / pointer / remote shortcuts**
   - The bridge exposes 18 discoverable shortcut definitions in `snapshot().shortcuts` and a
     `shortcut {id}` action; window/navigation ids are validated by the bridge and executed by the
     ArkTS shell. Modifier-dependent/unreachable chords are intentionally not advertised.
   - Root ArkUI `onKeyEvent` handles external keyboards/remotes (play/pause, seek ±5s, volume ±10,
     mute, fullscreen/back, orientation, next/previous, subtitle/visibility/audio, speed, speed
     reset, Tab focus traversal), consumes recognized keys with `stopPropagation()`, and ignores
     shortcuts while a URL/color `TextInput` is focused or a document picker is active. Existing
     buttons and slider remain pointer controls; the Shortcuts panel lists all definitions.
4. **Capability honesty and exemption degradation**
   - Additive metadata preserves old top-level fields/types: canonical 35
     `parityCapabilities.features` (OHOS declares `subtitle_discovery`,
     `subtitle_basic_styling`, `library_scan`, `library_resume`, `history`, `playlists`,
     `favorites`, `search`, `themes`, `locale`, `shortcuts`; unknown/future strings preserved),
     six legacy `p2Capabilities` aliases derived from them, `platformCapabilities`
     (`externalFfmpeg=false`, `externalYtdlp=false`) and three fixed owner-approved deny
     `exemptions` (`glslShadersMpvFilters`, `ytdlpStreamResolution`,
     `ffmpegCliDependentFeatures`) always `supported:false` with fixed reason/reasonKey; incoming
     `supported:true` is coerced back to false. `uiCapabilities` keeps its snake_case shape and
     advertises implemented subtitle features plus `unknown_features` preservation.
   - Shell consumes the capability payloads (with conservative legacy fallbacks) and renders an
     always-visible Platform limitations panel with disabled controls and Prism degrade keys;
     unimplemented backend commands degrade with one `ohos:` warning/no-op or explicit
     `CoreError::Backend` instead of silent success or panic. The OHOS crates consume the merged
     `lumina-mobile-core` parity/exemption/FFI contracts; subtitle DTOs are serde projections in
     `lumina-backend-ohos` with additive `outline_size`, locked by contract tests to mobile-core
     enum/preset ids.

### P2 core experience A2 — media library, history, playlists, favorites and search (W-A2, #147 merge `c4fdfac`)

- **Persistence/actions**: `lumina-backend-ohos::content` validates/executes the W-A2 library,
  history, saved-playlist, favorites, tags, smart-playlist and global-search actions, projecting
  flattened snake_case content fields in `snapshot()`; every write goes through the shared
  `lumina-core` SQLite `LibraryDb` opened at the bridge-injected `AppPaths` data directory
  (`<filesDir>/lumina/data/library.db`). `ContentSnapshotCache` bounds/reuses the projection and is
  invalidated only on dispatch or content-changing events/tags. Projections are capped
  (`MAX_FAVORITES_PROJECTION=500`, `MAX_SAVED_PLAYLISTS_PROJECTION=200`,
  `MAX_SAVED_PLAYLIST_ITEMS_PROJECTION=500`, `MAX_CUSTOM_SMART_PLAYLISTS_PROJECTION=100`,
  `MAX_TAGS_PROJECTION=200`; library item default limit 500/clamped 5000, history default 200/
  clamped 2000).
- **Library scan/resume**: `scan_library_folder` reuses shared
  `lumina_core::library::scan_library_folder` (depth 16, hidden/non-media/symlink-cycle guards,
  offline audio metadata) and syncs via `apply_library_scan`/`LibraryDb`; resume rules reuse
  `lumina_core::resume_decision` (ignore first 5 s/last 10 s) and `continue_watching` projects
  `recent_in_progress(4)`. Library item views include bounded `tags`, `favorite`, `resume`,
  contract-dimension `thumbnail {available:false}` placeholder metadata and `probe` fields from
  `lumina-mobile-core`; actual frame extraction is not implemented.
- **M3U import/export and resolution**: import/export use the shared decoder/atomic writer
  (UTF-8/UTF-16/GBK, CUE ranges) inside the sandbox. `import_m3u {path, enqueue?, base_dir?}`
  resolves relative entries against the validated explicit `base_dir` when supplied (the shell
  passes the picked URI's source directory via `sourceDirectoryForUri`, keeping the copied playlist
  in `${filesDir}/playlists/`), otherwise the playlist file's parent; regression tests cover a
  copied playlist whose relative entries resolve in a different source directory.
- **ArkTS content browser**: `Index.ets` adds Library/History/Saved/Favorites/Search tabs gated on
  canonical parity flags with unavailable explanations, library grid/list picker import/scan/
  filters/tags/favorite/resume/placeholder cards, History (Continue Watching, two-step Clear),
  Saved playlists/smart-playlist editor/M3U import-export/queue save with overwrite confirm,
  Favorites and merged global Search; all strings use Prism catalog ids or `ohos.*` local keys and
  OSD content/queue feedback localizes via additive `message_key`/`message_args`. Both OHOS crates
  depend directly on `lumina-mobile-core` and consume its shared parity/exemption/FFI/degrade and
  model contracts.
- **Device status**: all W-A2 runtime behavior (SQLite/config persistence across process death,
  picker copies, synchronous scan timing, M3U reload/source-directory access, content browser
  rendering/scroll/focus/re-render, resume-start timing) is **UNVERIFIED** on HarmonyOS hardware/
  emulator.

## Verification

### CI evidence (2026-12-19)

Milestone: PR #134 head `21688a880b3d`, merged as `bffa71de77cd`; historical W-A1 baseline
`47a1be27f56aa85f06e1c8e97cca0c3ac99183bf`; W-A2 PR #147 head `888ddda21969f5dd42a4b7daaaa64e447f2f7f8e`,
merged as `c4fdfac52c27b2870e64647a07c879422a6fe827` (all checks pass: `ohos.yml` run `50452121343`,
`ci.yml` run `50452121325`, `cross-platform.yml` run `50452121306`, `quality.yml` run `50452121386`).
This docs/scope follow-up branch is based on main `8d85e37` or later; only its own PR CI evidence
covers the follow-up changes.

| Workflow / job | PR #134 evidence (`ohos.yml` run `50439808948` on `21688a8`; all checks pass) | Historical W-A1 baseline `47a1be2` |
| :--- | :--- | :--- |
| `ohos.yml` / `OHOS compile check` (`cargo check --locked --target aarch64-unknown-linux-ohos` for `lumina-core`, `lumina-backend-ohos`, `lumina-ohos-bridge`) | pass | pass — run `50443314768` |
| `ohos.yml` / `OHOS ArkTS/HAP unsigned build` (NAPI `.so` build, `ohpm install`, unsigned `hvigorw assembleHap`, content check) | pass | pass — run `50443314768` |
| `ci.yml` host workspace tests/format/Clippy, MSRV, Android checks | pass — run `50439808959` | pass — run `50443314815` |
| `cross-platform.yml` Windows/macOS/iOS compile/tests | pass — run `50439808933` | pass — run `50443314795` |
| `quality.yml` cargo-deny | pass — run `50439808936` | pass — run `50443314760` |

PR #134 also reported local Windows-host (Rust 1.100.1, no OHOS target/toolchain) checks in the PR
body / `ohos/README.md`: `cargo fmt --all -- --check`, clippy for the two OHOS crates and
`cargo test -p lumina-backend-ohos -p lumina-ohos-bridge --locked` (3 backend unit + 27 backend
contract + 10 bridge contract + 9 wire contract tests passing). The OHOS target cross-check, NAPI
`.so` cross-build and unsigned HAP packaging were NOT run on that host and rely on `ohos.yml` CI.

### Toolchain and local build notes

The verified local toolchain baseline documented in `ohos/README.md` is Huawei Command Line Tools
5.1.0.840, SDK 5.1.0.125 (API 18), hvigor 5.18.5, ohpm 5.1.3 and JRE 21. Build commands:

```bash
# Rust OHOS target checks and bridge build
cargo check --locked --target aarch64-unknown-linux-ohos \
  -p lumina-core -p lumina-backend-ohos -p lumina-ohos-bridge
cargo build --locked -p lumina-ohos-bridge --target aarch64-unknown-linux-ohos --release

# Unsigned HAP packaging (copy liblumina_ohos_bridge.so into ohos/entry/libs/arm64-v8a first)
cd ohos
ohpm install --all
hvigorw assembleHap --mode module -p product=default -p buildMode=debug --no-daemon
unzip -l entry/build/default/outputs/default/entry-default-unsigned.hap
```

The expected unsigned HAP output contains `module.json`, `resources.index`, `ets/modules.abc`,
resources and (when copied) `libs/arm64-v8a/liblumina_ohos_bridge.so`; the build emits the expected
`No signingConfig found for product default` warning. Generated artifacts (`ohos/entry/build/`,
`ohos/.hvigor/`, `ohos/oh_modules/`, copied `.so`) are gitignored and must not be committed.
See `ohos/README.md` for full structure, NAPI actions/events/snapshot shapes and smoke path.

## Explicitly unverified / limitations

The following are **UNVERIFIED** on HarmonyOS hardware/emulator (none can be claimed as runtime
verified from CI compile/HAP packaging alone):

- All AVPlayer behavior: local/`file://`/HTTP(S) network playback with `INTERNET`, `fdSrc`
  mapping, surface binding via `XComponent`, buffering percent semantics, `completed` vs `stopped`
  timing, `setSpeed`, track discovery via `getTrackDescription`/`getSelectedTracks`, and
  `selectTrack`/`deselectTrack` switching.
- Picker copy into sandbox paths, `config.toml`/Preferences persistence and reload, sandbox
  directory behavior, and failure/retry handling.
- P2 subtitles: sidecar discovery/import/copy, `auto_load` toggle persistence/behavior, GBK/CJK
  encoding edge cases, ArkUI overlay rendering and positioning over the XComponent surface, CJK
  font metrics, exact `#AARRGGBB` colors, border outline approximation, 250 ms snapshot cue latency,
  and embedded AVPlayer subtitle styling limits.
- P2 themes/locale/shortcuts: visual contrast and OS dark/light resource recomposition, immediate
  in-app locale refresh across P1/P2 shell strings (host EN/`简体中文` coverage and parity are
  verified; rendered runtime refresh is unverified),
  `UIContext.getFocusController().requestFocus` behavior, `onKeyEvent` keyText/keyCode delivery for
  external keyboards/remotes/D-pads/media keys, focus isolation from `TextInput`/picker, and
  pointer/trackpad gestures.
- P2 W-A2 content: library picker copy/scan timing and SQLite/config persistence across process
  death, resume-start timing, M3U reload timing and picker URI source-directory (`base_dir`)
  sibling access, content browser rendering/scroll/focus/mutable-list re-render and thumbnail
  placeholder layout (bridge reports contract dimensions with `available:false`).
- Multi-form behavior: `default`/`tablet`/`2in1` install/launch, rotation/orientation/adaptive
  layout breakpoint, safe-area/notch/status-bar drawing, fullscreen/split/floating modes,
  free-window drag/resize and window-size callback values.
- NAPI module loading/registration/calls from the packaged `.so`, unsigned HAP signing/install/
  launch on device, and any release/store/store-review path.
- P3 non-exempt features remain unimplemented/capability-gated; only the owner-approved exemptions
  are declared as fixed deny flags with graceful degradation. W-A2 library/history/playlists/
  favorites/search are implemented in source and host/CI contracts but remain device-**UNVERIFIED**;
  background audio, AVSession/audio focus, media session integration, mini player and external
  subtitle P3 tools are not implemented.
- The OHOS bridge declaration is a hand-written ambient `.d.ts`; no third-party ohpm dependency is
  used. Structured `MobileError` error codes and `HostBridge`/`HostSession` adoption remain
  follow-up items (see `ohos/README.md`).

## Related documents

- [`ohos/README.md`](../ohos/README.md) — Lantern-owned platform detail, NAPI contract, build and
  smoke-path runbook.
- [`docs/PARITY.md`](PARITY.md) — HarmonyOS phone/tablet and PC/2-in-1 columns and ownership map.
- [`docs/VERIFICATION.md`](VERIFICATION.md) — verification register and wave evidence map.
- [`docs/TESTING.md`](TESTING.md) — documented CI commands and HarmonyOS verification boundary.
- [`docs/OWNERSHIP.md`](OWNERSHIP.md) — ownership boundaries and shared-layer request flow.
