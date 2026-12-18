# Architecture

## Workspace layout

```text
lumina-player/
├── crates/
│   ├── lumina-core/          # Pure-Rust platform-agnostic core (no UI/OS deps)
│   │   ├── src/state/        # snapshot, player_state, controller, tests submodules
│   │   ├── src/chapters.rs   # smart chapter skip classifier/config/prompt types
│   │   ├── src/export.rs     # clip/GIF/WebP argv, ffmpeg runner, contact-sheet compositor
│   │   ├── src/danmaku.rs    # XML/JSON parsing, sidecar discovery, deterministic layout
│   │   └── backend, playlist, storage, metadata, lyrics, config, stream, library
│   ├── lumina-backend-mpv/   # libmpv engine (engine/{mod,filters,commands,events,tests}),
│   │                         # EGL/PBO renderer, SW fallback, thumbnail worker, FrameExchange
│   ├── lumina-platform/      # MPRIS2, idle inhibit, IPC, portal dialogs, window EWMH, PlatformBridge
│   ├── lumina-ui/            # GPUI 0.3 + gpui-component 1.0 player view
│   │   ├── src/danmaku_overlay.rs  # cached layout + GPUI danmaku text overlay
│   │   └── src/{controls,modals,player}/  # HUD/title_bar/menus, dialogs/settings*/export_clip, player view submodules
│   └── lumina-app/           # `lumina-player` binary, CLI, packaging metadata
├── assets/                   # Shared icons (icons/) and Linux desktop entry + AppStream (linux/)
├── packaging/                # Arch PKGBUILD, AppImage script, packaging orchestrator, Docker
├── docs/                     # Architecture, ownership, parity, configuration, features, keybindings, packaging, testing
├── .github/workflows/        # ci.yml, cross-platform.yml, ohos.yml, quality.yml and release-linux.yml workflows
└── Cargo.toml                # Workspace, pinned dependencies, release LTO/strip profile
```

### Layering & cross-platform boundary

```text
GPUI desktop shell (lumina-ui)  ──►  lumina-core (PlaybackBackend trait, state, storage, config)
        │                                   ▲
        └── lumina-app / lumina-platform    │
                                             │
lumina-backend-mpv (libmpv) ────────────────┘          HarmonyOS NEXT (skeleton on main,
                                                       device-unverified): ArkUI + AVPlayer
                                                       bridged through napi-ohos (NAPI) to
                                                       the same lumina-core
```

`lumina-core` has **zero dependencies** on GPUI, libmpv, D-Bus, X11 or Wayland. Media inputs are
represented as `MediaSource` (`LocalPath` / `Uri` / `FileDescriptor`) and commands/events are plain
serializable DTOs, so future Windows/macOS/HarmonyOS NEXT ports implement `PlaybackBackend` and
reuse the state machine, playlist, SQLite storage, metadata and configuration unchanged.

Ownership boundaries, the shared-layer request flow and cross-platform interface contracts are
recorded in [`docs/OWNERSHIP.md`](OWNERSHIP.md) (owner-approved 2026-12-17). In particular:

- **Frame/thumbnail/probe contracts**: `FrameExchange`, `VideoFrame`, `PixelFormat`
  (`lumina-backend-mpv/src/frame.rs`) and the thumbnail/probe request types
  (`thumbnail.rs`, `video_probe.rs`) currently live in `lumina-backend-mpv` and are imported
  directly by `lumina-ui`. Extracting them into `lumina-core` or a shared contract crate (or
  bridging them) is a planned Compass-owned contract-extraction step so non-mpv backends such as
  HarmonyOS `AVPlayer` can implement `PlaybackBackend`; they have not been moved yet.
- **Path/URI normalization**: `lumina-core` (`playlist.rs`) is the single source of truth for
  local `file://` encoding/decoding, and `lumina-platform::source_from_arg` shares those helpers.
  Windows drive paths are encoded as valid `file:///C:/...` URIs, `file://localhost/...` URIs
  decode locally, and UNC URIs use the canonical `file:////server/share/...` form that decodes to
  `\\server\share\...` under Windows semantics. Coverage includes the
  `encode_file_uri_emits_windows_drive_uri` and
  `source_from_arg_normalizes_windows_drive_and_unc_paths` Windows tests plus the
  host-independent `local_file_uri_path_for`/`windows_uri_helpers_handle_drive_unc_and_percent_encoding`
  assertions; Windows runtime device behavior remains unverified beyond these tests.
- **Phase 4 renderer/hwdec baseline**: Windows and macOS start on the shared software renderer
  with `hwdec=auto-safe`; EGL remains gated to Linux desktop. `HwDecMode::VideoToolbox`
  (`hwdec=videotoolbox-copy`) and the `PlaybackBackend::hwdec_capabilities` query are now part of
  the shared core contract; explicit `D3d11va`/OHOS capability modes remain later shared-contract
  items owned by Compass.
- **OHOS target `cfg` trap**: `aarch64-unknown-linux-ohos` reports `target_os = "linux"`,
  `target_env = "ohos"` and `target_family = "unix"`. `#[cfg(target_os = "linux")]` is therefore
  true on OHOS and `#[cfg(not(target_os = "linux"))]` stubs are not selected; shared Linux
  desktop gates must exclude `target_env = "ohos"` (or exclude OHOS from desktop workspace
  builds) and must not compile Linux desktop deps or `gpui_platform` Linux features for OHOS.
  Compass's C4-0 portability gating is merged on main: Linux-desktop-only target dependencies
  (`gpui_platform` `wayland`/`x11` features, EGL/OpenGL, D-Bus/MPRIS, X11 and Linux platform
  deps) and shared desktop modules/call sites in `lumina-app`, `lumina-backend-mpv`,
  `lumina-platform` and `lumina-ui` use `all(target_os = "linux", not(target_env = "ohos"))` or
  the negated fallback, while `lumina-platform` IPC compiles its shared protocol everywhere with
  the Unix transport behind `cfg(unix)`. Remaining plain `target_os = "linux"` checks in shared
  `engine/mod.rs` and `engine/commands.rs` (subtitle-font probe fast path and `/proc/self/fd`
  descriptor path) are a non-blocking cleanup item.

## Architecture notes

### Video presentation pipeline

1. `lumina-backend-mpv` runs libmpv on a dedicated thread (setting `LC_NUMERIC=C` before init).
2. Primary path: a headless EGL 1.5 context (`EGL_PLATFORM_SURFACELESS_MESA`, falling back to the
   default EGL display) is created on the engine thread. libmpv's OpenGL `RenderContext` renders
   decoded, hardware-decoded, scaled, tone-mapped and subtitle-composited frames into an offscreen
   FBO. Frames are read back asynchronously as BGRA through two pixel-pack buffers (PBOs) and
   published to a lock-light `FrameExchange` with buffer recycling.
3. Fallback path: when EGL/OpenGL is unavailable or `LUMINA_RENDERER=sw` is set, the engine uses
   `libmpv2-sys` with `MPV_RENDER_API_TYPE_SW` and forces opaque BGRA alpha.
4. `lumina-ui`'s `VideoCanvas` (a custom GPUI canvas element) converts new generations of
   `VideoFrame` into `Arc<RenderImage>` and paints them with `window.paint_image` using
   aspect-preserving contain fit. The previous image is always passed to `window.drop_image` so the
   GPUI sprite atlas never accumulates stale full-resolution textures.
5. Frame generation is event-driven from libmpv's render update callback. The UI pump checks a
   generation counter and calls `cx.notify()` only when a new frame or state change arrived, so a
   paused or idle player performs zero uploads.

### Export pipeline and output reservations

- `lumina-core/src/export.rs` builds ffmpeg export commands with `-progress pipe:1 -nostats` and
  parses `out_time_us`, `out_time_ms` and `progress=end` incrementally on a reader thread. Progress
  callbacks receive clamped `0.0..=1.0` fractions; the export modal polls them into a live
  percentage bar.
- Output ownership uses `ExportReservation` from `reserve_export_file_path` or
  `reserve_contact_sheet_file_path`. The reservation atomically creates an empty placeholder with
  `create_new`, retains the open `same-file` handle for its lifetime, and compares path handles
  after rejecting symlinks and non-empty or modified files before publication or cleanup.
  Ownership verification and the following unlink/rename are separate filesystem operations, so a
  concurrent replacement racing between verification and publication/cleanup remains a residual
  check-to-rename race.
- Subtitle burn-in is carried on `ExportRequest::burn_subtitle` (primary) and the additive,
  serde-defaulted `ExportRequest::burn_secondary_subtitle` (bilingual secondary) as `ExportSubtitle`
  values (`path`, `delay_secs`, optional libass-mapped `style` and `encoding`).
  `ExportSubtitleStyle` carries `override_ass` from `SubtitleConfig`: for `.ass`/`.ssa` paths,
  `force_style` is omitted when `override_ass = false` to preserve authored styles like the
  player's `sub-ass-override`, while SRT/VTT and `override_ass = true` keep the configured style
  mapping. `build_ffmpeg_args` emits the primary and optional secondary `subtitles` filters in
  order, wrapping equal non-zero delays in one shared pair of `setpts` filters (and isolating
  per-track delays otherwise) so cue timing stays in the original media timeline;
  style/encoding become escaped `force_style`/`charenc` filter options. Embedded text subtitle
  tracks are extracted by `extract_embedded_subtitle_for_export` /
  `extract_embedded_subtitle_for_export_with_format` (`EmbeddedSubtitleFormat::Srt` for plain
  text, `Ass` to keep ASS/SSA styling) using private temporary files owned by
  `ExtractedExportSubtitle` (removed on drop on success, error, timeout or cancellation) before
  burning those files; primary and secondary extraction guards stay alive for the whole export
  and clean up on early failure or cancellation. Embedded extraction never touches the reserved
  export output; `ExportReservation` remains the sole owner of the published clip path.
- Migration note: the public `export_file_path` and `contact_sheet_file_path` helpers were removed
  because they returned unowned empty placeholders that could leak and were incompatible with the
  raw noclobber runners. Use `reserve_export_file_path` with
  `run_ffmpeg_export_reserved_with_progress`, or `reserve_contact_sheet_file_path` with
  `run_contact_sheet_export_reserved`. Keep `run_ffmpeg_export`,
  `run_ffmpeg_export_with_progress`, `run_contact_sheet_export` and `compose_contact_sheet_png`
  for caller-selected paths; they publish with noclobber semantics and must not receive a reserved
  placeholder.

### Smart playlist queries

- Custom smart playlist rules live in `lumina-core::storage` (`custom_smart_playlists` plus the
  `custom_smart_playlist_folders` selection table since schema v12). Queries remain parameterized
  and evaluate tags against `media_tags` case-insensitively (`require_all_tags` / `excluded_tags`)
  and folder scope against `library_folder_items` memberships (`folder_scope` `any`/`all`), so
  nested/overlapping roots work without path parsing. Deleted or unknown folder ids retain their
  scope rows and simply match no stale memberships; deleting a playlist cascades its selection
  rows.

### Linux desktop integration

- **MPRIS2** (`org.mpris.MediaPlayer2.lumina_player`): PlaybackStatus, Metadata (title, artist,
  album and cached artwork URL encoded as a valid `file://` URI from `lofty` tags for audio and
  tag edits, length, file URL), Volume, Rate, LoopStatus, Shuffle, Seek, SetPosition, OpenUri and
  Quit.
- **Idle inhibit**: cookie-based `org.freedesktop.ScreenSaver` / `org.gnome.SessionManager` with
  `org.freedesktop.portal.Inhibit` fallback; acquired while playing with a loaded source and
  released on pause/stop/EOF.
- **Single instance**: secondary invocations forward paths/`--enqueue` to the primary instance over
  `$XDG_RUNTIME_DIR/lumina-player.sock` (or `$TMPDIR/lumina-player-<uid>/lumina-player.sock` in an
  owner-only `0700` directory when `XDG_RUNTIME_DIR` is unset; override with `LUMINA_SOCKET`) and
  exit. The lock file is opened with `O_NOFOLLOW` and verified as a current-user regular file
  without following symlinks, and client connections run on bounded worker threads so a stalled
  client cannot block the accept loop or shutdown. The request JSON carries optional startup-only
  `--hwdec`/`--software-render` flags with serde defaults for older peers; because a running
  instance cannot apply them, secondary invocations report a clear error instead of silently
  dropping those flags (and the primary rejects flagged requests defensively).
- **Dialogs**: `rfd` xdg-desktop-portal async file/folder/subtitle pickers (no GTK dependency).
- **Always on top**: on X11 (Xcb/Xlib) an EWMH `_NET_WM_STATE` ClientMessage toggles
  `_NET_WM_STATE_ABOVE` via `x11rb` + `raw-window-handle`. Wayland has no client-side
  always-on-top request: pressing `T`/the title-bar pin opens the compositor window menu and shows
  the hint "Wayland: use window menu or compositor rule to pin"; right-clicking the title bar also
  opens the window menu.

### Playback interaction details

- **Seek thumbnails**: `lumina-backend-mpv::thumbnail::ThumbnailService` lazily spawns an isolated
  paused libmpv software-render worker (`vo=libmpv`, `ao=null`, `aid=no`, `sid=no`, `hwdec=no`,
  `MPV_RENDER_API_TYPE_SW`), quantizes requests into `(duration / 240).clamp(1, 5)`-second buckets,
  coalesces rapid hover moves through a latest-request slot and caches up to 64 buckets per active
  local URI. `PlayerView` strictly releases every hover `RenderImage` through `window.drop_image`
  on replace/hide/shutdown.
- **Bookmarks & context menu**: bookmarks live in `lumina-core` `LibraryDb` and are refreshed on
  every track change; `PlayerView` renders amber seek-bar ticks, hover chapter/bookmark labels and
  a floating stage context menu clamped to `window.viewport_size()`.
- **Lyrics**: `lumina-core::lyrics` is pure Rust (`encoding_rs` GB18030 fallback), prefers sidecar
  `.lrc` files over embedded tags and feeds `audio_view`'s synchronized split view; the scroll
  handle auto-scrolls only when the active line index changes.
- **Config writes & credentials**: `Config::save_to` validates profile names (non-empty and
  Unicode case-insensitive unique) before writing. Legacy config files are normalized on load
  (blank names and later duplicate names are dropped with warnings while the first profile for
  each name is kept) so existing files remain loadable with persistence enabled. Writes publish
  via a same-directory temp file opened owner-only (`0600` on Unix) and atomic rename while
  preserving symlinks; the final file is always `0600` on Unix. Invalid/unreadable existing
  configs are never overwritten. Credentials
  forwarded to yt-dlp (proxy, User-Agent, Referer, custom headers) are written to a private
  temporary config file referenced via `--config-locations`, never argv or `ytdl-raw-options`, and
  are never logged.

## Multi-platform roadmap (Phase 2+)

| Platform | UI layer | Playback backend | Video presentation | System integration | Package |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Windows** | reuse `lumina-ui` (GPUI DirectX 11) | reuse `lumina-backend-mpv` (`hwdec=d3d11va-copy`) | WGL/ANGLE FBO+PBO → `RenderImage` | SMTC + `SetThreadExecutionState` + named-pipe IPC | `.msi` / NSIS / winget |
| **macOS** | reuse `lumina-ui` (GPUI Metal) | reuse `lumina-backend-mpv` (`hwdec=videotoolbox`) | `CVPixelBuffer` → `gpui::surface()` zero-copy | `MPNowPlayingInfoCenter` + `IOPMAssertion` + NSDistributedNotification | `.app` + `.dmg` (universal) |
| **HarmonyOS NEXT** | native **ArkUI (ArkTS)** shell | system `AVPlayer` (or FFmpeg NDK) implementing `PlaybackBackend` | native `XComponent` surface zero-copy | `@ohos.multimedia.avsession` | `.hap` / `.app` (DevEco) |

`lumina-core` is already free of desktop-only dependencies and exposes its DTO/state API through
`napi-ohos` (NAPI) to ArkTS for `aarch64-unknown-linux-ohos`. Because that target reports
`target_os = "linux"` with `target_env = "ohos"`, shared Linux desktop code and target deps must
gate on `not(target_env = "ohos")` (or OHOS must be excluded from desktop workspace builds);
Compass's merged C4-0 gating applies that predicate across the shared crates. See
[`docs/OWNERSHIP.md`](OWNERSHIP.md).
