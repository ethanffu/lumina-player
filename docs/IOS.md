# iOS/iPadOS platform plan

Status: **P2 W-A3** (remaining iOS/iPadOS P2 closure) built on top of merged
P2 W-A2 (PR #154), P2 W-A1 (PR #133), the P1 basic playback loop (W2, PR #101)
and P0 skeleton: background audio via `AVAudioSession` `.playback`
configuration/activation + interruption/route/reset handling and the
Info.plist `audio` background mode; persistent compact `MiniPlayerBar` with
expand/restore/controls; `AVPictureInPictureController` PiP over the active
`AVPlayerLayer` with device/video capability gating; and system media-session
integration via `MPNowPlayingInfoCenter` (title/artist/album/duration/artwork/
position/state) and `MPRemoteCommandCenter` (play/pause/toggle/next/previous/
seek/skip mapped to the Rust bridge/core commands). A2 remains intact: media
library folder scope/scan, adaptive grid/list, filters/sort/search and resume;
history, saved playlists, favorites, built-in smart playlists and global search
backed by the shared `lumina-core` SQLite controller/storage; plus W-A1
external sidecar subtitle discovery/parsing/styled overlay, in-app
themes/locale, hardware keyboard/pointer shortcuts and honest mobile-core
capability projection. iOS and iPadOS share **one** Swift/SwiftUI codebase and
**one** universal Xcode app target (`TARGETED_DEVICE_FAMILY = "1,2"`); macOS
remains Rust GPUI under Tiller and is out of scope. This document is
Sextant-owned and lives beside `docs/OWNERSHIP.md`; shared docs/CI changes go
through Helm -> Beacon.

Verification ceiling: the current work host is Linux x86_64 with **no**
`swift`, `swiftc`, `xcodebuild`, `clang` or Apple SDKs. Verified locally on
this host: `cargo fmt --all -- --check`, `cargo clippy -p lumina-backend-ios -p
lumina-ios-bridge --all-targets --locked -- -D warnings`, `cargo test -p
lumina-backend-ios -p lumina-ios-bridge --locked`, workspace `cargo clippy
--workspace --all-targets -- -D warnings` and `cargo test --workspace
--locked`, `bash -n` for packaging/Xcode scripts, plist/JSON/XML/xcstrings
parsing, pbxproj structural checks and `git diff --check`. The shared macOS
`ios-simulator` CI job compiles and links the Xcode app target with the Rust
static library and runs the `LuminaCoreKit` SwiftPM XCTest suite (expanded
with P2 content and P2 W-A3 system-integration policy/metadata tests; see the
current PR checks for the latest run). **UNVERIFIED**:
simulator/device runtime behavior (AVFoundation playback/track selection/AB
loop/fullscreen/PiP and background continuation, AVAudioSession interruption/
route/media-reset behavior, `MiniPlayerBar` rendering/expansion, external
subtitle overlay rendering on device, hardware keyboard shortcuts,
theme/locale rendering and persistence, media library grid rendering,
document-picker folder security-scope retention across launches, SQLite
persistence across real app launches, M3U file-exporter coordination,
background metadata probing, Now Playing/lock-screen/Control Center metadata
and remote-command delivery), Rust iOS device cross-compile, xcframework
assembly, signing/TestFlight/App Store, and macOS runner Xcode/SDK version
specifics.

## Owner-approved decisions and ownership boundaries

- Route A: pure-Rust contract crate + C ABI/JSON static library + SwiftUI host,
  mirroring the OHOS `lumina-backend-ohos`/`lumina-ohos-bridge` precedent.
- Minimum deployment target iOS/iPadOS **18.0**; bundle id
  **`io.github.ethanffu.luminaplayer`**.
- Sextant-owned paths: `ios/**`, `crates/lumina-backend-ios/**`,
  `crates/lumina-ios-bridge/**`, `packaging/ios/**`, `docs/IOS.md`,
  `.github/workflows/release-ios.yml` (not modified in W2). `assets/ios/**` is
  planned Sextant-owned but not created; future icon source is Compass-owned
  `assets/icons/lumina-player.svg`.
- Shared-layer status already landed on `main`: Compass PR #86 added root
  workspace membership for both iOS crates (workspace inheritance);
  Keel/Compass added generic `PlaybackCapabilities`/`BackendFeature`/
  `PlaybackBackend::capabilities()` in `lumina-core`; Compass T3 added
  `AppPaths`/`init_app_paths` in `lumina-core::config`; Beacon PR #88 added the
  shared `ios-simulator` job to `.github/workflows/cross-platform.yml`; Keel
  PR #94 added the T4 FFI bridge alignment doc; Keel W0 added the mobile
  P2/P3 contract; Prism W0 added the shared i18n catalog and theme tokens;
  Chord W0 added the engine capability contract; Compass item 35 (merge
  `f8c69ac`) added the `lumina-mobile-core` workspace dependency edges for iOS
  crates and `Cargo.lock` (this task consumes the real mobile-core types).
- Untouched by this task: root `Cargo.toml`/`Cargo.lock` (beyond the rebased
  item 35 dependency edge), shared crates (`lumina-core`,
  `lumina-mobile-core`, `lumina-ui`, `lumina-platform`, `lumina-backend-mpv`,
  `lumina-app`), OHOS/Android/macOS/Windows paths, shared CI workflows, other
  shared docs, `assets/**`, secrets.

## Architecture

### SwiftUI P1 app (`ios/LuminaPlayer/**`, `ios/LuminaCoreKit/**`)

- `ios/LuminaCoreKit` (local SwiftPM package, Swift tools 6.0, targets in Swift
  5 language mode, iOS 18, pure Swift) holds `BridgeClient`, Codable DTOs and
  capability gating. P1 added the generic `PlaybackCapabilities` DTO and
  gating helpers. P2 adds `UiCapabilitySnapshot`, `ParityFeatureId` (35 ids),
  `ParityCapabilities`, `P2PlatformCapabilities`, exemption DTOs,
  `SubtitleStyle`/`ExternalSubtitleCandidate`/`SubtitleOverlaySnapshot`,
  `AppearanceSnapshot`, theme token values copied from
  `crates/lumina-ui/assets/theme_tokens.tsv` (`lumina-ui.theme-tokens.v1`),
  the localized catalog derived from
  `crates/lumina-ui/assets/i18n_catalog.tsv`
  (`lumina-ui.i18n-catalog.v1`, 411 keys: 323 exact Prism copies plus 88
  additive iOS-only keys genuinely absent from Prism with English fallback;
  includes P2 content screens,
  history/playlist/favorite/search/smart-playlist chrome, the Prism `Osd*`
  keys for localized bridge events, and the shared Prism #149 content keys
  such as `Delete`/`Remove`/`AddCurrent`), and the shared
  `ShortcutMapping` table. `BridgeCapabilities`
  decodes the additive `playbackCapabilities`, `uiCapabilities`,
  `parityCapabilities`, `p2Capabilities` and `exemptions` fields as optional so
  legacy bridge JSON still works; canonical parity/generic views take
  precedence over divergent legacy flags, and exemption `supported: true`
  claims are always coerced false. W-A1 actions
  (`discover_external_subtitles`, `select_external_subtitle`,
  `set_subtitle_style`, `set_appearance`) remain intact; W-A2 adds
  `P2ContentDTOs.swift` with `LibraryFolder`/`LibraryMediaItem`/`LibraryPage`,
  `HistoryEntry`, `SavedPlaylist`/`SavedPlaylistItem`, `FavoriteEntry`,
  `GlobalSearchResult`/`GlobalSearchCategory` helpers, `ResumeRules`
  (5 s start / 10 s end rule mirror), `DurationFormatter`, additive
  `BridgeSnapshot` fields (`library_folders`, `recent_in_progress`,
  `is_favorite`, `has_video`, `artist`, `album`), additive `BridgeEventsResponse` payload fields
  (`library_page`, `library_folders`, `history`, `saved_playlists`,
  `saved_playlist_items`, `favorites`, `search`, `metadata_outcome`,
  `exported_items`) and `BridgeEvent` `i18n_key`/`i18n_args` plus all P2
  content `BridgeAction` codecs. XCTest fixtures cover JSON/gating/legacy
  fallback, divergent capability preference, subtitle/style snapshots,
  theme/locale lookup + English fallback, shortcut mapping, the new P2
  content DTO/action/resume/capability/localization coverage, and W-A3 pure
  `SystemIntegration` policies (`AVAudioSession` interruption/route/activation
  decisions, `NowPlayingModel` normalization, remote-command-to-`BridgeAction`
  mapping, `MiniPlayerPolicy`, `PictureInPicturePolicy`) plus legacy/parity
  capability projection; the shared `ios-simulator` CI runs the SwiftPM XCTest
  suite, while device/simulator UI runtime remains UNVERIFIED.
- `Bridge/LuminaBridgeClient.swift`: `CABridgeClient` (typealias
  `LuminaBridgeClient`) replaces the P0 placeholder. It calls the 10
  `lumina_ios_*` C symbols through the bridging header, initializes with four
  app-sandbox directories (`Application Support/LuminaPlayer/Config`,
  `Application Support/LuminaPlayer/Data`, `Caches/LuminaPlayer`,
  `tmp/LuminaPlayer`), decodes JSON envelopes, frees every returned string via
  `lumina_ios_free_string`, and reports bridge errors. All calls happen on the
  main thread; Rust serializes entry points with one process-wide mutex.
- `AppModel.swift` (`@Observable`) owns the bridge client, capability matrix,
  snapshot, persisted settings (`UserDefaults`: default volume/speed, autoplay,
  queue mode, theme mode, accent palette, in-app locale, subtitle style,
  overlay visibility, library grid/list mode, and persisted security-scoped
  library folder bookmarks), security-scoped URL access for document picker
  files/folders (balanced start/stop on deinit), a 0.2 s main-run-loop timer,
  and user actions. P2 W-A1 adds theme/locale updates (synced to bridge
  `set_appearance`/config.toml), subtitle discovery/selection/disable with
  scoped search folder paths passed as `extra_search_paths`, style updates
  (bridge `set_subtitle_style`/config.toml), shortcut routing, sheet flags for
  Esc dismissal, and candidate/cue state refresh from the additive snapshot.
  W-A2 adds library state/actions (folder selection with security-scoped
  bookmarks persisted and restored on bootstrap, add/remove folder, scan/rescan
  with status, filtered/sorted/paged queries, smart playlists, bounded
  AVFoundation background metadata probe with stale-row rejection), history
  list/delete/clear, saved playlist CRUD/save-queue/add-current/play/enqueue and
  M3U import/export (core formats into an app-sandbox temp path, SwiftUI
  `.fileExporter` owns destination coordination), favorites toggle/remove/play
  all, global search with category ordering, queue sort/reverse/deduplicate,
  and localized OSD handling via `i18n_key`/`i18n_args`. Remaining
  user-visible errors/notices/statuses are localized through
  `model.t`/`model.tf`; unknown keys degrade to key ids and legacy events
  without `i18n_key` keep their text. Root `ContentView` renders
  `noticeText` in a localized `P2NoticeBanner`; conflict/not-found playlist
  OSDs (`PlaylistAlreadyExists`, `InvalidPlaylistName`,
  `PlaylistNameUnavailable`, `PlaylistRenameFailed`, `PlaylistItemNotFound`,
  `PlaylistNotFound`) are classified as `error` and surface through the
  error banner too. Library hearts use the per-item Rust `favorite` flag,
  while `FavoriteMembership` retains unfiltered favorites for toggle labels;
  the Favorites screen filters locally so search never corrupts membership.
  Global search row details localize Video/Audio and saved-playlist
  `ItemCountOne`/`ItemCountMany` from structured DTO fields, sort menus show
  localized field + direction, and AVFoundation probe values are sanitized to
  finite positive numbers (skipping the action only when all fields are nil).
- W-A3 native system integration (all runtime behavior **UNVERIFIED** on
  simulator/device):
  - `Player/AudioSessionController.swift` configures `AVAudioSession` with the
    `.playback` category and activates it for playback; observes
    `AVAudioSession.interruptionNotification` (pause when playing on `.began`;
    resume on `.ended` only with `.shouldResume` after a playing interruption),
    `routeChangeNotification` (pause on `.oldDeviceUnavailable`) and
    `mediaServicesWereResetNotification` (reconfigure and stop through the
    bridge); all actions dispatch `BridgeAction` play/pause/stop so Rust
    controller state stays authoritative. Local/direct URL loading is
    unchanged and session errors are non-fatal.
  - `Player/MediaSessionController.swift` publishes
    `MPNowPlayingInfoCenter` metadata/state/elapsed time/rate (title, optional
    artist/album from Rust metadata, duration, optional embedded artwork and
    playing/paused/loading/stopped state) and registers
    `MPRemoteCommandCenter` play/pause/toggle/next/previous/change-position/
    skip-forward/skip-backward handlers; events map to core/bridge actions
    (`play`, `pause`, `toggle_pause`, `next_track`, `previous_track`,
    `seek_absolute`, `seek_relative`) via `AppModel.handleRemoteCommand`.
    Commands disable and now-playing metadata clears when no active media or
    the canonical `media_session` capability is absent.
  - `Player/PictureInPictureController.swift` attaches
    `AVPictureInPictureController(playerLayer:)` to the active
    `AVPlayerLayer` (reported by `PlayerSurfaceView`), forwards delegate
    start/stop/failure callbacks and restores the in-app player via
    `restoreUserInterfaceForPictureInPictureStopWithCompletionHandler`.
    `PictureInPicturePolicy` hides the control when the capability is absent,
    `AVPictureInPictureController.isPictureInPictureSupported()` is false, or
    the loaded item has no video. Playback continues on the same `AVPlayer`.
  - `MiniPlayerView.swift` renders the persistent `MiniPlayerBar` in
    `ContentView` (safe-area bottom inset) with title/artist·album, progress,
    play/pause, next, stop and expand chevron plus a compact expanded
    player sheet; state comes from the Rust snapshot and all controls dispatch
    the same bridge actions. PiP restore/tap expand calls
    `AppModel.expandMiniPlayer()`/`select(.player)`.
  - Non-UI wrapper `AppModel` wiring syncs `AudioSessionPolicy`,
    `NowPlayingModel`, `media_session`/`mini_player`/`background_audio`
    capability checks and cleanup/deinit teardown; `AVPlayerHost` reads
    embedded title/artist/album/artwork via AVFoundation common metadata for
    `prepared` events and artwork-only app state (never bridge JSON).
- `Player/AVPlayerHost.swift`: owns `AVPlayer`/`AVPlayerItem`, executes queued
  `IosOp`s (`load` local path/direct URL, `play`/`pause`/`stop`/`release`,
  absolute zero-tolerance `seek`, volume 0–100% -> 0.0–1.0, mute, speed/rate,
  viewport no-op, A-B loop, track selection, degraded warning/no-op for
  future C4 ops) and reports host events (`prepared`, `state`, `position`,
  `buffering`, `completed`, `error`, `warning`, `tracks`,
  `screenshot_failed`, `command_result`) back through `lumina_ios_on_host_event`.
  Item readiness/duration/dimensions/tracks are read from AVFoundation; audio/
  subtitle options come from `AVMediaSelectionGroup` (`.audible`/`.legible`)
  and selection uses `AVPlayerItem.select(_:in:)`; KVO/notification/timer
  observers are cleaned up on item swap/stop/deinit.
- `Player/PlayerSurfaceView.swift`: `UIView` backed by `AVPlayerLayer`
  (`videoGravity = .resizeAspect`) wrapped in `UIViewRepresentable`.
- SwiftUI P2 W-A2 content screens:
  - `MediaLibraryView.swift`: folder selection via `.fileImporter` folder scope
    (`.folder`, security-scoped URL validated and bookmarked), folder count
    chips with confirmed removal, search/filter (media kind, watched, tags) and
    all five sort orders, adaptive `LazyVGrid` (regular iPad) / compact grid
    and list modes with placeholder artwork tiles (no seek-thumbnail/artwork
    extraction claim), resume progress bars, favorite hearts, paginated "Load
    more" and tap-to-play/resume; capability-gated when `library_scan`/
    `library_resume` are absent.
  - `HistoryView.swift`: newest-first history list with progress/play count,
    search, resume/play, enqueue, delete and clear confirmation dialogs.
  - `PlaylistsView.swift`: built-in smart playlists (recently added, most
    played, unwatched videos, in progress) with expand/preview/play/enqueue,
    saved playlist create/rename/delete confirmation/save-queue with overwrite
    confirmation/append current/remove item/play track/enqueue, and M3U import
    (security-scoped file-importer URL passed to Rust) plus M3U export
    (core-formatted sandbox temp file wrapped in `M3UDocument` for
    `.fileExporter`).
  - `FavoritesView.swift`: favorite hearts list, search, play, enqueue,
    remove, Play All, empty/no-match states.
  - `GlobalSearchView.swift`: global search field with localized category
    sections (queue, library, favorites, history, saved playlists), result
    counts, tap to play/open playlist and enqueue actions.
  - `P2Components.swift`: shared error banner, placeholder artwork,
    favorite heart button and `M3UDocument`. Existing `LibraryView.swift` is
    now the Queue screen (navigation title "Queue"; file/URL import sheet and
    queue list preserved) and adds queue sort/reverse/deduplicate, M3U
    import/export and favorite heart access from the Player toolbar.
  - All new screens attach no hardcoded user-visible copy; Rust static tests
    cover their `model.t`/`model.tf` keys and catalog/xcstrings drift.
- SwiftUI P2 W-A1 UI additions (kept intact):
  - `Player/SubtitleOverlayView.swift` renders the active external cue over
    `PlayerSurfaceView`/`AVPlayerLayer` (and in `FullScreenPlayerView`) from
    `snapshot.subtitle_overlay.active_cue` + `snapshot.subtitle_style` (scale,
    bottom/middle/top margin, text color, outline shadow, background opacity,
    bold/italic). Embedded `.legible` tracks continue to render through
    `AVMediaSelectionGroup`; the custom style overlay applies only to external
    sidecar documents.
  - `SubtitlePickerView.swift` discovers sidecars for the loaded media, lists
    candidates (name/language/format/match score), selects/loads a candidate or
    external file, lets the user choose a security-scoped sidecar folder
    (`addSubtitleSearchFolder`), or disables the overlay; `SubtitleStyleControls.swift`
    exposes scale (50–250%), vertical margin/text color/outline/background
    opacity (0–85%)/bold in both Settings and a Player sheet.
  - `Theme.swift` maps Prism tokens to SwiftUI colors; `ContentView` applies
    `.tint(accent)`, `.preferredColorScheme(theme)` and `.environment(\.locale)`
    for immediate app-wide refresh; `SettingsView` adds Theme & Locale pickers
    (System/Dark/Light + six accents + English/简体中文), the localized shortcut
    list and an Unavailable/Exempt section with Prism exemption explanations.
  - `KeyboardShortcuts.swift` registers `UIKeyCommand`s through the shared
    `ShortcutMapping` table (Space/K play-pause, ←/→ ±10 s, Shift ←/→ ±30 s,
    ↑/↓ volume, M mute, F fullscreen, Esc exit/close, V subtitles, A audio,
    U overlay visibility, [ ] speed, Backspace reset, N/P items, ⌘1/2/3 screens,
    ⌘, settings) and exposes matching SwiftUI Commands menu entries. The
    responder is attached to the root and to each fullscreen/sheet
    presentation; while a `UITextInput` is first responder `keyCommands`
    returns no commands before registration so text input receives keys first.
    Esc dismisses fullscreen, subtitle picker, Player style sheet and Library
    URL sheet. Pointer hover feedback uses `.hoverEffect(.highlight)` only;
    touch behavior is unchanged.
  - Existing `LibraryView` file/URL sheet, queue list, Player transport/seek/
    volume/speed/track controls, A-B loop, full-screen cover and Settings
    diagnostics remain intact and gated by the capability matrix. All runtime
    UI/AVFoundation/keyboard/localization behavior is **UNVERIFIED** until run
    on simulator/device.

### Pure-Rust AVFoundation contract (`crates/lumina-backend-ios/**`)

`IosBackend` implements `lumina_core::PlaybackBackend` (`send_command`,
`subscribe_events`, `shutdown`, `sequences_events() == true`,
`hwdec_capabilities() -> [AutoSafe, VideoToolbox]`, and now
`capabilities()`), with no Swift/AVFoundation/libmpv/GPUI/desktop dependencies.

- Generic capabilities: `IosCapabilities::shared_playback_capabilities()`
  projects the legacy platform flags onto `lumina_core::PlaybackCapabilities`
  in canonical `BackendFeature::ALL` order (`volume_min = 0.0`,
  `volume_max = 100.0`, `speed_range = 0.25..=4.0`, `hwdec.modes = auto-safe +
  videotoolbox`, `revision = 0`, no `VolumeBoost`). The honest iOS v1 matrix
  advertises `local_path_source`, `network_uri_source`,
  `audio_track_selection`, `subtitle_track_selection`, `external_subtitles`,
  `subtitle_style`, and `ab_loop`. Chapters, screenshots, video
  transforms/adjustments, stats, ASS authored styling, subtitle delay, dual
  subtitles, embedded extraction and desktop/libmpv/DSP features remain absent
  from `features` and their commands absent from `supported_commands`; P2
  background audio/mini player/PiP/media session are host-level capabilities
  projected through the legacy flags and canonical parity list rather than
  new generic `BackendFeature` entries.
- `IosCapabilities::ios_v1()` sets true for implemented host behavior:
  local/network/direct URL, surface, embedded track selection, A-B loop,
  external sidecar subtitles + basic style, and P2 themes/locale/shortcuts
  (`supports_themes`, `supports_locale`, `supports_shortcuts`).
  `CommandKind::AddExternalSubtitle` and `UpdateSubtitleStyle` are advertised
  and have concrete handler/implementation paths. The legacy flags, generic
  `playbackCapabilities`, additive `uiCapabilities` (T2 snapshot),
  `parityCapabilities` (35 canonical flags via real `lumina_mobile_core`
  `UiParityFeature`/`UiParityCapabilities`/`UiMobileCapabilitiesWire`),
  derived `p2Capabilities` aliases and fixed `exemptions` deny flags are all
  derived from one source. The true parity flags are `subtitle_discovery`,
  `subtitle_basic_styling`, `library_scan`, `library_resume`, `history`,
  `playlists`, `favorites`, `search`, `themes`, `locale`, `shortcuts`,
  `background_audio`, `mini_player`, `media_session` (canonical mobile-core
  order); derived `p2Capabilities.media_library`,
  `history_playlists_favorites_search`, `background_audio_mini_player` and
  `media_session` are therefore true while all unimplemented parity groups
  stay false. The three exemptions are always `supported: false`
  and never in supported feature lists; capability_honesty cross-checks every
  new bridge action against both Swift `BridgeAction` codecs and `AppModel`
  host calls. Serialized capabilities are decoded in tests by
  `lumina_mobile_core::decode_capability_payload` to guard wire compatibility.
- Wire JSON (`src/avplayer.rs`): `IosOp` op kinds
  `load/play/pause/stop/release/seek/set_volume/set_mute/set_speed/
  set_audio_track/set_subtitle_track/set_viewport/set_ab_loop/seek_chapter/
  take_screenshot/add_external_subtitle/set_video_transform/
  set_video_adjustments`; `IosEvent` host events
  `prepared/state/position/buffering/completed/error/warning/tracks/chapters/
  current_chapter/screenshot_saved/screenshot_failed/command_result`.
- Command policy (`src/backend.rs`) is an exhaustive `match` over all core
  `PlaybackCommand` variants (no `todo!`/`unimplemented!`/panics).
  `SetAudioTrack`/`SetSubtitleTrack` enqueue selection ops;
  `SetSecondarySubtitleTrack` returns `CoreError::Backend`; `SetAbLoop` enqueues
  its op; `AddExternalSubtitle` enqueues the concrete host op (handled by
  `AVPlayerHost` by deselecting embedded legible tracks); `UpdateSubtitleStyle`
  updates backend style state from the core config without a host op or
  warning. Downgraded commands (`SeekChapter`/`TakeScreenshot`/
  `SetVideoTransform`/`SetVideoAdjustments`, subtitle delay/visibility/seek/
  codepage, video filters, DSP, etc.) still warn once and no-op; `Load` with
  `FileDescriptor` returns `CoreError::Backend`.
- `src/subtitle.rs` adds sidecar discovery (`lumina_core::playlist::
  discover_external_subtitles` plus optional extra paths/language tags -> DTOs
  with uri/display_name/language/format/size_bytes/match_score), SRT/VTT/ASS-
  SSA parsing via `lumina_core::SubtitleDocument` (ASS override tags stripped),
  active-cue projection at the controller position, and basic style mapping
  to/from `SubtitleConfig` (scale, vertical margin/pos, text color, outline
  enabled/color, background opacity, bold, font). `SubtitleStyleDto`/
  `ExternalSubtitleCandidateDto` convert to/from the shared
  `lumina_mobile_core::models` subtitle types. iOS clamps DTO/UI scale to
  50–250% and background opacity to 0–85% to match the core `SubtitleConfig`
  persistence caps (`scale` 0.5–2.5, `bg_opacity` 0.0–0.85); style persists
  through core `config.toml` and the background RGB field stays at the mobile
  default black. Discovery reports additive `directory_access_denied` when a
  directory exists but cannot be enumerated.
- `src/parity.rs` projects the additive mobile-core capability fragments using
  real `lumina_mobile_core` types (`UiCapabilitySnapshot`, `UiParityFeature`,
  `UiParityCapabilities`, `UiExemptFeature`, `UiP2P3CapabilityView`,
  `UiMobileCapabilitiesWire`, `UiWireNaming`) with snake_case iOS wire keys.
- `src/p2.rs` projects the P2 content contract: library folder/item/page
  DTOs, history entry DTOs with resume-rule annotations, saved playlist/item
  DTOs, favorite entries, grouped global-search results, metadata update
  outcome and built-in smart-playlist kinds, plus conversion helpers for the
  shared `lumina-mobile-core::models` types and recursive core folder scan /
  sync. `src/bridge.rs` adds P2 actions `add_library_folder`,
  `remove_library_folder`, `list_library_folders`, `scan_library`,
  `query_library`, `missing_video_metadata`, `update_probed_video_metadata`,
  `global_search`, `list_history`, `recent_in_progress`, `delete_history`,
  `clear_history`, `list_saved_playlists`, `saved_playlist_items`,
  `create_saved_playlist`, `rename_saved_playlist`, `delete_saved_playlist`,
  `append_current_to_playlist`, `remove_saved_playlist_item`,
  `play_saved_playlist_track`, `enqueue_saved_playlist`,
  `save_queue_as_playlist`, `import_m3u`, `export_queue_m3u` (queue or saved
  playlist), `query_smart_playlist`, `play_smart_playlist`,
  `enqueue_smart_playlist`, `sort_queue`, `reverse_queue`,
  `deduplicate_queue`, `toggle_current_favorite`, `toggle_favorite`,
  `remove_favorite`, `list_favorites`, `play_all_favorites`, with additive
  response payloads and snapshot fields described above. P2 OSD messages map
  to Prism `Osd*` i18n keys/args (with `@`-prefixed catalog key arguments for
  queue sort labels); legacy JSON omissions still decode.
- `src/bridge.rs` keeps W-A1 actions `discover_external_subtitles`,
  `select_external_subtitle` (path nullable to disable), `set_subtitle_style`
  and `set_appearance`, plus additive response `subtitle_discovery`, snapshot
  fields `subtitle_style`/`subtitle_overlay`/`subtitle_candidates`/`appearance`
  and events `subtitle_discovery`/`subtitle_changed`/`subtitle_style_changed`/
  `appearance_changed`. Failed/invalid subtitle loads emit a warning OSD and
  never call the controller success path, fixing the PR #118 Low finding where
  degraded `add_external_subtitle` could still emit a success-style OSD. Legacy
  snapshot JSON omits the new optional fields and still decodes.
- Tests: `tests/wire_contract.rs`, `tests/backend_contract.rs`,
  `tests/bridge_contract.rs`, `tests/subtitle_contract.rs`,
  `tests/capability_honesty.rs` (cross-checks advertised commands/flags against
  `AVPlayerHost.swift`, rejects warning/degraded stubs, checks the P2 Swift
  implementation files and parity/exemption honesty),
  `crates/lumina-ios-bridge/tests/c_abi.rs` (includes discovery/overlay/style/
  appearance persistence across shutdown/re-init), plus Swift XCTests in
  `ios/LuminaCoreKit/Tests/LuminaCoreKitTests/`.

### Capability matrix (iOS v1 contract, AVFoundation feasibility)

Runtime behavior remains **UNVERIFIED** until simulator/device validation.
`playbackCapabilities` is derived from these flags; UI controls consult the
generic capabilities.

| Area | iOS v1 capability flags | P1 host notes |
| :--- | :--- | :--- |
| Transport, local + direct URL/HLS | `supports_local_playback`, `supports_network`, `supports_direct_url`, `supports_surface` = true; `supports_custom_headers`, `supports_network_config` = false | `AVURLAsset`/`AVPlayer`; HTTPS default, no ATS exceptions; no yt-dlp/ffmpeg. |
| File descriptors | `supports_fd = false` | `FileDescriptor` load returns `CoreError::Backend`. |
| Volume/speed/hwdec | `volume_max_percent = 100`, speed `0.25..=4.0`, `hwdec_modes = ["auto-safe","videotoolbox"]`, `supports_hwdec_control = false` | Host maps 0–100% to `AVPlayer.volume` 0–1, clamps speed, sets `player.rate`; >100% clamps with warning; AVFoundation chooses decoding. |
| Tracks | `supports_track_select = true`; `supports_dual_subtitles` = false | Host enumerates `AVMediaSelectionGroup` audible/legible options, reports `tracks` events and selects via `AVPlayerItem.select(_:in:)`. Secondary subtitles remain unsupported. |
| Subtitles (external) | `supports_external_subtitle = true`, `supports_subtitle_style = true`; `supports_ass_styling`, `supports_subtitle_delay`, `supports_dual_subtitles`, `supports_embedded_subtitle_extraction` = false | Rust discovers sidecars, parses SRT/VTT/ASS/SSA (ASS tags stripped), computes active cue from position and maps basic style persisted in config.toml; Swift renders the styled overlay for external documents. Embedded selection remains `AVMediaSelectionGroup`; ASS authored styling/delay/dual subtitles stay unsupported. `add_external_subtitle`/`update_subtitle_style` advertised. |
| A-B loop | `supports_ab_loop = true` | P1 host implements A-B loop in the time observer; `set_ab_loop` is advertised and enqueued. |
| Library / history / playlists / favorites / search | parity `library_scan`, `library_resume`, `history`, `playlists`, `favorites`, `search` = true; derived `p2Capabilities.media_library = true`, `history_playlists_favorites_search = true` | Rust bridge exposes core library folder/scan/query/probe/search, history, playlist CRUD/M3U, favorites, smart-playlist and queue actions persisted in the injected SQLite `library.db`; Swift screens implement folder scope bookmarks, grid/list, history/playlists/favorites/search and localized OSD keys. Placeholder artwork only (no `seek_thumbnails` claim); runtime grid/picker/probe behavior UNVERIFIED. |
| Themes / locale | `supports_themes = true`, `supports_locale = true`; parity `themes`, `locale`, derived `p2Capabilities.themes_locale = true` | Theme modes System/Dark/Light + six accent palettes use Prism token values copied into `LuminaCoreKit`; in-app English/简体中文 independent of system language via catalog lookup + `Localizable.xcstrings`; persisted in `[appearance]` config and UserDefaults. |
| Shortcuts / pointer | `supports_shortcuts = true`; parity `shortcuts`, derived `p2Capabilities.keyboard_pointer_shortcuts = true` | Hardware keyboard `UIKeyCommand` bridge + SwiftUI Commands menu route through `AppModel`/`BridgeAction`; Settings shortcut list; pointer hover highlight feedback. |
| Exemptions | parity excludes all three; `exemptions.*.supported = false` | GLSL/mpv filters, yt-dlp, ffmpeg CLI export/extraction are fixed deny flags with reasons; Settings shows an Unavailable/Exempt section with localization keys instead of silently hiding them. |
| Chapters, screenshots, transforms/adjustments | `supports_chapters`, `supports_screenshot`, `supports_video_transform`, `supports_video_adjustments` = false | Not implemented in the Swift host; `seek_chapter`/`take_screenshot`/`set_video_transform`/`set_video_adjustments` are absent from `supported_commands` and backend commands degrade with a single warning. Lands in later W-A/W-B phases. |
| Crop, frame step | `supports_video_crop`, `supports_frame_step` = false | Warning/no-op. |
| libmpv effects | `supports_deinterlace`, `supports_tone_mapping_modes`, `supports_deband`, `supports_interpolation`, `supports_glsl_shaders` = false | Warning/no-op, never panics. |
| Audio DSP/audiophile | `supports_audio_delay`, `supports_audio_eq`, `supports_audio_normalization`, `supports_replaygain`, `supports_gapless`, `supports_channel_mix`, `supports_visualizer`, `supports_audio_devices` = false | Deferred; system route UI owns devices. |
| Background audio / mini player / PiP / media session | `supports_background_audio`, `supports_picture_in_picture`, `supports_mini_player`, `supports_media_session` = true; parity `background_audio`, `mini_player`, `media_session` = true; derived `p2Capabilities.background_audio_mini_player` and `media_session` = true | `AudioSessionController.swift` configures/activates `AVAudioSession` `.playback` with interruption/route/media-reset handling and Info.plist `UIBackgroundModes` audio; `MiniPlayerBar` provides persistent compact controls/expand; `PictureInPictureController.swift` wraps `AVPictureInPictureController` with runtime device/video gating; `MediaSessionController.swift` publishes `MPNowPlayingInfoCenter` metadata/state/artwork and maps `MPRemoteCommandCenter` play/pause/toggle/next/previous/seek/skip commands onto Rust bridge actions. Simulator/device runtime UNVERIFIED. |
| Diagnostics | `supports_stats` = false | No host stats implementation exists yet; `stats` remains absent from `playbackCapabilities.features`. |

### C ABI/JSON static library (`crates/lumina-ios-bridge/**`) — T4 alignment status

- `[lib] crate-type = ["staticlib", "rlib"]`; no new C ABI exports (still the
  same 10 `lumina_ios_*` symbols plus version/free). Header:
  `crates/lumina-ios-bridge/include/lumina_ios_bridge.h`.
- **T4 alignment done in W2**:
  - `IosBackend` overrides `PlaybackBackend::capabilities()` (revision 0,
    volume max 100, AutoSafe+VideoToolbox, narrow feature matrix) — see above.
  - Init paths now use `lumina_core::init_app_paths(AppPaths::new(config_dir,
    data_dir, cache_dir, temp_dir))`; `std::env::set_var` was removed. Existing
    `config_dir`/`data_dir` options stay compatible; optional snake/camel
    `cache_dir`/`cacheDir` and `temp_dir`/`tempDir` are accepted with defaults
    `data_dir/cache` and `cache_dir/tmp`. All four paths must be non-empty
    absolute paths; directories are created by the bridge. `config.toml` and
    `library.db` resolve from the injected directories (`LUMINA_*` env vars
    remain a lower-precedence fallback in `lumina-core` for non-FFI callers).
    Same-directory re-init after `shutdown` works; a conflicting re-init
    returns `already_initialized:` (and a second init while initialized remains
    `already_initialized:`).
  - Every error response keeps the legacy `"error": "<prefix>: <detail>"`
    string and adds `"errorCode"` with stable mobile snake_case codes:
    `not_initialized`, `already_initialized`, `invalid_input` (invalid_json /
    invalid_action / null_pointer / CoreError::Config/Metadata/InvalidInput),
    `unsupported_feature`, `backend`, `storage`, `io` (CoreError::Io and
    directory I/O failures), `internal`. Panics/invalid UTF-8 are wrapped and
    never unwind across FFI.
  - Both `lumina_ios_capabilities()` and the init response expose
    `playbackCapabilities` plus the additive mobile-core fragments
    `uiCapabilities` (T2 snapshot), `parityCapabilities` (35 canonical flags),
    `p2Capabilities` (derived legacy aliases) and `exemptions` (fixed deny
    flags), matching `crates/lumina-mobile-core/docs/mobile-p2p3-ffi-schema.json`
    with iOS snake_case nested keys. Item 35 added the `lumina-mobile-core`
    workspace dependency edge; this implementation consumes the real shared
    types instead of a local mirror.
- Wire actions now include `set_audio_track`/`set_subtitle_track` (nullable
  `track_id`), `play_playlist_index`, `remove_playlist_item`, `clear_playlist`,
  `set_repeat_mode`, `discover_external_subtitles`, `add_external_subtitle`,
  `select_external_subtitle`, `set_subtitle_style`, `set_appearance`; responses
  are `{"ok":true}` or `{"events":[...]}` plus optional `subtitle_discovery`
  for discovery; `poll_ops` returns the queued `IosOp` array; `on_host_event`
  translates `IosEvent` JSON; `snapshot` carries additive `subtitle_style`,
  `subtitle_overlay`, `subtitle_candidates`, `appearance`.
- Host tests (`tests/c_abi.rs`) cover 10-symbol round-trip, null/pre-init
  errors, errorCode mapping, four-directory init/AppPaths injection,
  relative/empty path rejection, conflicting re-init, in-memory DB fallback,
  malformed inputs, capability JSON, track-selection flow, queue actions,
  subtitle discovery/overlay/style and appearance persistence across re-init,
  and P2 library folder/scan/favorite/history/playlist persistence through the
  injected `library.db` across shutdown/re-init (`p2_content_persists_across_
  c_abi_shutdown_and_reinit`).

### Packaging and shared CI (`packaging/ios/**`, `ios/scripts/**`)

- `ios/scripts/build-rust-bridge.sh` (called by the Xcode Run Script phase
  `Build Rust Bridge` before Sources) prepends `$HOME/.cargo/bin`, maps
  `PLATFORM_NAME`/`ARCHS` to `aarch64-apple-ios`, `aarch64-apple-ios-sim` and
  `x86_64-apple-ios`, installs missing targets with `rustup target add`, runs
  `cargo build --locked -p lumina-ios-bridge --lib --release --target <triple>`
  with `CARGO_TARGET_DIR` defaulting to repo `target/`, and writes
  `ios/Frameworks/liblumina_ios_bridge.a` (lipo when multiple simulator slices
  are requested; gitignored).
- Xcode target (`project.pbxproj` objectVersion 56, one app target): adds
  `SWIFT_OBJC_BRIDGING_HEADER`, `HEADER_SEARCH_PATHS` including
  `$(SRCROOT)/../crates/lumina-ios-bridge/include`, `LIBRARY_SEARCH_PATHS`
  including `$(SRCROOT)/Frameworks`, `OTHER_LDFLAGS` with
  `-llumina_ios_bridge` plus Security/CoreFoundation/SystemConfiguration,
  `ENABLE_USER_SCRIPT_SANDBOXING = NO`, the Rust bridge build phase and all new
  Swift file references/sources. `ios/project.yml` is kept as an optional
  XcodeGen regeneration aid; the committed `.xcodeproj` remains the source of
  truth. The project is structurally checked locally and compiled/linked in
  macOS CI; Xcode opening/runtime remains UNVERIFIED.
- `packaging/ios/build-rust-xcframework.sh` now builds the workspace member
  with `--manifest-path <repo>/Cargo.toml --locked -p lumina-ios-bridge --lib
  --release --target <triple>` and assembles
  `ios/Frameworks/LuminaIOSBridge.xcframework` for device + simulator; macOS
  execution is UNVERIFIED.
- Shared CI: Beacon PR #88 added `ios-simulator` to
  `.github/workflows/cross-platform.yml` (`macos-15`: host `cargo fmt --all --
  --check`, `cargo clippy -p lumina-backend-ios -p lumina-ios-bridge
  --all-targets --locked -- -D warnings`, `cargo test -p lumina-backend-ios -p
  lumina-ios-bridge --locked`, unsigned `xcodebuild ... -sdk iphonesimulator
  ... CODE_SIGNING_ALLOWED=NO build`). `release-ios.yml` remains a gated draft
  with only `workflow_dispatch`/`v*` tag triggers and no signing/upload runs by
  default.
- `packaging/ios/import-signing.sh` and `ExportOptions.plist` remain owner-gated
  macOS drafts (no secrets in repo; `YOUR_TEAM_ID` placeholder; upload not
  wired).

## Build and verification

Local Linux validation performed for this PR (exact commands/evidence in the
PR body and below): `cargo fmt --all -- --check`; `cargo clippy -p
lumina-backend-ios -p lumina-ios-bridge --all-targets --locked -- -D warnings`;
`cargo test -p lumina-backend-ios -p lumina-ios-bridge --locked`; workspace
`cargo clippy --workspace --all-targets -- -D warnings`; `cargo test
--workspace --locked`; `cargo build --release --locked`; `bash -n
packaging/ios/*.sh ios/scripts/*.sh`; plist/JSON/XML/xcstrings parsing;
pbxproj structural checks (balanced braces, unique IDs, all file references
exist, new Swift files in Sources, shell phase present); `git diff --check`.

CI (`iOS simulator build check` on `macos-15`): validates Rust fmt/clippy/tests,
compiles/links the SwiftUI app + Rust static library for the iOS Simulator and
runs the `LuminaCoreKit` SwiftPM XCTest suite (passed on PR #133; expanded in
this item; see PR #150 checks for the current run). Device
cross-compile, xcframework assembly, simulator/device runtime, AVFoundation
playback/tracks/fullscreen/subtitle overlay, hardware keyboard shortcuts,
theme/locale rendering and persistence, signing/TestFlight/App Store remain
**UNVERIFIED**; see the latest PR checks for status.

## P2 subtitle overlay design and AVFoundation limits

- **Discovery/selection**: `discover_external_subtitles` scans the loaded
  media's parent directory through `lumina_core::playlist::
  discover_external_subtitles` (exact stem and `<stem>.<lang>.<ext>`/
  `_`/`-` siblings) plus optional extra host-approved paths, returning
  `ExternalSubtitleCandidate` DTOs. For media picked from Files, a
  document-picker security scope normally covers the file and not its parent
  directory: Swift therefore lets the user choose a security-scoped sidecar
  folder in the picker, retains that folder URL for the session (balanced
  `startAccessingSecurityScopedResource`/`stopAccessingSecurityScopedResource`
  on deinit), passes its path through `extra_search_paths`, and resolves
  candidate selection relative to the active folder URL instead of calling
  `startAccessingSecurityScopedResource` on a synthetic URL. When Rust reports
  `directory_access_denied` or a candidate falls outside the active scope,
  Swift surfaces a localized warning directing users to choose the folder or
  explicitly import a subtitle file (always supported via `importSubtitleFile`).
  Discovered candidates that are directly readable in the current process (for
  example media copied into the app container/tmp whose parent Rust could
  enumerate) are accepted via `FileManager.default.isReadableFile(atPath:)`
  instead of being falsely rejected for lacking a folder scope. Runtime
  folder-picker/security-scope behavior remains **UNVERIFIED**.
- **Parsing**: `add_external_subtitle`/`select_external_subtitle` parse
  `.srt`, `.vtt`, `.ass`/`.ssa` through `lumina_core::SubtitleDocument`; ASS/SSA
  override tags (`{\...}`) are stripped and vector drawings discarded by the
  core parser. Selecting an embedded subtitle track/off clears the external
  overlay, and the host `addExternalSubtitle` op deselects embedded `.legible`
  options so only one subtitle surface renders.
- **Cue timing**: Rust computes the active cue from the controller's playback
  position (updated by existing `position` host events) and emits
  `subtitle_overlay { active_path, format, cue_count, revision, active_cue }`
  plus `subtitle_style` and cached `subtitle_candidates` in every snapshot.
  Swift renders the cue only; it does not duplicate cue lookup math. Position
  updates arrive at the host's 0.25 s cadence, matching overlay refresh.
- **Styling**: `set_subtitle_style` validates/clamps fields to the iOS caps
  that match persisted core config: scale 50–250% (core `config.scale`
  0.5–2.5), background opacity 0–85% (core `config.bg_opacity` 0.0–0.85),
  margin 0–50%, 24-bit RGB. Values above 250%/85% are clamped immediately and
  documented in the style controls, so a shutdown/re-init round-trip returns
  exactly the same values. Fields map onto core `[subtitles]` (`scale`, `pos`,
  `color`, `border_size`, `border_color`, `bg_opacity`, `bold`, `font`) and
  persist via `PlaybackController::update_config` into the sandbox
  `config.toml`; Swift also stores the full DTO in UserDefaults and applies it
  immediately. The core config has no background-RGB or italic fields, so
  background color stays black and italic false across relaunch; outline size
  maps to enabled/disabled (default 2.5 when enabled). Vertical alignment is
  derived from the vertical margin (≥30% top, ≥10% middle, else bottom).
- **Honest limit**: AVFoundation's `AVMediaSelectionGroup` renders embedded
  legible tracks with system styling; the custom styled SwiftUI overlay applies
  only to external sidecar documents. ASS authored styles, subtitle delay,
  bilingual/dual subtitles, embedded text extraction and bitmap subtitle
  formats remain unsupported and are advertised false. Failed/unsupported/
  empty subtitle loads emit a warning OSD (`kind: "warning"`) and never a
  success-style `Subtitle loaded` OSD; Swift no longer sets an optimistic
  "Subtitle requested" notice before the bridge validates the file.

## Theme / locale / shortcut behavior

- **Themes**: `AppThemeMode::{system,dark,light}` plus six accent palettes
  (sky, violet, emerald, amber, rose, coral). Token RGBA values are copied into
  `LuminaCoreKit/ThemeTokens.swift` with a comment citing
  `crates/lumina-ui/assets/theme_tokens.tsv` and schema
  `lumina-ui.theme-tokens.v1` (no build-time lumina-ui dependency); `Color`
  extensions apply surfaces, accent tint, controls and preferred color scheme
  app-wide immediately.
- **Locale**: in-app `AppLocale::{en,zh_cn}` independent of the system
  language; `L10n` lookup table is generated from
  `crates/lumina-ui/assets/i18n_catalog.tsv` (`lumina-ui.i18n-catalog.v1`;
  411 keys in the iOS catalog = 323 exact Prism copies including P2 content
  screens/history/playlist/favorite/search/smart-playlist chrome, mapped
  `Osd*` keys and the reconciled Prism #149 shared content keys
  (`Delete`/`Remove`/`AddCurrent`/`ImportMedia`/`ImportComplete`/
  `ImportFailed`/`ScanFailed`/`NoCurrentMedia`/`UnsupportedM3u`/
  `PlaylistImportFailed`, plus W-A3 Prism system-integration keys
  `MiniPlayerEntered`/`P2BackgroundAudio`/`P2BackgroundAudioHint`/
  `P2PictureInPicture`/`P2MiniPlayerHint`/`P2MediaSession`/
  `P2MediaSessionHint`/`P2SystemIntegration`/`P2SystemIntegrationHint`), plus
  88 additive iOS-only keys for
  settings/bridge/library/URL chrome, subtitle folder access, ±10 s seek
  labels and library folder/dialog copy), and
  `Localizable.xcstrings` is generated from the same entries. All
  user-visible copy in `LibraryView`/`URLInputSheet`, the W-A2 content
  screens, `AppModel` errors, notices and bridge status, Player/Settings/
  Subtitle views and exempt explanations routes through `model.t`/`model.tf`;
  a Rust static coverage test fails on hardcoded user-visible literals, unknown
  keys, catalog vs `Localizable.xcstrings` key/value drift, duplicate catalog
  keys, Prism-copied `L10n` value drift from `i18n_catalog.tsv`, additive keys
  overlapping Prism, catalog-count drift, or Prism parity-feature/
  OSD/#149 content keys absent from the iOS catalog. Prism #149
  reconciliation: canonical `Delete`, `Remove`, and `AddCurrent` now replace
  the former additive `IOSDelete`/`Remove`/`IOSAddCurrentToPlaylist` ids, and
  all ten #149 content keys are present (unused import-media copy keys are
  reserved in the catalog). Prism #151 reconciliation: the shared
  `LibrarySortAscending`/`LibrarySortDescending`/`PlaylistsTitle` keys are now
  exact Prism copies consumed through `AppKeyAliases.sortAscending`/
  `.sortDescending`/`.playlistsTitle`; the additive `IOSPlaylistsTitle` id was
  removed, leaving only genuinely absent additive keys. Unknown keys degrade
  to the key id and missing Chinese copy degrades to English; never crashes.
- **Persistence**: theme/locale changes call bridge `set_appearance`
  (`[appearance]` in config.toml) and mirror into UserDefaults; subtitle style
  calls `set_subtitle_style` and UserDefaults; bridge init restores persisted
  values from config.toml into the snapshot.
- **Shortcuts**: a shared mapping table in `LuminaCoreKit/Shortcuts.swift`
  covers Space/K play-pause, ←/→ ±10 s, Shift+←/→ ±30 s, ↑/↓ volume ±5%,
  M mute, F fullscreen toggle, Esc exit fullscreen and close all P2 sheets
  (subtitle picker, Player style sheet, Library URL sheet), V cycle subtitle,
  A cycle audio, U toggle overlay visibility, [ ] speed ±0.25×, Backspace reset
  speed, N/P next/previous item, ⌘1/2/3 navigate screens and ⌘, Settings. The
  app attaches an invisible `UIKeyCommand` responder to the root view and to
  every fullscreen/sheet presentation, exposes matching SwiftUI Commands menu
  entries, and returns no commands while a `UITextInput` is first responder so
  focused text input receives keys before shortcuts; every action routes
  through AppModel/BridgeAction. Settings lists the bindings localized from the
  catalog. Pointer feedback uses `.hoverEffect(.highlight)` on controls (no
  macOS-only focus-section API); touch behavior is unchanged.
- **Exemptions**: Settings shows an "Unavailable / Exempt" section for the
  three fixed deny flags (GLSL/mpv filters, yt-dlp stream resolution, ffmpeg
  CLI export/extraction) with localized Prism title/unavailable/hint/
  explanation keys (`Exempt*`, `ExemptExplanation`, `ExemptDisabledNote`).
  Controls/paths stay disabled or explained and never crash or silently fail.

## P2 content design: library, history, playlists, favorites, search

- **Security-scoped library folders (iOS limits)**: the user selects folders
  through the SwiftUI `.fileImporter` folder picker (`.folder`, backed by
  `UIDocumentPickerViewController` with non-copying security-scoped URLs).
  `AppModel` validates the directory, calls
  `startAccessingSecurityScopedResource()` once per standardized/resolved path,
  persists security-scoped bookmark data in `UserDefaults`
  (`LibrarySettingsKey.folderBookmarks`, `.minimalBookmark` on iOS and
  `.withSecurityScope` on macOS builds), and restores/starts those bookmarks
  on bootstrap before triggering re-registration/scan as needed. Access is
  released exactly once with `stopAccessingSecurityScopedResource()` on
  deinit and folder removal (removing a bookmark also drops its stored
  bookmark data). Only user-chosen scoped paths are passed to Rust; iOS exposes
  no arbitrary media-store scan, background directory watcher or Files-provider
  enumeration outside the granted scope. Denied or vanished scopes surface a
  localized explanation and keep previously indexed rows until the folder is
  removed/rescanned. Root-level scan failures fail atomically (core policy),
  hidden/non-media files are skipped, recursion is capped at depth 16 and
  symlink cycles are guarded.
- **Scanning/probing limits**: `scan_library` runs the core recursive scan and
  SQLite folder sync through the bridge (folder item counts refreshed in the
  response/snapshot). The Swift shell currently calls scans synchronously on
  the main thread; moving very large libraries to a background queue/task is a
  follow-up. After a scan, a bounded background probe (`AVURLAsset` async
  duration + first video track natural size, 5 local videos per pass) fills
  missing video metadata with stale-row rejection via `expected_modified_at`.
  Artwork/thumbnails stay placeholder tiles (no `seek_thumbnails` claim).
- **SQLite persistence**: folders, indexed items, tags, watched state, history
  and resume points, saved playlists, favorites, saved queue and playback
  history all live in the injected `data_dir/library.db` opened by the bridge.
  `p2_content_persists_across_c_abi_shutdown_and_reinit` proves folder/item
  counts, favorite flag, history/resume entries and renamed playlists survive
  `lumina_ios_shutdown` + `lumina_ios_init` with the same four injected
  directories. Persistence across real iOS app launches/suspension remains
  **UNVERIFIED**.
- **Resume rules**: the core controller applies the Linux reference rule
  (ignore the first 5 s and last 10 s of known-duration media; unknown duration
  resumes from any position >= 5 s) on load, and `recent_in_progress`/
  history DTOs expose the same `resumable`/`completed`/progress annotations.
  Swift mirrors the boundary in `ResumeRules` with XCTest coverage; the Rust
  bridge never duplicates resume decisions outside core.
- **History/playlists/favorites/search**: history lists newest-first with
  delete/clear; saved playlists support create/rename/delete, save queue (with
  overwrite confirmation when the name exists), add current, remove item,
  play-track and enqueue; M3U import passes the security-scoped importer URL
  path to core (UTF-8/GBK/UTF-16 decoding and relative/URI handling stay in
  core), while M3U export formats through core into an app-sandbox temp file and
  hands the bytes to SwiftUI `.fileExporter` so the document picker owns
  destination selection/file coordination (also used for saved-playlist export).
  Files-provider coordination and real file-importer/exporter flows remain
  **UNVERIFIED**. Built-in smart playlists (Recently Added, Most Played,
  Unwatched Videos, In Progress) are exposed for list/play/enqueue; custom
  smart-playlist rule editing is deliberately not exposed on iOS yet (core
  actions remain unused and no extra parity flag is claimed). Favorites support
  toggle/remove/list/play-all and heart buttons in lists and the Player toolbar.
  Global search merges queue/library/favorites/history/saved playlists into
  localized category sections with play/enqueue actions.
- **Capability/parity honesty**: the canonical 35-flag list is true only for
  `subtitle_discovery`, `subtitle_basic_styling`, `library_scan`,
  `library_resume`, `history`, `playlists`, `favorites`, `search`,
  `themes`, `locale`, `shortcuts`, `background_audio`, `mini_player`,
  `media_session`; derived legacy aliases
  `media_library`/`history_playlists_favorites_search`/`themes_locale`/
  `keyboard_pointer_shortcuts`/`background_audio_mini_player`/`media_session`
  follow, the three deny flags stay false, and `capability_honesty` rejects
  any advertised content/system capability without a Swift codec + AppModel +
  native host implementation.
- **Localization**: all new/touched copy uses Prism key ids where available and
  additive iOS-only keys only where genuinely absent (411 keys total = 323
  Prism exact copies + 88 additive, no duplicates; the Rust drift guard pins
  those exact counts and verifies every Prism overlap is an exact copy and no
  additive key overlaps Prism). Reconciliations with Prism #149: canonical
  `Delete`, `Remove` and `AddCurrent` replace former additive
  `IOSDelete`/`Remove`/`IOSAddCurrentToPlaylist` ids, the ten shared #149
  content keys are present in the iOS catalog, and the Rust drift guard
  reports Prism parity/OSD/shared content keys absent from iOS. Prism #151
  reconciliation: shared `LibrarySortAscending`/`LibrarySortDescending`/
  `PlaylistsTitle` are consumed through `AppKeyAliases.sortAscending`/
  `.sortDescending`/`.playlistsTitle` (with `AppKeyAliases.playlistsTitle ==
  "PlaylistsTitle"`) and the additive `IOSPlaylistsTitle` id was removed.
  `Osd*` bridge events carry `i18n_key`/`i18n_args`; root `ContentView`
  renders localized notices and conflict/not-found OSDs are error-classified.

## Implemented vs UNVERIFIED checklist (simulator/device)

Implemented and host-tested in Rust (Linux host): subtitle discovery/parsing/
ASS tag stripping/cue selection/style mapping, additive capability projection
and mobile-core decode, config.toml persistence, warning OSD paths, P2
library folder/scan/filter/sort/pagination/probe-update/search, history
ordering/resume rules/delete/clear, saved playlist CRUD/queue save/M3U
round-trip, favorites and built-in smart playlists, queue operations, P2
background-audio/mini-player/PiP/media-session capability flags + canonical
parity features + derived legacy aliases + legacy JSON defaults, host
`prepared` title/artist/album/video-flag snapshot projection, C ABI round-trip
and SQLite persistence across shutdown/re-init. Swift sources/tests/fixtures
are present and structurally checked (JSON/xcstrings/pbxproj); CI macOS
simulator build compiles/links the app and runs the `LuminaCoreKit` SwiftPM
XCTest suite (expanded with P2 content DTO/action/gating/resume/localization
and W-A3 pure system-integration policy/metadata/remote-command tests; logic
only, not widget rendering or AVFoundation/MediaPlayer runtime).

**UNVERIFIED on simulator/device** (no Apple toolchain on the work host):
- AVAudioSession `.playback` activation/background continuation in the
  background/after lock, interruption begin/end pause/resume behavior, route
  change old-device-unavailable pause, media-services-reset stop/reconfigure,
  and local/direct-URL playback continuing with the session active.
- `MiniPlayerBar` rendering/expansion/safe-area layout across iPhone/iPad and
  sections, compact player sheet restore, and PiP restore returning to the
  UI; `AVPictureInPictureController` start/stop/failure callbacks, PiP video
  continuation and device/video capability gating (`isPictureInPictureSupported`
  can differ on simulator/older hardware).
- `MPNowPlayingInfoCenter` metadata (title/artist/album/duration/embedded
  artwork/position/rate/state) on the lock screen/Control Center, and
  `MPRemoteCommandCenter` play/pause/toggle/next/previous/seek/skip delivery
  from headphone/Bluetooth/lock-screen/Control Center controls into the Rust
  bridge/core commands, including queue next/previous semantics.
- Media library grid/list rendering on iPhone/iPad, placeholder artwork,
  pull-to-load-more, filter/tag/sort controls and empty/scanning states.
- Document-picker folder security-scope retention/release, persisted bookmark
  restore across real launches, folder removal, and denied-access warning flow.
- SQLite `library.db` persistence across real app launches, background
  AVFoundation metadata probing (duration/dimensions + stale-row rejection) and
  interaction with scoped folder paths.
- History/Playlists/Favorites/Search screen rendering, create/rename/delete and
  overwrite/clear confirmation dialogs, favorite hearts, and M3U import/export
  file-importer/exporter coordination with the Files app/file providers.
- Localized OSD `i18n_key`/`i18n_args` rendering (including queue sort labels)
  in English and 简体中文 across the new screens.
- External subtitle overlay rendering over `AVPlayerLayer` and full-screen
  cover, font scale/margin/colors/outline/background opacity/bold appearance.
- Sidecar discovery from security-scoped media directories, folder-picker /
  file-importer security-scope retention and release, denied-enumeration
  warning flow, and selection/disable behavior against real AVFoundation media.
- Hardware keyboard `UIKeyCommand` behavior on iPad/iPhone, Commands menu
  interaction, responder isolation across fullscreen/sheet presentations,
  Esc dismissal of all P2 sheets, key filtering while text fields are focused,
  and pointer hover feedback.
- In-app theme/accent immediate refresh and System appearance following,
  English/简体中文 rendering via L10n/String Catalog, and persistence across
  real app launches/config.toml round-trips on device.
- Exempt section localization, A-B loop/track selection/playback regression
  checks on device, and signing/release.

## T4 alignment status (Item 111 / Keel doc PR #94)

- Done: `IosBackend::capabilities()` narrow projection (`revision = 0`,
  volume 0–100, AutoSafe+VideoToolbox); `init_app_paths(AppPaths)` with four
  absolute sandbox dirs and no `env::set_var`; additive `playbackCapabilities`,
  `uiCapabilities`, `parityCapabilities`, `p2Capabilities` and `exemptions`
  JSON in both init and capabilities responses; additive `errorCode` on every
  error response preserving legacy `"error"` strings; tests for all of the
  above (including relative/empty path rejection and conflicting re-init).
- Item 35 landed the `lumina-mobile-core` workspace dependency edges for the
  iOS crates; the bridge consumes the real shared capability/subtitle types
  while keeping the op/event envelopes and error codes wire-compatible.
  `HostBridge`/`HostSession`/`MobileError` direct adoption remains optional
  follow-up (behavior already matches; no crash across FFI).

## Roadmap and follow-ups

- **P0/C1/C2 (done earlier):** pure-Rust `lumina-backend-ios` contract,
  capability matrix, degraded/no-op policy, tests; `lumina-ios-bridge` C ABI
  singleton/header; universal Xcode target, adaptive SwiftUI shell, local
  `LuminaCoreKit`, plist/privacy/assets, packaging drafts.
- **P1/W2 (done earlier):** generic `PlaybackCapabilities` with gating;
  embedded audio/subtitle track selection; SwiftUI P1 player/library/settings/
  fullscreen; A-B loop/tracks/events; C ABI client wired via Xcode build phase.
- **P2 W-A1 (merged PR #133):** external sidecar subtitle discovery/parsing/
  basic style overlay (scoped sidecar folder selection); themes/locale;
  keyboard/pointer shortcuts with per-presentation responders and text-input
  filtering; additive `uiCapabilities`/`parityCapabilities`/`p2Capabilities`/
  `exemptions` projection consuming real `lumina-mobile-core` types; exempt UI
  section; tests/docs. Runtime simulator/device behavior still **UNVERIFIED**.
- **P2 W-A2 (merged PR #154):** media library scan/grid/resume and
  history/playlists/favorites/search with injected SQLite persistence,
  security-scoped folder bookmarks, M3U import/export, built-in smart
  playlists, queue sort/reverse/deduplicate, honest 11-flag parity projection
  (`p2Capabilities.media_library` and `history_playlists_favorites_search`
  true), localized screens/catalog drift tests and Swift/Rust tests; device
  runtime remains **UNVERIFIED**.
- **P2 W-A3 (this PR):** background audio via AVAudioSession
  configuration/activation + interruption/route/reset handling and the
  existing Info.plist `audio` background mode; persistent `MiniPlayerBar`
  restore/expand/controls; AVPictureInPictureController video PiP with
  capability/device/video gating; `MPNowPlayingInfoCenter` metadata/state and
  `MPRemoteCommandCenter` play/pause/toggle/next/previous/seek/skip mapped to
  Rust bridge commands; honest legacy/parity/alias flags and Swift/Rust tests.
  Simulator/device runtime remains **UNVERIFIED**.
- **C4/W-A-W-B (next phases):** chapters metadata/seek, screenshot via
  `AVPlayerItemVideoOutput`/Core Image, transforms/adjustments, app document
  types/Open-in-place, stats reporting, error/edge-case polish. Still no ASS authored styling, subtitle delay, dual subtitles,
  deinterlace/deband/interpolation/GLSL/tone-map modes, audio DSP v1 or
  yt-dlp/ffmpeg (the latter two are owner-approved exemptions).
- **C5:** finalize privacy manifest required-reason API inventory, app icon
  from `assets/icons/lumina-player.svg` to planned `assets/ios/**`,
  version/build parity integration, CI signing/TestFlight activation after
  owner prerequisites and approval.
- **Verification follow-up:** manually verify the UNVERIFIED runtime checklist
  above on a simulator/device (SwiftPM XCTest execution is already part of the
  shared `ios-simulator` CI job).

Owner prerequisites: paid Apple Developer Program membership and Team ID,
App Store Connect app record reserving `io.github.ethanffu.luminaplayer`,
Distribution certificate/profile or App Store Connect API key stored as secrets
(never in repo), at least one physical device or TestFlight internal tester, and
App Store metadata/screenshots (iPhone + iPad for a universal app). Risks:
hand-authored pbxproj/scheme drift (structurally checked and CI-compiled, not
opened in Xcode locally), Swift/DTO/Rust JSON drift (fixtures/tests mirror
each other), first cross-compile of `lumina-core` dependencies (aws-lc-sys/
libsqlite3-sys/ring) for iOS simulator may reveal CMake/SDK issues, macOS
runner Xcode/SDK assumptions, and all AVFoundation behavior on simulator/device.
