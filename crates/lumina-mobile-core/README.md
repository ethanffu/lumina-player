# lumina-mobile-core

Keel-owned mobile shared-core crate for **Lumina Player** (Item 100, W1 T1/T2).

## Ownership

- **Owner:** Keel (mobile shared core lead). The crate is created under
  `crates/lumina-mobile-core/**` per `docs/OWNERSHIP.md` and is a root
  workspace member wired in the root `Cargo.toml`.
- **Workspace manifest changes are Compass-owned.** Do not edit root
  `Cargo.toml`, `Cargo.lock` or existing shared crates from this branch; use
  the follow-up list below.

## Scope

- `src/media/frame.rs` — `PixelFormat`, `VideoFrame` and `FrameExchange`
  extracted from `crates/lumina-backend-mpv/src/frame.rs` with identical
  behavior/API plus `PixelFormat::bytes_per_pixel()` (used by
  `VideoFrame::is_consistent()` instead of a hard-coded 4). Original unit tests
  migrated.
- `src/media/thumbnail.rs` — `ThumbnailFrame`, the six public thumbnail
  constants and `thumbnail_bucket_width` / `thumbnail_bucket_secs` /
  `thumbnail_dimensions` with their pure unit tests extracted from
  `crates/lumina-backend-mpv/src/thumbnail.rs`. The libmpv-backed
  `ThumbnailService` and its private cache stay in `lumina-backend-mpv`.
- `src/media/probe.rs` — `VideoProbeMetadata`, `VideoProbeRequest`,
  `VideoProbeResult` DTOs extracted from
  `crates/lumina-backend-mpv/src/video_probe.rs`. `VideoProbeResult::success`
  and `failure` are public so the mpv worker can keep calling them unchanged
  after re-export. `VideoProbeWorker` and ffmpeg/libmpv probing stay in
  `lumina-backend-mpv`.
- `src/host.rs`, `src/session.rs` — std-only host/session contract for T4:
  host-polled FIFO ops/events, monotonic wrapping-safe sequence numbers
  (zero reserved, pending-collision skipping), media generation isolation,
  pending sequence completion semantics, stale/malformed/duplicate/unknown
  host-event rejection (`HostEventStatus`), idempotent `close`/`shutdown`,
  start-after-shutdown rejection, poison-lock recovery, and the stable
  `MobileError` code/Display mapping surface with constructors. Rustdoc
  explains the T4 extension points; no `lumina-core`/`serde` dependency yet.
- `docs/playback-capabilities-spec.md` — Chinese T2 specification for
  `BackendFeature`, `PlaybackCapabilities`, `SpeedRange`, backend capability
  defaults, controller/snapshot/config normalization, unsupported-command
  behavior and `CapabilitiesChanged`, ready for Helm to forward to Compass.
- `docs/mobile-adaptation-t3-spec.md` — Chinese T3 specification for
  `lumina-core`: `AppPaths` explicit path injection, `PlatformCapabilities`
  external `ffmpeg`/`yt-dlp` gating, Android `fontdb` font-directory fallback,
  exact Compass file list and acceptance matrix, Beacon docs updates and an
  explicit unverified-platform list.
- `src/ui_capabilities.rs` — also includes additive P2 core-experience views
  (`UiP2SubtitleCapabilities`, `UiP2PlatformCapabilities`, `UiP2Group`,
  `UiP2CapabilityView`). Subtitle/audio-track helpers derive only from the
  existing T2 `UiFeature` bits; the six platform-only P2 groups use
  conservative default-off flags instead of fake playback-feature mappings.
  `UiHwDecMode` mirrors the seven shared `lumina-core` `HwDecMode` identifiers
  (including `D3d11va` / `d3d11va`) and their accepted aliases.
- `docs/mobile-p2-contract-note.md` — concise Chinese W3 P2 contract note
  mapping the seven parity-matrix core-experience groups to shared helpers,
  platform equivalents for Skiff/Sextant/Lantern, degradation rules and
  unverified Linux-host assumptions.
- `src/models/**` — English-documented pure-data mobile P2/P3 domain models
  (all `Default` + `validate()`): library entries/scan/resume
  (`models::library`), history/playlists/favorites/search (`models::history`),
  external subtitle discovery and basic styling sets
  (`models::subtitles`), playback profiles and smart chapter skip
  (`models::profiles`), bookmarks (`models::bookmarks`), watch stats/sleep
  timer/continue watching (`models::watch`) and danmaku config
  (`models::danmaku`). No I/O, runtime, GPUI, libmpv or `lumina-core` coupling.
- `src/p2p3_capabilities.rs` — additive P2/P3 capability reporting:
  `UiParityFeature` / `UiParityCapabilities` mirror Compass's 35 shared
  `ParityFeature` snake_case identifiers locally (std-only, no `lumina-core`
  dependency) as the single canonical mobile P2/P3 model, defaulting all flags
  off/false and preserving unknown/future strings on parse. The six legacy
  `UiP2PlatformCapabilities` booleans remain derived additive aliases with the
  exact conjunction mapping documented in the contract. `UiMobileFeatureGroup`
  maps all 18 P2/P3 parity groups to the canonical flags (with P2/P3 tiers);
  `UiP2P3CapabilityView` combines the existing core snapshot with the canonical
  parity model without changing existing P2 behavior. `UiExemptFeature` fixes
  exactly the three owner-approved exemptions (GLSL/mpv-only filters, yt-dlp,
  ffmpeg CLI-dependent features) as separate deny flags, never part of the 35
  and never declarable supported, with reasons; `UiMobileShell`,
  `UiDegradeAction`, `UiDegradePolicy` and `UiDegradeDecision` report explicit
  per-shell `disable`/`hide`/`explain` degradation.
- `src/ffi_contract.rs`, `src/wire_json.rs` — serde-free typed FFI wire DTOs and
  helpers (`UiMobileCapabilitiesWire`, `UiWireNaming`, `encode_degrade_decisions`,
  canonical 35-feature/legacy-P2/exemption key tables) with a crate-private
  minimal JSON reader/writer for legacy-payload fallback and round-trip tests.
- `docs/mobile-p2p3-ffi-contract.md` and `docs/mobile-p2p3-ffi-schema.json` —
  English FFI contract and JSON Schema draft 2020-12 definitions for the
  Kotlin/Swift/ArkTS shell boundary covering the new models, additive
  capability fields, fixed exemptions, degradation decisions, per-bridge
  camelCase/snake_case expectations and legacy fallback rules.

The only external dependency is `parking_lot = "0.12"` (matches the workspace
pin) for `FrameExchange`. There are no GPUI, libmpv, `lumina-core` or serde
dependencies.

## Compass follow-up list after this crate merges

Compass owns the workspace manifests and existing shared crates. Exact changes
needed to wire the extraction while keeping `lumina-ui` unchanged:

1. **Root `Cargo.toml` and `Cargo.lock`**
   - Add `"crates/lumina-mobile-core"` to `[workspace] members`.
   - Add `lumina-mobile-core = { path = "crates/lumina-mobile-core" }` to
     `[workspace.dependencies]`.
   - Regenerate/lock `Cargo.lock` (new crate has only `parking_lot`, already in
     the lockfile transitively; no new external version expected).
2. **`crates/lumina-backend-mpv/Cargo.toml`**
   - Add `lumina-mobile-core.workspace = true` under `[dependencies]`.
3. **`crates/lumina-backend-mpv/src/frame.rs`**
   - Remove the migrated `PixelFormat`, `VideoFrame`, `FrameExchange` definitions
     and their unit tests; replace with
     `pub use lumina_mobile_core::media::frame::{FrameExchange, PixelFormat, VideoFrame};`.
   - Existing internal `crate::frame::...` paths keep resolving.
4. **`crates/lumina-backend-mpv/src/thumbnail.rs`**
   - Remove the migrated public constants, `ThumbnailFrame`,
     `thumbnail_bucket_width`, `thumbnail_bucket_secs`,
     `thumbnail_dimensions` and their two pure unit tests; replace with
     `pub use lumina_mobile_core::media::thumbnail::{THUMBNAIL_CACHE_CAPACITY, THUMBNAIL_DEFAULT_HEIGHT, THUMBNAIL_MAX_HEIGHT, THUMBNAIL_MAX_WIDTH, THUMBNAIL_MIN_HEIGHT, ThumbnailFrame, thumbnail_bucket_secs, thumbnail_bucket_width, thumbnail_dimensions};`.
   - Keep `ThumbnailService`, its private cache/worker, `RENDER_TIMEOUT`,
     `LOAD_TIMEOUT` and the mpv-dependent service/cache tests.
5. **`crates/lumina-backend-mpv/src/video_probe.rs`**
   - Remove the migrated `VideoProbeMetadata`, `VideoProbeRequest`,
     `VideoProbeResult` DTO definitions; replace with
     `pub use lumina_mobile_core::media::probe::{VideoProbeMetadata, VideoProbeRequest, VideoProbeResult};`.
   - Keep `VideoProbeWorker`, ffmpeg/libmpv probe helpers and their tests;
     existing `VideoProbeResult::success`/`failure` calls resolve to the public
     constructors on the re-exported type.
6. **`crates/lumina-backend-mpv/src/lib.rs`** (optional)
   - Existing `pub use frame::...`, `pub use thumbnail::...` and
     `pub use video_probe::...` re-exports can stay unchanged so `lumina-ui`
     imports from `lumina_backend_mpv` need zero changes. Optionally add
     `pub use lumina_mobile_core;` later if direct access is desired.
7. **Validation after Compass wiring**
   - `cargo test -p lumina-mobile-core --locked`
   - `cargo test -p lumina-backend-mpv --locked`
   - `cargo check --workspace --locked` (or `--all-targets`)
   - `cargo test --workspace --locked`
   - `cargo fmt --all -- --check` and
     `cargo clippy --workspace --all-targets -- -D warnings`

Beacon follow-up (not edited here): update `docs/ARCHITECTURE.md` and
`docs/OWNERSHIP.md` frame/thumbnail/probe contract locations after Compass
switches the re-exports, and optionally add `lumina-mobile-core` to the OHOS
compile-check crate list in `.github/workflows/ohos.yml`.

### Compass note for the T2 capability spec

`docs/playback-capabilities-spec.md` lists the exact Compass file paths and
implementable code snippets for the capability negotiation contract. One
required file beyond the summary list is
`crates/lumina-core/src/state/player_state.rs`: adding
`PlaybackEvent::CapabilitiesChanged` requires an arm in its exhaustive
`PlaybackEvent` match (controller intercepts the event before forwarding it, so
the arm is a no-op).
