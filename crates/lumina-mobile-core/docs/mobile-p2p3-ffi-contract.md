# Mobile P2/P3 shared contracts and FFI schema

- Status: Keel W0 mobile shared-core contract update (Item 12), built on the merged T2
  capability contract, W3 P2 contract note, T4 bridge alignment note, `docs/PARITY.md` v1 and
  the Helm/Compass parity alignment decision (Compass PR #116, merge `754539d`).
- Scope: only `crates/lumina-mobile-core/**`. No platform crate, bridge crate, shared core,
  root manifest, workflow or shared doc is modified. The existing Kotlin/JNI
  (`lumina-android-bridge`), Swift/C ABI (`lumina-ios-bridge`) and ArkTS/NAPI
  (`lumina-ohos-bridge`) bridges remain owned by Skiff, Sextant and Lantern; this document and
  `mobile-p2p3-ffi-schema.json` define the shared contract they project.
- Canonical P2/P3 decision: this crate does **not** define an independent mobile P2/P3
  capability flag set. It mirrors Compass's 35 snake_case `ParityFeature` identifiers locally
  (std-only, no `lumina-core` dependency) the same way it already mirrors the 39 `UiFeature`
  identifiers. That mirrored 35-flag model is the single canonical mobile P2/P3 capability
  model shells implement against. The existing six `UiP2PlatformCapabilities` booleans remain
  legacy additive convenience aliases derived from the 35 flags. The three owner-approved
  mobile exemptions are separate mobile-core-owned deny flags, never part of the 35 and never
  declarable supported.
- Dependencies: zero new dependencies. All models are pure `std` data types and the wire
  helpers use a crate-private minimal JSON reader/writer instead of `serde`.
- Language: English only. Existing Chinese docs under this directory are earlier work and are
  not translated here.

## 1. Backward-compatibility guarantees

The following existing surfaces are unchanged in values, parsing semantics and re-export
paths:

- `UiFeature` (all 39 `BackendFeature` snake_case identifiers) and `UiHwDecMode`.
  `UiHwDecMode` mirrors the seven shared `HwDecMode` identifiers including the
  additive `D3d11va` (`d3d11va`) mode; the previous six modes, their aliases and
  old six-mode payloads remain valid and never gain `D3d11va` implicitly.
- `UiCommandName`/`UiCommand` (all 46 command mappings), volume/speed clamping and command
  normalization.
- `UiCapabilitySnapshot` fields, `default()` bounds (`0..=150` volume, `0.25..=4.0` speed,
  revision `0`), unknown/future feature string preservation and hwdec empty-list semantics.
- `UiP2SubtitleCapabilities`, `UiP2PlatformCapabilities`, `UiP2Group`,
  `UiP2CapabilityView` behavior and the six P2 platform flags defaulting to `false`.
- Existing host/session/media/bridge DTO shapes and re-exports; the crate still has only its
  existing `parking_lot` dependency.

Additive new data defaults to conservative off/false values. Old payloads that omit the new
fields parse safely to defaults (`UiMobileCapabilitiesWire::default()` ->
`UiP2P3CapabilityView::default()`), unknown T2 and parity feature strings are preserved, and
invalid numeric bounds are still clamped/defaulted by
`UiCapabilitySnapshot::from_parts`/`sanitized()`.

## 2. New mobile domain models (`crates/lumina-mobile-core/src/models/`)

Every model is pure data, derives `Default` (neutral/empty values), and exposes
`validate() -> Result<(), ModelValidationError>`. `ModelValidationError` carries a stable
snake_case `field` name and an English developer-facing `message`; shells localize user-facing
validation errors through their own i18n catalogs. Time fields use explicit `_ms` /
`_unix_ms` names; colors are 24-bit RGB (`0..=0xFFFFFF`). `duration_ms == 0` means unknown
duration everywhere.

| Module | Types | Key validation / behavior |
| :--- | :--- | :--- |
| `models::library` | `LibraryMediaKind`, `LibraryEntry`, `LibraryResumePoint`, `LibraryScanStatus`, `LibraryScanRequest`, `LibraryScanProgress` | Non-empty ids/title/uri, `position_ms <= duration_ms` when duration known, scan roots non-empty, `scanned_files <= total_files` when total known. Defaults: `kind=other`, `status=idle`; booleans `false`. |
| `models::history` | `HistoryEntry`, `PlaylistEntry`, `Playlist`, `FavoriteEntry`, `SearchQuery`, `SearchHit`, `SearchResultSet` | Non-empty required fields, unique `media_id` in a playlist, timestamps ordered when known, `total_matches >= hits.len()`. `SearchQuery::default().limit = 50`, `limit=0` means default, values above `500` fail `validate()` and `effective_limit()` clamps. |
| `models::subtitles` | `SubtitleFormat`, `SubtitleAlignment`, `ExternalSubtitleCandidate`, `SubtitleDiscoveryRequest`, `SubtitleDiscoveryResult`, `SubtitleStyle`, `SubtitleStylePreset` | Candidate `match_score <= 100`, unique candidate uris, style ranges: `font_scale_percent 50..=300`, `background_opacity_percent 0..=100`, `vertical_margin_percent 0..=50`, RGB bounds. Basic style sets: `SubtitleStylePreset::{Default, Large, HighContrast}` via `style()` / `SubtitleStyle::from_preset()`. |
| `models::profiles` | `SmartChapterSkipConfig`, `PlaybackProfile` | All skip flags default `false`; profile `speed 0.25..=4.0`, `volume 0..=150`, nested style validated. |
| `models::bookmarks` | `Bookmark` | Non-empty ids/uri, position within known duration; empty `label` is allowed and means unlabeled. |
| `models::watch` | `WatchStats`, `WatchStatsSummary`, `SleepTimerMode`, `SleepTimer`, `ContinueWatchingEntry` | `completed_count <= play_count`, `completed_media_count <= distinct_media_count`; sleep timer mode-specific invariants (`Duration` requires `duration_ms > 0`, `remaining_ms <= duration_ms`, `fade_out_ms <= duration_ms`; non-duration modes require zero `duration_ms`/`remaining_ms`). |
| `models::danmaku` | `DanmakuPosition`, `DanmakuConfig` | `enabled` defaults `false`; `font_scale_percent 50..=200`, `opacity_percent 0..=100`, `speed_percent 25..=300`, `display_area_percent 0..=100`, `max_on_screen 1..=500`, RGB bounds, no empty blocked keywords. |

Canonical enum identifiers round-trip through `as_str()`/`Display`/`FromStr` with tolerant
aliases (trimmed, case-insensitive). All Rust struct fields are the canonical snake_case wire
keys used by the schema document.

## 3. Canonical mirrored 35-flag mobile parity model

`crates/lumina-mobile-core/src/p2p3_capabilities.rs` adds the std-only mirror of Compass's
shared `ParityFeature` (PR #116):

- `UiParityFeature` — all 35 snake_case identifiers in exact shared canonical order:
  `subtitle_discovery`, `subtitle_basic_styling`, `advanced_subtitle_tools`, `library_scan`,
  `library_resume`, `history`, `playlists`, `favorites`, `search`, `themes`, `locale`,
  `shortcuts`, `background_audio`, `mini_player`, `media_session`, `audio_equalizer`,
  `audio_crossfade`, `audio_gapless`, `audio_replay_gain`, `audio_channel_mix`,
  `video_transform`, `video_crop`, `video_rotate`, `video_deinterlace`, `hdr`, `tone_mapping`,
  `color_management`, `seek_thumbnails`, `danmaku`, `playback_profiles`,
  `smart_chapter_skip`, `bookmarks`, `sleep_timer`, `watch_stats`, `continue_watching`.
  It provides `ALL`, `as_str`, `Display` and `FromStr`; unknown strings are rejected
  individually by `FromStr`.
- `UiParityCapabilities` — canonical capability declaration with `features` (deduplicated,
  canonical order) and `unknown_features` (preserved unknown/future strings, trimmed,
  deduplicated, sorted). `Default` is empty (every parity flag off/false). It provides
  `from_features`, `from_feature_strings` (forward-compatible parse preserving unknown
  strings), `supports`, `supports_all`, `supports_feature_str`, `declares_feature`,
  `has_unknown_features`, and `legacy_p2_platform`.
- `PARITY_FEATURE_WIRE_KEYS` in `ffi_contract` exposes the exact 35 canonical wire strings and
  is unit-tested against `UiParityFeature::ALL`.

### 3.1 Legacy six P2 aliases derived from the 35 flags

The existing `UiP2PlatformCapabilities` booleans remain as legacy additive convenience aliases.
The new combined view derives them from the 35 canonical parity flags with this exact mapping
(`UiParityCapabilities::legacy_p2_platform`, also exposed as
`UiP2PlatformCapabilities::from_parity` and `UiP2P3CapabilityView::legacy_p2_platform`):

| Legacy `UiP2PlatformCapabilities` field | Derived from canonical parity flags |
| :--- | :--- |
| `media_library` | `library_scan && library_resume` |
| `history_playlists_favorites_search` | `history && playlists && favorites && search` |
| `themes_locale` | `themes && locale` |
| `background_audio_mini_player` | `background_audio && mini_player` |
| `media_session` | `media_session` |
| `keyboard_pointer_shortcuts` | `shortcuts` |

All legacy aliases default `false`; old `p2Capabilities` payloads without canonical parity
features are mapped back to canonical features via `from_legacy_p2_platform` (every member of a
conjunction is declared when its legacy boolean was true, none when false), so
`from_legacy_p2_platform(p).legacy_p2_platform() == p` for every legacy payload. Canonical
`parityCapabilities.features` always takes precedence when both are present. Existing
`UiP2CapabilityView` behavior is preserved: `UiP2P3CapabilityView::p2_view()` combines the core
snapshot with these derived legacy aliases and keeps T2-derived subtitle bits unchanged.

### 3.2 P2/P3 parity groups mapped to the 35 flags

`UiMobileFeatureGroup` (18 groups in `docs/PARITY.md`, with `UiParityTier` P2/P3 grouping)
maps every non-exempt group to the subset of the 35 canonical flags required for that group;
`supports_group` requires every mapped flag to be declared. All flags default off.

| Tier | `UiMobileFeatureGroup` | Required canonical parity flags |
| :--- | :--- | :--- |
| P2 | `subtitle_discovery_and_styling` | `subtitle_discovery`, `subtitle_basic_styling` |
| P2 | `media_library` | `library_scan`, `library_resume` |
| P2 | `history_playlists_favorites_search` | `history`, `playlists`, `favorites`, `search` |
| P2 | `themes_locale` | `themes`, `locale` |
| P2 | `background_audio_mini_player` | `background_audio`, `mini_player` |
| P2 | `media_session` | `media_session` |
| P2 | `keyboard_pointer_shortcuts` | `shortcuts` |
| P3 | `advanced_subtitle_tools` | `advanced_subtitle_tools` |
| P3 | `audio_engine` | `audio_equalizer`, `audio_crossfade`, `audio_gapless`, `audio_replay_gain`, `audio_channel_mix` |
| P3 | `video_transforms` | `video_transform`, `video_crop`, `video_rotate`, `video_deinterlace` |
| P3 | `hdr_tone_mapping_color` | `hdr`, `tone_mapping`, `color_management` |
| P3 | `glsl_shaders_mpv_filters` | exemption (no parity flags; always unsupported) |
| P3 | `seek_thumbnails` | `seek_thumbnails` |
| P3 | `danmaku` | `danmaku` |
| P3 | `ytdlp_stream_resolution` | exemption (no parity flags; always unsupported) |
| P3 | `ffmpeg_cli_dependent_features` | exemption (no parity flags; always unsupported) |
| P3 | `playback_profiles_chapter_skip_bookmarks` | `playback_profiles`, `smart_chapter_skip`, `bookmarks` |
| P3 | `sleep_timer_watch_stats_continue_watching` | `sleep_timer`, `watch_stats`, `continue_watching` |

Every one of the 35 canonical parity flags maps to at least one parity group; there is no
independent mobile capability flag set.

## 4. Fixed owner-approved exemptions (separate deny flags)

`UiExemptFeature` is the complete and only exemption list (owner-approved 2026-12-18,
`docs/PARITY.md` "Mobile exemptions"). No new exemptions are introduced. These three are
separate mobile-core-owned deny flags, never part of the 35 parity features and never
declarable supported.

| `UiExemptFeature` id | Parity group | Fixed `reason()` (English) | `reason_key()` |
| :--- | :--- | :--- | :--- |
| `glsl_shaders_mpv_filters` | `glsl_shaders_mpv_filters` | mpv/GLSL filter graph not available on mobile backends (debanding, motion interpolation, libmpv filter graphs) | `mobile.exempt.glsl_shaders_mpv_filters` |
| `ytdlp_stream_resolution` | `ytdlp_stream_resolution` | external yt-dlp CLI unavailable in the mobile sandbox; direct HTTP/HTTPS/HLS must still work without yt-dlp | `mobile.exempt.ytdlp_stream_resolution` |
| `ffmpeg_cli_dependent_features` | `ffmpeg_cli_dependent_features` | external ffmpeg CLI unavailable in the mobile sandbox (clip/GIF/WebP export, contact sheets, subtitle burn-in, embedded transcript extraction) | `mobile.exempt.ffmpeg_cli_dependent_features` |

Exemption guarantees are structural:

- `UiExemptFeature::is_supported()` always returns `false`; the identifiers are absent from
  `UiParityFeature::ALL` and rejected by `UiParityFeature::from_str`.
- `UiP2P3CapabilityView::exemption_supported(feature)` and the three explicit predicates
  (`glsl_shaders_supported()`, `ytdlp_stream_resolution_supported()`,
  `ffmpeg_cli_dependent_features_supported()`) always return `false`.
- `supports_group(exemption.group())` is always `false`, even when all 35 parity flags and all
  39 core features are declared.
- Wire parsing ignores any `supported` value in `exemptions`; serialization always emits
  `"supported": false` and the fixed reason/reasonKey.

## 5. Explicit per-shell degradation results

`UiDegradeAction::{Disable, Hide, Explain}` and shell-scoped decisions make graceful
degradation explicit:

- `UiMobileShell::{AndroidKotlin, IosSwift, OhosArkTs}` (`android_kotlin`, `ios_swift`,
  `ohos_arkts`). `default_degrade_action()` is `disable` for Android/Kotlin, `hide` for
  iOS/Swift and `explain` for HarmonyOS/ArkTS. Shells may override the policy explicitly with
  `UiDegradePolicy` (`new(unsupported_group, exempt_feature)` or `uniform(action)`); all three
  actions are non-supporting and shells must never crash or silently fail.
- `UiP2P3CapabilityView::degradation(shell, group)` returns a `UiDegradeDecision { shell,
  group, outcome }` using the shell default policy. `degradation_with_policy(shell, policy,
  group)`, `degradations(shell)` and `degradations_with_policy(shell, policy)` cover all
  groups in parity order.
- `UiDegradeOutcome::Supported` has no action/reason. `Degraded { action, reason, reason_key,
  exemption }` always carries a non-supporting action plus an English reason and stable locale
  key; unsupported non-exempt groups use `UNSUPPORTED_CAPABILITY_REASON` with key
  `mobile.capability.unsupported`, while exempt groups carry the owner-approved exemption
  reason/key and `exemption: Some(feature)`. Shells map `reason_key` to localized strings in
  their own UI catalogs.

## 6. FFI wire contract and JSON schema

Machine-readable schema: `crates/lumina-mobile-core/docs/mobile-p2p3-ffi-schema.json`
(JSON Schema draft 2020-12, root `$defs` for the capability payload, `UiParityCapabilities` /
`UiParityFeature` (35 flags), legacy `UiP2PlatformCapabilities`, all model types, fixed
exemptions and degradation decisions).

Typed Rust helpers: `crates/lumina-mobile-core/src/ffi_contract.rs`
(`UiMobileCapabilitiesWire`, `UiWireNaming`, `PARITY_FEATURE_WIRE_KEYS`,
`P2_PLATFORM_WIRE_KEYS`, `EXEMPTION_WIRE_KEYS`, `decode_capability_payload`,
`encode_degrade_decisions`, `MobileWireError`) and `UiMobileShell::wire_naming()`.

### 6.1 Capability payload shape

The additive contract is a response fragment embedded in existing bridge
`capabilities`/`init`/`health` responses; all existing platform fields stay untouched. The
canonical P2/P3 payload mirrors Compass's `ParityCapabilities` shape
(`{"features": [...]}`) under `parityCapabilities`:

```json
{
  "uiCapabilities": {
    "features": ["external_subtitles", "subtitle_style"],
    "unknown_features": ["future_t2_feature"],
    "hwdec_modes": ["auto-safe", "off"],
    "volume_min": 0.0,
    "volume_max": 150.0,
    "speed_min": 0.25,
    "speed_max": 4.0,
    "revision": 0
  },
  "parityCapabilities": {
    "features": ["subtitle_discovery", "danmaku", "future_parity_feature"]
  },
  "p2Capabilities": {
    "media_library": false,
    "history_playlists_favorites_search": false,
    "themes_locale": false,
    "background_audio_mini_player": false,
    "media_session": false,
    "keyboard_pointer_shortcuts": false
  },
  "exemptions": {
    "glsl_shaders_mpv_filters": {
      "supported": false,
      "reason": "owner-approved mobile exemption: ...",
      "reason_key": "mobile.exempt.glsl_shaders_mpv_filters"
    },
    "ytdlp_stream_resolution": { "supported": false, "reason": "...", "reason_key": "..." },
    "ffmpeg_cli_dependent_features": { "supported": false, "reason": "...", "reason_key": "..." }
  }
}
```

`parityCapabilities.features` is the single canonical 35-flag list. `p2Capabilities` is emitted
as derived legacy aliases using the mapping in section 3.1 and is accepted as fallback input
only when `parityCapabilities` is absent. Canonical schema keys are snake_case; root object
names are fixed as `uiCapabilities`, `parityCapabilities`, `p2Capabilities` and `exemptions`
to match existing bridge docs.

`uiCapabilities.hwdec_modes` carries hardware-decoding mode identifiers. The known canonical
ids in menu order are `auto-safe`, `vaapi`, `nvdec`, `vulkan`, `videotoolbox`, `d3d11va` and
`off` (`d3d11va` immediately before `off`, matching Compass `HwDecMode::ALL`). Input parsing
also accepts the core aliases (`d3d11va-copy`, `d3d11`, `d3d11_va`, `d3d11va_copy`,
case-insensitive and with underscores normalized to hyphens, plus the pre-existing six-mode
aliases) and safely ignores unknown/future mode strings, matching the empty-list
unspecified/all-modes compatibility rule. Emitted payloads use canonical ids only.

### 6.2 Naming per bridge and existing `uiCapabilities` compatibility

- **Existing `uiCapabilities` snapshot object**: emitted with fixed snake_case inner keys for
  every bridge (`features`, `unknown_features`, `hwdec_modes`, `volume_min`, `volume_max`,
  `speed_min`, `speed_max`, `revision`). This matches the actual existing Android
  `UiCapabilitiesJson` (`crates/lumina-backend-android/src/bridge.rs`), HarmonyOS
  `UiCapabilityProjection` (`crates/lumina-backend-ohos/src/avplayer.rs`) and ArkTS `.d.ts`
  payloads/tests, which use snake_case inner keys and a separate `unknown_features` array.
- **Android Kotlin/JNI** (`android_jni_kotlin`): new additive objects (`p2Capabilities`,
  `exemptions`, degradation decisions) use camelCase nested compound keys (`mediaLibrary`,
  `reasonKey`, `glslShadersMpvFilters`); `uiCapabilities` stays snake_case.
- **HarmonyOS ArkTS/NAPI** (`ohos_napi_arkts`): new additive objects use camelCase nested
  compound keys; `uiCapabilities` stays snake_case to match the existing ArkTS `.d.ts` and
  pinned OHOS backend tests.
- **iOS Swift/C ABI** (`ios_c_abi_swift`): all nested keys use canonical snake_case
  (`media_library`, `reason_key`), while accepting camelCase aliases on input like its
  existing `InitOptions`.

`UiWireNaming::{SnakeCase, CamelCase}` converts nested compound keys for the new additive
objects (`p2Capabilities`, `exemptions`, degradation decisions); it never changes the existing
`uiCapabilities` snapshot keys. Feature identifiers inside `features`/`parityCapabilities`
arrays are always snake_case regardless of naming.

**Shell migration requirement**: bridges adopting `UiMobileCapabilitiesWire` must preserve
their existing `uiCapabilities` snake_case inner keys (including the separate
`unknown_features` array and `hwdec_modes`) and must not switch that snapshot object to
camelCase. Parsers accept both snake_case and camelCase aliases on input for every field
regardless of the emitting bridge, plus legacy `hwdec: {modes: [...]}` objects,
`hwdecModes`/`hwdec_modes` arrays, `unknown_features`/`unknownFeatures` arrays, root-level
legacy snapshot fields when `uiCapabilities` is absent, and a tolerant direct top-level
`parityFeatures` array alias.

### 6.3 Legacy payload fallback rules

1. `{}` or absent `uiCapabilities` parses to `UiCapabilitySnapshot::default()` (no features,
   empty hwdec modes, volume `0..=150`, speed `0.25..=4.0`, revision `0`), no parity features
   (all P2/P3 flags off/false), and `UiP2P3CapabilityView::default()`.
2. Absent `parityCapabilities` and absent legacy `p2Capabilities` yields an empty 35-flag
   list; absent `p3`-style/group flags are not part of the contract.
3. Legacy `p2Capabilities` present without `parityCapabilities` maps the six booleans back to
   canonical parity features as in section 3.1; re-emitted derived legacy aliases match the
   original six booleans and previously unsupported features stay off.
4. When both `parityCapabilities` and `p2Capabilities` are present, canonical
   `parityCapabilities.features` wins; `p2Capabilities` is ignored as input and re-emitted as
   the derived alias on output.
5. Unknown T2 feature strings in `uiCapabilities.features` and legacy
   `uiCapabilities.unknown_features` are merged and preserved in
   `UiCapabilitySnapshot::unknown_features`; unknown parity feature strings in
   `parityCapabilities.features` are preserved in `UiParityCapabilities::unknown_features`
   (`declares_feature` returns true for them). Emitted `uiCapabilities` keeps known T2
   features in `features` and preserved unknown strings in `unknown_features` to match the
   existing Android/OHOS wire shape. Hwdec mode aliases are canonicalized to the known ids
   (`auto-safe`, `vaapi`, `nvdec`, `vulkan`, `videotoolbox`, `d3d11va`, `off`); unknown hwdec
   mode strings are ignored and unknown object keys are ignored for forward compatibility.
6. Missing or null known scalar fields fall back to their documented defaults; non-finite or
   out-of-range numeric bounds are clamped/defaulted by `from_parts`/`sanitized()`.
7. `exemptions` is optional; absent or malformed-claim content never enables an exemption.
   Any attempted `supported: true` is ignored/coerced to `false`, and serialization always
   emits `supported: false`.
8. Wrong JSON types for known fields or invalid JSON syntax return a `MobileWireError` result
   that the bridge reports through its existing error channel; the shell never panics or
   silently claims support.

### 6.4 Degradation decision wire shape

`encode_degrade_decisions(&decisions, naming)` emits an array of
`UiDegradeDecision` objects:

```json
[
  {
    "shell": "android_kotlin",
    "group": "media_library",
    "supported": false,
    "action": "disable",
    "reason": "capability is not declared supported ...",
    "reasonKey": "mobile.capability.unsupported",
    "exemption": null
  },
  {
    "shell": "android_kotlin",
    "group": "glsl_shaders_mpv_filters",
    "supported": false,
    "action": "disable",
    "reason": "owner-approved mobile exemption: ...",
    "reasonKey": "mobile.exempt.glsl_shaders_mpv_filters",
    "exemption": "glsl_shaders_mpv_filters"
  }
]
```

`reason_key` uses snake_case on iOS and `reasonKey` on Kotlin/ArkTS; `supported: true`
entries have `action`, `reason`, `reason_key` and `exemption` set to `null`.

## 7. Migration notes and unverified items

- Skiff/Sextant/Lantern implement against one model: the mirrored 35 `parityCapabilities`
  feature list. Keep existing response keys, add `parityCapabilities` (and `exemptions`)
  additively, and emit/consume `p2Capabilities` only as the legacy derived alias. Use
  `UiMobileCapabilitiesWire` / `decode_capability_payload` as the reference parser/encoder.
- The emitted payload shape intentionally stays compatible with the old `p2Capabilities`
  object and old responses that omit all new fields.
- Unverified on this Linux host: Kotlin/JNI, Swift/C ABI and ArkTS/NAPI runtime parsing,
  Android MediaStore/SAF, iOS document picker/AVFoundation, HarmonyOS file picker/AVPlayer
  behavior and real device/model persistence. Host unit tests verify only the pure Rust
  contract, JSON wire helpers, schema document and legacy fallback behavior.

## 8. Shared-layer alignment and open questions

- Compass PR #116 (merge `754539d`) landed shared `ParityCapabilities` / `ParityFeature` (35
  flags) in `crates/lumina-core/src/parity_capabilities.rs`. Per the Helm/Compass alignment
  decision, this crate mirrors those exact 35 snake_case identifiers locally (std-only, no
  `lumina-core` dependency) as the single canonical mobile P2/P3 model; it does not fork
  `ParityCapabilities` or `PlaybackCapabilities` and defines no independent mobile
  parity-flag set. `UiParityFeature::ALL` / `as_str` / `FromStr` tests are locked to the
  Compass list; future shared list changes should update the mirror and tests together.
- Default difference: shared `ParityCapabilities::default()` is `desktop_full()` (all 35 flags
  on), whereas mobile `UiParityCapabilities::default()` and every wire default are empty/all
  off/false. Bridges must not treat an absent mobile field as the desktop-full default.
- Exemptions are mobile-only owner-approved carve-outs and have no shared `ParityFeature`
  flags; they are separate mobile-core deny flags in this crate and must not be added to the
  shared 35 without owner approval.
- Compass PR #116 also made existing shared serde domain DTOs (`LibraryItem`, `ResumeEntry`,
  `ScannedMediaItem`, `HistoryEntry`, `PlaylistRecord`, `FavoriteEntry`, `Bookmark`,
  `PlaybackProfile`, `DanmakuConfig`, `PlaybackStatsSummary`, `GlobalSearchHit` and helpers)
  serde-capable in `lumina-core`, while this crate keeps mobile-pure validated records with no
  `lumina-core` dependency. Naming overlap (`HistoryEntry`, `FavoriteEntry`, `Bookmark`,
  `PlaybackProfile`, `DanmakuConfig` etc.) should be resolved by Helm/Compass if mobile later
  wraps/projects shared serde DTOs through the bridges or an FFI adapter crate; no shared
  model was forked into this crate.
- No root manifest or `Cargo.lock` change is needed: `crates/lumina-mobile-core` is already a
  workspace member and no dependency was added.
