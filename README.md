# Lumina Player

A fast, native cross-platform media player built with **Rust**, **GPUI 0.3** and **libmpv**.
Phase 1 delivers a complete Linux MVP (Wayland + X11) with hardware decoding, a modern
IINA-style interface, MPRIS2 desktop integration and all four Linux package formats, while the
architecture is layered from day one for Windows, macOS and HarmonyOS NEXT.

- **App name / binary**: `Lumina Player` / `lumina-player`
- **App ID**: `io.github.lumina-player.LuminaPlayer`
- **License**: Apache-2.0 (dynamically linking LGPL-2.1 `libmpv.so.2` for clean license compliance)

## Features

- **GPU video pipeline**: headless EGL + OpenGL FBO rendering with asynchronous double-buffered
  PBO readback (`Arc<gpui::RenderImage>` + `window.paint_image`, strict `window.drop_image`
  cleanup), automatic `MPV_RENDER_API_TYPE_SW` software fallback.
- **Hardware decoding**: `auto-safe`, VA-API, NVDEC, Vulkan Video and software-only modes with live
  switching from the clickable title-bar `SW` / `HW NVDEC` / `HW VA-API` badge or the Settings
  panel. Event-driven frame refresh: no rendering, uploads or redraws while paused, idle or
  playing audio-only media.
- **Subtitles**: automatic external subtitle discovery (`sub-auto=fuzzy`), `uchardet` codepage
  detection for UTF-8 / GB18030 / GBK / Big5 / Shift-JIS, CJK fallback font selection, ASS/SSA
  rendering on the GPU, **dual subtitles** (`sid` + `secondary-sid`), delay adjustment, live
  scale (`Shift+G` / `Shift+F`) and vertical position controls in the Subtitles menu, and manual
  external subtitle loading. Subtitle font, sizes, codepage, auto-load, text color swatches,
  outline border size, background box opacity, scale, vertical position, bold weight and ASS style
  override are configurable live in Settings → Subtitles.
- **In-app Settings & shortcuts**: dark modal Settings panel (`Ctrl+,` or the title-bar gear) for
  playback, subtitle and shortcut preferences with live key-chord validation and immediate
  keybinding hot-reload. Runtime changes to volume, hardware decoding, repeat/shuffle mode and
  non-fullscreen window size persist to `config.toml`; ad-hoc speed changes never overwrite the
  configured default speed.
- **Saved playlists & M3U/M3U8**: a **Saved** sidebar tab for creating/renaming/deleting named
  playlists, saving the queue, adding the current item, loading/removing entries, plus `.m3u` /
  `.m3u8` import (dialog and drag-and-drop) and export with `#EXTM3U` / `#EXTINF` metadata.
- **Network streams**: **Open URL** modal (`Ctrl+U`, Welcome screen and Playlist sidebar) with
  Play Now and Enqueue, mpv stream cache defaults, and a centered buffering pill driven by libmpv
  `paused-for-cache` / `cache-buffering-state`.
- **Audio**: pitch-preserving `0.25x–4.0x` speed (`audio-pitch-correction=yes`, `scaletempo2`),
  live audio track switching, **audio output device switching** (enumerated live from libmpv
  `audio-device-list` with manual refresh), **loudness normalization** (`Off`, `Dynamic` via
  `dynaudnorm`, `EBU R128` via `loudnorm` on an independent `@lumina_norm` filter chain), audio
  delay adjustment, a session-persistent 10-band equalizer (`@lumina_eq`) with presets (`Flat`,
  `Bass Boost`, `Vocal`, `Treble`, `Cinema`, `Rock`, `Classical`, `Electronic`, `Custom`) and
  custom EQ presets, and an audio-only "now playing"
  view with `lofty` tags, embedded album artwork, gradient backdrop and spec badges
  (`FLAC · 96kHz · 24-bit · Stereo`).
- **Playback UX**: borderless dark IINA-style HUD that auto-hides after 2.5 s, progress and volume
  sliders, speed / audio / video / chapter / dual-subtitle menus, OSD feedback, drag-and-drop,
  custom title bar with window controls, pin-to-top toggle, edge resize handles, and a
  `StatsOverlay` (`I`) with codec, pixel format, hwdec, FPS, dropped frames, renderer and audio
  diagnostics.
- **Seek-bar hover preview & thumbnails**: hovering the seek bar shows a floating preview card
  with timestamp, active chapter and nearest bookmark; for local videos a lazy isolated headless
  `libmpv` software worker decodes compact `200×112` BGRA thumbnails with request coalescing and a
  64-entry per-file LRU cache. Network streams and audio show the timestamp/chapter pill; toggle
  `seek_thumbnails` in Settings → Playback.
- **Timestamp bookmarks**: SQLite-persisted per-media bookmarks (schema v1 → v2 migration), amber
  markers on the seek bar, `Ctrl+D` quick add (auto-labelled from the active chapter), a `K`
  Bookmarks menu with jump/rename/delete and scrollable list, plus a label-rename modal.
- **Stage context menu**: right-clicking the video or audio stage opens an IINA-style floating
  menu with Transport, Open (including Load Lyrics for audio), Markers & Capture, Menus and
  Window & App sections, live shortcut hints and viewport-edge clamping; `Esc` or outside click
  dismisses it without toggling playback.
- **Playlist drag-and-drop & history search**: drag queue rows by the grip handle to reorder with
  a 2 px accent drop-edge highlight (up/down buttons remain as keyboard/filtered fallback), and
  filter the History tab live by title or URI.
- **Synchronized lyrics (LRC)**: sidecar `.lrc` discovery and `lofty` embedded lyrics with UTF-8,
  UTF-16 LE/BE and GB18030/GBK decoding, multi-timestamp lines, `[offset:]` adjustment and
  bilingual translation merging; the audio view shows a split album-art + scrolling lyrics pane
  with active-line highlighting, click-to-seek, `Y` toggle and manual `.lrc` loading. Online
  LRCLIB fetches never overwrite an existing local sidecar `.lrc` (they fall back to the lyrics
  cache), and stale fetch results are rejected before saving after a track switch.
- **Chapters & A-B loop**: container chapter parsing from libmpv `chapter-list`, subtle chapter
  tick marks on the seek bar, a scrollable chapter menu with timestamps and Prev/Next navigation,
  and a three-state A-B loop (`A → A–B → Clear`) with a translucent range highlight on the seek bar.
- **Screenshots**: subtitles-included (`S`) and video-only (`Shift+S`) captures to
  `~/Pictures/Lumina Player` (configurable directory and PNG/JPEG format in Settings), with a
  rendered-frame fallback when libmpv cannot write the file directly.
- **Frame stepping & advanced video controls**: frame-by-frame stepping while paused (`.` / `,`),
  per-file rotation, horizontal/vertical flip, aspect-ratio override, **zoom (`Ctrl+=` / `Ctrl+-` /
  `Ctrl+0`) and pan (`←`/`↑`/`↓`/`→` + Center)**, live **deinterlace** (`Off` / `Auto` / `On`,
  `D`), **HDR tone mapping** (`Auto` / `Clip` / `Hable` / `Reinhard` / `BT.2390` / `Spline` with
  `hdr-compute-peak=auto`), plus session-persistent color adjustments (brightness, contrast,
  saturation, gamma, hue).
- **Sleep timer (`Ctrl+T`)**: in-app countdown presets (`15m`, `30m`, `45m`, `60m`, `90m`, `120m`)
  and **End of File** mode (intercepting auto-advance at EOF), `+15m` extend and Cancel controls,
  selectable expiry action (**Pause Playback** or **Quit App**), amber countdown pill in the title
  bar, HUD button and stage context menu entry.
- **Enhanced diagnostics & playback insights**: the `I` overlay adds Color/HDR transfer tagging
  (`pq` / `hlg`), active Deinterlace & HDR Tone Mapping, active Audio Output Device, Stream Cache
  duration and active Sleep Timer status. SQLite schema v4 tracks continuous watch time (filtering
  out seeks) and powers **Settings → Stats** with summary cards (Total Watch Time, Total Plays,
  Unique Items, Library Video/Audio counts, Favorites, Bookmarks), a clickable **Top 5 Most
  Played** list, and **Reset Watch Stats** with inline confirmation.
- **GLSL shader pipeline & video enhancement**: live **Debanding** (`Shift+D`) and **Motion
  Interpolation** (`video-sync=display-resample` + `tscale=oversample`) toggles in the Video menu
  and Settings → Playback; an ordered **GLSL shader stack** (`.glsl` / `.hook`) applied safely via
  `change-list glsl-shaders clr/append` with missing-file warnings, active shader count badge,
  saved shader preset pills, a **Save Shader Preset** dialog, directory import/rescan and a full
  shader manager (Move Up/Down, Remove, Clear All, discovered checklist, Apply/Delete presets) in
  Settings → Playback; software-renderer OSD hint when shaders are enabled without GPU rendering.
- **Smart chapter skipping**: case-insensitive intro/outro classification (English phrases, short
  ASCII word-boundary markers such as `OP1`/`ED 2` without false positives on `Stop`/`Red`/
  `Opened`, and CJK patterns `片头`/`片尾`/`主题曲`/`下集预告`); `Prompt` (default), `Auto-Skip`
  and `Off` modes, per-file auto-skip/dismiss tracking that prevents seek-back loops, editable
  comma-separated pattern lists in Settings → Playback, a bottom-right floating **Skip Intro /
  Skip Outro** pill with chapter title, `G` hint and `×` dismiss, and `G` / context-menu actions.
- **Subtitle visibility, cue navigation & preferred languages**: `U` toggles `sub-visibility`,
  `Ctrl+Left` / `Ctrl+Right` step `sub-seek` to the previous/next subtitle cue, Subtitles menu
  buttons, and `alang` / `slang` preferred-language lists (`ja,zh,en` / `zh,chs,chi,sc,en`)
  configurable in Settings → Playback / Subtitles and persisted live to `config.toml`.
- **Media Info Inspector (`Ctrl+I`)**: scrollable categorized modal with General (title, path/URI,
  container format, human-readable file size including local `fs::metadata` fallback, duration,
  favorite), Video (codec, resolution, pixel format, FPS, bitrate, color/HDR, hwdec, renderer,
  debanding, interpolation, active shaders), Audio (codec, sample rate, channels, bitrate, device,
  normalization, tags) and Tracks & Structure (all tracks, chapter/bookmark counts), plus
  **Copy Info** to clipboard with OSD feedback and a plain-text report formatter.
- **Queue & library power tools**: Playlist tab compact toolbar under the filter with `A–Z`,
  `Z–A`, `Duration`, `Reverse` and `Deduplicate` (OSD count feedback); all operations preserve the
  current cursor and persist to SQLite. Library tab adds `Name`, `Recent`, `Duration` sort pills
  and a matched-count badge alongside the All/Video/Audio filters, backed by allowlisted SQL
  `ORDER BY` clauses.
- **Audio visualizer & dynamic backdrop**: a pure-Rust inline radix-2 FFT turns decoupled PCM
  analysis into 32 smoothed logarithmic spectrum bands and 64 waveform samples for the audio-only
  view, rendered as Spectrum Bars or Waveform on a GPUI canvas using the active accent and
  cover-art colors; analysis and redraws idle completely when paused, stopped or playing video.
  Cover artwork also drives a contrast-safe dominant/secondary gradient backdrop (toggle
  `dynamic_audio_backdrop` and `visualizer_mode` under `[appearance]`).
- **Artist & Album library groups**: the Library sidebar tab gains an `Items / Artists / Albums`
  grouping pill bar that groups indexed audio by artist or album (with localized Unknown
  Artist/Album buckets), inline expansion and per-group Play All / Enqueue All actions.
- **Audio metadata editor**: Edit Tags modal reachable from the audio view, the stage context menu
  for local audio and Library audio rows; edits title/artist/album/year/track number and replaces
  embedded front-cover art (preserving other embedded pictures such as back covers or artist
  photos) via an `rfd` image picker, saves asynchronously with `lofty`, and refreshes the audio
  view artwork/backdrop, URL-encoded MPRIS2 artwork cache URL and matching SQLite `library_items`
  row with OSD feedback. Audio view metadata/artwork/lyrics loading runs off the UI thread and
  discards stale results while preserving in-flight tag edits.
- **Shortcut hardening**: Settings → Shortcuts shows all 64 actions with live chord validation,
  bounded chord interning (max 512 entries, `<= 64` printable ASCII chars) and duplicate-chord
  conflict badges; `find_duplicate_chords` reports conflicts.
- **Always on top**: EWMH `_NET_WM_STATE_ABOVE` pin toggle on X11 (`T` or the title-bar pin);
  on Wayland the compositor window menu is opened with an OSD hint for compositor-managed pinning.
- **Library**: playlists with repeat/shuffle modes, sibling media auto-scan, external subtitle
  discovery, SQLite (bundled) history and resume positions saved every 5 seconds plus on
  pause/switch/exit. Resume is ignored within the first 5 s or last 10 s of a file.
- **Desktop integration**: MPRIS2 (`org.mpris.MediaPlayer2.lumina_player`) bidirectional media
  controls and metadata including cached embedded audio artwork via `mpris:artUrl`, idle/screen-saver
  inhibition released on pause/stop, single-instance Unix-socket IPC, xdg-desktop-portal file
  dialogs, `.desktop` MIME associations, SVG icon and AppStream metadata.
- **UI polish**: scrollable HUD popup menus for large audio/subtitle track lists, buffering
  indicator, modal focus isolation so typing in inputs never triggers playback shortcuts, and
  reliable drag-and-drop of media + external subtitles together.
- **Mini Player (`Ctrl+M`)**: video mode shrinks to a `420px`-wide always-on-top-friendly window
  (height derived from the video aspect ratio, clamped `180–320px`) with an auto-hiding translucent
  top strip (drag, pin, expand, close) and compact bottom transport bar with a clickable seek bar;
  audio mode shows an always-visible `400×124px` card with artwork/disc placeholder, title/artist,
  favorite toggle, transport controls, seek bar and drag/pin/expand/close controls. Restores the
  previous window size, sidebar and X11 pin state on exit; shutdown guard persists the pre-mini
  normal window size. Window minimum size relaxed to `320×120` (normal restored sizes still clamp
  to `720–3840 × 440–2160`).
- **Streaming & network settings**: Settings → Network tab with yt-dlp detection badge, enable
  switch, custom binary path, quality presets (`Best` / `Max 1080p` / `Max 720p` / `Max 480p` /
  `AudioOnly`), proxy URL, User-Agent, Referer, custom HTTP headers (`Key: Value`, newline or `;`
  separated), cache size (`32/64/128/256/512 MiB`) and readahead (`15/30/60/120s`) presets. Changes
  are validated, saved to `config.toml` and applied live to libmpv. Open URL modal adds a quality
  selector and an async **Resolve Playlist (yt-dlp)** button (background executor, bounded timeout,
  flat-playlist resolution into titled/duration queue items with OSD feedback). Direct
  HTTP/HTTPS/HLS/RTSP/RTMP URLs continue to work without yt-dlp installed. Sensitive headers and
  proxy URLs are never logged.
- **Internationalization & appearance**: English / 简体中文 (`Follow System` checks `LC_ALL`,
  `LC_MESSAGES`, `LANG` for `zh*`), immediate language switching including refreshed input
  placeholders, System/Dark/Light theme mode, six accent colours (`Sky`, `Violet`, `Emerald`,
  `Amber`, `Rose`, `Coral`), HUD opacity presets (`60/75/85/95%`), HUD auto-hide presets
  (`1.5/2.5/4.0/6.0s`) and Mini Player always-on-top switch. A compile-time-checked typed catalog
  (`lumina-ui::i18n`) covers title bar, welcome, HUD, all eight popup menus, context menu,
  diagnostics, buffering, Mini Player, all five sidebar tabs, all modals and all 64 shortcut
  action labels.
- **Local media library, favorites & global search**: SQLite schema v3 adds `library_folders`,
  `library_items` and `favorites` with automatic v1/v2 → v3 migrations. Library tab (sidebar
  widened to `344px`) adds folders via the portal picker, scans recursively asynchronously
  (max depth 16, hidden files and directories skipped, canonical symlink-cycle protection,
  incremental audio fingerprints skipping unchanged `lofty` parsing, and atomic failure reporting
  so partial directory/traversal/metadata errors never prune indexed items), rescans with a
  scanning indicator, filters by `All` / `Video` / `Audio` and search, and offers Play / Enqueue /
  Favorite actions. Watched/tag filters are applied in SQL before pagination and `Load more`
  exposes matches past the first 500 rows. Nested or overlapping library roots share item
  memberships and folder counts on scans/removals and watcher rescans. Recently-added ordering is
  tied to first-seen `added_at` rather than rescan timestamps. Favorites tab adds Play All (all
  favorites, not capped at 500), search and Play / Enqueue / Unfavorite rows. Saved playlists
  report duplicate creates instead of claiming success, and Save Queue requires explicit
  overwrite confirmation before replacing an existing named playlist. Quick favorite toggle
  (`H`, title bar, audio view, audio Mini Player, context menu) syncs `PlayerSnapshot::is_favorite`.
  Global Search (`Ctrl+F`, title bar or context menu) merges active queue, library, favorites,
  history and saved playlists with category chips and `Up`/`Down`/`Enter`/`Shift+Enter`/`Esc`
  keyboard navigation.
- **Video auto-crop & manual presets**: `VideoCropMode` (`Off`, `AutoDetect`, `2.35:1`, `16:9`,
  `4:3`, `Custom { w, h, x, y }`) applied through the labeled `@lumina_crop` libmpv filter so it
  composes cleanly with `@lumina_hflip`/`@lumina_vflip` and resets per file load. `AutoDetect`
  runs `cropdetect` and replaces it with the detected numeric crop once metadata arrives. Video
  menu chips plus `Shift+C` (`cycle_video_crop`) cycle the presets.
- **A-B clip / GIF / WebP exporter & contact sheets**: the Video menu and stage context menu open
  an Export Clip modal pre-filled from the active A-B loop or current position ±5 s. Formats:
  lossless `-c copy` MKV clip, audio-only MKA, animated GIF (`split` + `palettegen`/`paletteuse`),
  and animated WebP (`libwebp`). The optional `ffmpeg` CLI is auto-detected (with an optional
  `[export].ffmpeg_path`), exports run on GPUI's background executor with bounded timeout,
  cooperative cancel and OSD completion/error feedback, writing sanitized collision-free paths
  under `[export].directory`. Clips and contact sheets are written to temporary files and never
  replace an existing destination. Contact sheets (`3x3`, `4x4`, `5x5`) sample evenly spaced frames
  with ffmpeg and composite a PNG with header info and per-tile timestamps via the `image` crate.
- **Local danmaku overlay**: parses Bilibili XML (`<d p="time,mode,size,color,...">text</d>`)
  and simple JSON arrays/objects with UTF-8/GB18030 decoding and XML entity unescaping; auto-loads
  sidecar `<video-stem>.xml` when enabled, supports a manual picker and drag-and-drop `.xml`, and
  renders smooth GPUI text with deterministic anti-overlap lane assignment for right-to-left
  scrolling and top/bottom fixed comments. Persisted `[danmaku]` settings cover opacity
  (`0.2..=1.0`), font scale, screen region (`TopThird`/`Half`/`Full`), scroll duration and a
  case-insensitive keyword blocklist; controls live in Settings → Subtitles, the Subtitles/Video
  menus and `Shift+N` (`toggle_danmaku`). Disabled, empty or paused overlays do zero work.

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
├── assets/                   # SVG icon, .desktop entry, AppStream metainfo
├── packaging/                # Arch PKGBUILD, AppImage script, packaging orchestrator, Docker
├── .github/workflows/        # Cross-distribution release matrix
└── Cargo.toml                # Workspace, pinned dependencies, release LTO/strip profile
```

### Layering & cross-platform boundary

```text
GPUI desktop shell (lumina-ui)  ──►  lumina-core (PlaybackBackend trait, state, storage, config)
        │                                   ▲
        └── lumina-app / lumina-platform    │
                                             │
lumina-backend-mpv (libmpv) ────────────────┘          Future HarmonyOS NEXT:
                                                       ArkUI + AVPlayer bridged through
                                                       ohos-rs (NAPI) to the same lumina-core
```

`lumina-core` has **zero dependencies** on GPUI, libmpv, D-Bus, X11 or Wayland. Media inputs are
represented as `MediaSource` (`LocalPath` / `Uri` / `FileDescriptor`) and commands/events are plain
serializable DTOs, so future Windows/macOS/HarmonyOS NEXT ports implement `PlaybackBackend` and
reuse the state machine, playlist, SQLite storage, metadata and configuration unchanged.

## Building and running (Linux)

System requirements (Arch package names): `mpv` (for `libmpv.so.2`), `vulkan-icd-loader`, `wayland`,
`libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `expat`; build tools `rust` (1.95+, tested with
1.100), `cargo`, `pkg-config`/`clang` as required by GPUI's dependencies.

```bash
cargo build --release
./target/release/lumina-player [MEDIA...]       # or cargo run --release -- [MEDIA...]
```

Linux prerequisites on Arch / Debian / Fedora:

```bash
# Arch
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig freetype2 expat
# Debian/Ubuntu (build)
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora (build)
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

### CLI

```text
lumina-player [OPTIONS] [MEDIA]...

Arguments:
  [MEDIA]...              Media files, folders or URLs to open

Options:
      --enqueue           Append media to the existing queue instead of replacing it
      --hwdec <MODE>      Hardware decoding mode: auto-safe, vaapi, nvdec, vulkan, off
      --software-render   Force the software video renderer (same as LUMINA_RENDERER=sw)
  -h, --help              Print help
  -V, --version           Print version
```

Environment variables:

| Variable | Purpose |
| :--- | :--- |
| `LUMINA_RENDERER=sw` | Force the libmpv software renderer instead of headless EGL/OpenGL |
| `LUMINA_CONFIG_DIR` / `LUMINA_DATA_DIR` | Override config / data directories (portable or test runs) |
| `LUMINA_SOCKET` | Override the single-instance IPC socket path |
| `LUMINA_NO_IPC=1` | Disable single-instance forwarding (debug / tests) |
| `RUST_LOG` | `tracing` filter (default: `warn` + info for Lumina crates) |

## Keybindings

| Key | Action |
| :--- | :--- |
| `Space` | Play / pause |
| `Left` / `Right` | Seek -5 s / +5 s |
| `Shift+Left` / `Shift+Right` | Seek -30 s / +30 s |
| `Up` / `Down`, mouse wheel | Volume +5% / -5% |
| `M` | Mute / unmute |
| `F` or double-click video | Toggle fullscreen |
| `Esc` | Exit fullscreen (or close menu / sidebar / stats) |
| `[` / `]` | Speed -0.25x / +0.25x (0.25x–4.0x) |
| `Backspace` | Reset speed to 1.0x |
| `V` | Cycle primary subtitle (Off → tracks) |
| `Shift+V` | Cycle secondary (bilingual) subtitle |
| `A` | Cycle audio track |
| `Z` / `X` | Subtitle delay -0.1 s / +0.1 s |
| `I` | Toggle media / hardware diagnostics overlay |
| `L` | Toggle playlist / library / favorites / saved / history sidebar |
| `Ctrl+O` | Open file dialog |
| `Ctrl+U` | Open URL / network stream |
| `Ctrl+,` | Open Settings panel |
| `N` / `P` | Next / previous item |
| `PageUp` / `PageDown` | Previous / next chapter |
| `B` / `Shift+B` | Cycle A-B loop (`A → A–B → Clear`) / clear A-B loop |
| `S` / `Shift+S` | Screenshot with subtitles / video-only screenshot |
| `.` / `,` | Step one frame forward / backward (when paused on video) |
| `Shift+Z` / `Shift+X` | Audio delay -0.05 s / +0.05 s |
| `R` | Rotate video 90° |
| `T` | Toggle always-on-top (X11; opens compositor menu on Wayland) |
| `Ctrl+D` | Add timestamp bookmark at current position |
| `K` | Toggle bookmarks menu |
| `Y` | Toggle synchronized lyrics in the audio view |
| `Ctrl+M` | Toggle Mini Player (`Esc` exits when no menu/modal is open) |
| `Ctrl+F` | Open Global Search (queue / library / favorites / history / saved playlists) |
| `H` | Toggle favorite for the currently loaded media |
| `Ctrl+=` / `Ctrl+-` | Video zoom in / out |
| `Ctrl+0` | Reset video zoom to 100% |
| `D` | Cycle deinterlace mode (`Off` → `Auto` → `On`) |
| `Shift+G` / `Shift+F` | Subtitle scale up / down |
| `Ctrl+T` | Toggle Sleep Timer menu |
| `U` | Toggle subtitle visibility (`sub-visibility`) |
| `Ctrl+Left` / `Ctrl+Right` | Previous / next subtitle cue (`sub-seek`) |
| `Shift+D` | Toggle debanding |
| `Ctrl+I` | Open Media Info inspector |
| `G` | Skip active intro/outro chapter (or explicit current match) |
| `Shift+C` | Cycle video crop (`Off` → `Auto` → `2.35:1` → `16:9` → `4:3`) |
| `Shift+N` | Toggle local danmaku overlay |
| `Ctrl+Q` | Quit |

Single left-click on the video/audio stage toggles playback and double-click toggles fullscreen
without toggling playback; right-click opens the stage context menu. Hovering the seek bar previews the timestamp, chapter,
nearest bookmark and a decoded thumbnail for local videos; lyrics lines are clickable to seek.
Playlist rows reorder by dragging the grip handle. All shortcuts can be overridden under
`[keybindings]` in the configuration file.

## Configuration & data

- Config: `$XDG_CONFIG_HOME/lumina-player/config.toml` (or `$LUMINA_CONFIG_DIR/config.toml`)
  - Saves are atomic (same-directory temp file + rename), preserve existing file permissions and
    follow symlinks without replacing them. If the existing config is invalid or unreadable, the
    app runs with in-memory defaults and never overwrites that file on autosave or exit.
- Data: `$XDG_DATA_HOME/lumina-player/library.db` (or `$LUMINA_DATA_DIR/library.db`)

```toml
hwdec = "auto-safe"         # auto-safe | vaapi | nvdec | vulkan | off
volume = 100.0
speed = 1.0
resume_playback = true
seek_thumbnails = true      # decoded preview thumbnails when hovering the seek bar
default_repeat_mode = "off" # off | repeat_one | repeat_all | shuffle
window_width = 1280         # last non-fullscreen logical size (optional)
window_height = 760

[subtitles]
font = "Noto Sans CJK SC"
font_size = 42.0
secondary_font_size = 32.0
codepage = "uchardet"
delay_step = 0.1
auto_load = true
scale = 1.0                 # clamped 0.5..=2.5
pos = 100                   # vertical position 0..=100
color = "#FFFFFF"           # #RRGGBB or #AARRGGBB
border_size = 2.5           # clamped 0.0..=6.0
border_color = "#CC000000"
bg_opacity = 0.0            # clamped 0.0..=0.85
bold = false
override_ass = false
preferred_languages = ""    # slang preference, e.g. "zh,chs,chi,sc,en"

[video]
deinterlace = "off"         # off | auto | on
tone_mapping = "auto"       # auto | clip | hable | reinhard | bt2390 | spline
deband = false              # libmpv debanding filter
interpolation = false       # video-sync=display-resample + tscale=oversample
active_shaders = []         # ordered .glsl / .hook paths (validated & deduplicated)

[[video.shader_presets]]
name = "Anime"
shaders = ["/home/me/.config/lumina-player/shaders/denoise.glsl"]

[audio]
# output_device = "pipewire/..."  # optional; omitted uses auto
normalization = "off"       # off | dynamic | ebu_r128
preferred_languages = ""    # alang preference, e.g. "ja,zh,en"

[chapter_skip]
mode = "prompt"             # off | prompt | auto_skip
intro_patterns = ["op", "opening", "intro", "prologue", "片头", "片头曲", "主题曲"]
outro_patterns = ["ed", "ending", "outro", "credits", "preview", "next episode", "片尾", "片尾曲", "下集预告"]

[screenshots]
format = "png"              # png | jpeg
# directory = "/path/to/screenshots"  # optional; default ~/Pictures/Lumina Player

[export]
# directory = "/path/to/exports"      # optional; default ~/Videos/Lumina Player
# ffmpeg_path = "/usr/bin/ffmpeg"     # optional; auto-detected on PATH
contact_sheet_grid = "3x3"            # 3x3 | 4x4 | 5x5

[danmaku]
enabled = false
auto_discover = true        # sidecar <video-stem>.xml
opacity = 0.85              # clamped 0.2..=1.0
font_scale = 1.0            # clamped 0.5..=2.5
region = "half"             # top_third | half | full
scroll_duration_secs = 8.0  # clamped 2.0..=20.0
blocked_keywords = []       # case-insensitive substring blocklist

[appearance]
language = "system"         # system | en | zh_cn
theme_mode = "system"       # system | dark | light
accent_color = "sky"        # sky | violet | emerald | amber | rose | coral
hud_opacity = 0.85          # clamped 0.45..=0.98
hud_auto_hide_secs = 2.5    # clamped 1.0..=10.0
mini_player_always_on_top = true

[network]
ytdl_enabled = true
# ytdl_path = "/usr/bin/yt-dlp"
ytdl_quality = "best"       # best | max1080p | max720p | max480p | audio_only
# proxy = "http://127.0.0.1:8080"
# user_agent = "Lumina Player"
# referrer = "https://example.com"
cache_max_mib = 64          # clamped 16..=1024
readahead_secs = 30         # clamped 5..=600

[network.headers]
# Authorization = "Bearer ..."

[keybindings]
play_pause = "space"
open_url = "ctrl-u"
open_settings = "ctrl-,"
# ... any action from the keybindings table
```

Existing configuration files without the new `seek_thumbnails`, `default_repeat_mode`,
`window_width`, `window_height`, `[video]` (including `deband`, `interpolation`,
`active_shaders`, `[[video.shader_presets]]`), `[audio]` (`preferred_languages`), `[screenshots]`,
`[export]`, `[danmaku]`, `[appearance]`, `[network]`, `[chapter_skip]` or extended `[subtitles]`
fields (including `preferred_languages`) load with defaults, and out-of-range numeric values are
clamped on load. All 64 default keybindings are merged with user overrides. User GLSL shaders live in
`$XDG_CONFIG_HOME/lumina-player/shaders` (`.glsl` / `.hook`, discovered deterministically).
Screenshots default
to `~/Pictures/Lumina Player` via the platform Pictures directory, falling back to
`$XDG_DATA_HOME/lumina-player/screenshots`; filenames are sanitized and collision-free
(`<title>-<timestamp>.<ext>`). Embedded audio artwork is cached under
`$XDG_DATA_HOME/lumina-player/artwork-cache/` (64 most recent files) for MPRIS2 `mpris:artUrl`.

`library.db` (schema v8) stores `playback_history` (resume position, preferred tracks, play
count, watched state and accumulated `total_watch_secs`), `playlists` / `playlist_items` (saved
queue and user playlists with CUE range boundaries), `bookmarks` (per-media timestamp bookmarks
with optional segment ranges/notes), `library_folders` (`id`, `path` unique, `added_at`,
`last_scanned_at`), `library_items` (`folder_id`, `uri` unique, title/artist/album, `media_kind`,
duration, file size/modified fingerprints, `scanned_at`, first-seen `added_at`, indexed by folder
and `(media_kind, title)`), `library_folder_items` (many-to-many memberships for nested/overlapping
roots, idempotently backfilled from older databases), `media_tags`, `favorites` (`uri` primary
key, title, `media_kind`, `added_at`, indexed newest-first) and app state. Existing v1–v7
databases migrate automatically to v8 without data loss.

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

### Linux desktop integration

- **MPRIS2** (`org.mpris.MediaPlayer2.lumina_player`): PlaybackStatus, Metadata (title, artist,
  album and cached artwork URL encoded as a valid `file://` URI from `lofty` tags for audio and
  tag edits, length, file URL), Volume, Rate, LoopStatus, Shuffle, Seek, SetPosition, OpenUri and
  Quit.
- **Idle inhibit**: cookie-based `org.freedesktop.ScreenSaver` / `org.gnome.SessionManager` with
  `org.freedesktop.portal.Inhibit` fallback; acquired while playing with a loaded source and
  released on pause/stop/EOF.
- **Single instance**: secondary invocations forward paths/`--enqueue` to the primary instance over
  `$XDG_RUNTIME_DIR/lumina-player.sock` and exit.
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

## Packaging (four Linux formats)

All four packages are produced by one command:

```bash
# one-time tools (user level)
cargo install cargo-deb cargo-generate-rpm

./packaging/scripts/package-all-linux.sh
```

Artifacts land in `dist/` together with `SHA256SUMS`:

On Arch Linux, install `dpkg` for package verification. The script selects
`cargo deb --variant arch` with explicit dependencies for `libmpv.so.2` because
Arch lacks Debian package ownership records. It verifies the packaged dependency
against the executable's SONAME. For Ubuntu builds use the default variant.

| Format | Tool / metadata | Artifact | Dependency strategy |
| :--- | :--- | :--- | :--- |
| `.pacman` | `packaging/arch/PKGBUILD` + `makepkg` | `lumina-player-<ver>-1-x86_64.pkg.tar.zst` | `mpv`, `vulkan-icd-loader`, `wayland`, `libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `expat` |
| `.deb` | `[package.metadata.deb]` + `cargo deb` + `debian/postinst` / `postrm` | `lumina-player_<ver>-1_amd64.deb` | `$auto` via `dpkg-shlibdeps` from the built binary: the libmpv package matches the linked SONAME (`libmpv1` on Ubuntu 22.04, `libmpv2` on Ubuntu 24.04), plus `libvulkan1`, `libwayland-client0`, `libxcb1`, `libxkbcommon0`, `libfontconfig1`, ... |
| `.rpm` | `[package.metadata.generate-rpm]` + `cargo generate-rpm` | `lumina-player-<ver>-1.x86_64.rpm` | `mpv-libs`, `vulkan-loader`, `libwayland-client`, `libxkbcommon`, `libxkbcommon-x11`, `fontconfig`, `freetype`, `expat` |
| `.AppImage` | `packaging/appimage/build-appimage.sh` (`patchelf` + `appimagetool`) | `Lumina_Player-<ver>-x86_64.AppImage` | Bundles `libmpv.so.2` + non-core codec libs; **never** bundles glibc, `libGL`, `libEGL`, `libvulkan`, `libva`, `libdrm`, display-server, audio-server or font-stack host libraries |

### Verifying the artifacts

```bash
# .pacman contents
tar --zstd -tf dist/lumina-player-*.pkg.tar.zst

# .deb metadata + files
dpkg-deb -I dist/lumina-player_*.deb && dpkg-deb -c dist/lumina-player_*.deb

# .rpm metadata (Docker/Fedora)
docker run --rm -v "$PWD/dist:/dist:ro" fedora:latest rpm -qip /dist/lumina-player-*.rpm

# .AppImage version + bundled-library audit
dist/Lumina_Player-*.AppImage --appimage-extract-and-run --version
# extract and check that usr/lib/lumina-player contains libmpv.so.2 but none of
# libc.so / libGL / libEGL / libvulkan / libva / libdrm
./packaging/docker/verify-packages.sh dist     # runs all of the above checks

# checksums
(cd dist && sha256sum -c SHA256SUMS)
```

### glibc compatibility & CI

A binary built on Arch Linux's rolling glibc is intended for local verification and Arch-based
systems. For distribution to other distributions, the GitHub Actions workflow
`.github/workflows/release-linux.yml` builds:

- `.deb` and a high-compatibility `.AppImage` on **Ubuntu 22.04 and 24.04** runners,
- `.rpm` inside a **Fedora** container (matching Fedora package names),
- `.pacman` inside an **Arch Linux** container via `makepkg`,

and verifies each artifact in its target environment before uploading (and attaching to a GitHub
Release for `v*` tags). `packaging/docker/` provides matching Ubuntu/Fedora builder images and a
`verify-packages.sh` helper for local use.

### License compliance

Lumina Player is Apache-2.0. The `.deb`, `.rpm` and `.pacman` packages dynamically link the
distribution's `libmpv` shared library (`libmpv.so.2`, or `libmpv.so.1` on Ubuntu 22.04; Ubuntu
`.deb` dependencies are generated by `dpkg-shlibdeps` to match the actual ABI) under
LGPL-2.1-or-later. The AppImage bundles `libmpv.so.2` and its non-core codec dependencies as
separate shared libraries under `usr/lib/lumina-player` together with license notices
(`usr/share/doc/lumina-player/THIRD-PARTY.md`).

## Multi-platform roadmap (Phase 2+)

| Platform | UI layer | Playback backend | Video presentation | System integration | Package |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Windows** | reuse `lumina-ui` (GPUI DirectX 11) | reuse `lumina-backend-mpv` (`hwdec=d3d11va-copy`) | WGL/ANGLE FBO+PBO → `RenderImage` | SMTC + `SetThreadExecutionState` + named-pipe IPC | `.msi` / NSIS / winget |
| **macOS** | reuse `lumina-ui` (GPUI Metal) | reuse `lumina-backend-mpv` (`hwdec=videotoolbox`) | `CVPixelBuffer` → `gpui::surface()` zero-copy | `MPNowPlayingInfoCenter` + `IOPMAssertion` + NSDistributedNotification | `.app` + `.dmg` (universal) |
| **HarmonyOS NEXT** | native **ArkUI (ArkTS)** shell | system `AVPlayer` (or FFmpeg NDK) implementing `PlaybackBackend` | native `XComponent` surface zero-copy | `@ohos.multimedia.avsession` | `.hap` / `.app` (DevEco) |

`lumina-core` is already free of desktop-only dependencies and ready to compile for
`aarch64-unknown-linux-ohos`, exposing its DTO/state API through `ohos-rs` (NAPI) to ArkTS.

## Testing & checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
```

The Ubuntu 24.04 CI job installs `rustfmt` + `clippy` and runs the same formatting and clippy
gates before building release artifacts.

- `lumina-core` (307 unit tests): unit tests covering state machine, auto-advance, resume
  boundaries, storage upserts, queue persistence, v1/v2/v3 → v4 migrations, watch-time
  accumulation/seek filtering, `playback_stats` / `reset_watch_stats`, library folder
  sync/cascade, favorites CRUD, cross-table search, global search merging, `is_favorite` sync,
  appearance/network/video/audio/extended subtitle config persistence and clamping (including
  Phase 1–5 legacy config defaults), Phase 6 chapter classification (EN/CJK + word-boundary
  false-positive guards), Prompt/Auto-Skip/dismiss/anti-loop state tests, shader stack CRUD and
  presets, queue sort/reverse/deduplicate cursor preservation, all five library sort orders,
  hex color normalization, sleep timer countdown / extend / cancel / Pause vs Quit expiry / EOF
  interception, yt-dlp JSON parsing/options/headers, metadata/artwork/embedded-lyrics extraction,
  LRC parsing, playlist/discovery, config parsing including all 64 keybindings, chapters, A-B
  loop, bookmarks, video transforms (zoom/pan/rotate/flip/aspect), deinterlace/HDR tone mapping,
  color adjustments, audio delay/10-band EQ/devices/normalization and screenshot paths, video crop
  mode cycle/sanitization, export argv/filename sanitization, contact-sheet grid/timestamp math
  and PNG composition, export collision handling, concurrent subtitle downloads, local file URI
  encoding, danmaku XML/JSON parsing, XML entity unescaping, GB18030 decoding,
  blocklist filtering and deterministic lane collision scheduling.
- `lumina-backend-mpv` (36 unit tests + 18 headless `ffmpeg`-generated integration tests):
  filter builders, crop filter generation, shader/option helpers, EGL/PBO GPU path, software
  fallback, resize, pause quiescence, seek, speed, volume/mute, resume offset, EOF, audio-only
  playback, invalid media, multi-chapter MKV chapter seeking, A-B loop, paused frame stepping,
  both screenshot modes, video zoom/pan/transforms/deinterlace/tone mapping/adjustments, crop
  filter rendering/composition with flips, async A-B clip/GIF/WebP export plus cancellation and
  contact-sheet generation on generated media, extended subtitle styling, audio delay/EQ +
  loudness normalization composition, `RefreshAudioDevices`, live `UpdateNetworkConfig`,
  thumbnail worker rendering/aspect/cache/shutdown, Phase 6 deband, interpolation, GLSL shader
  apply/clear + missing-file warning, subtitle visibility, subtitle cue seeking, preferred
  languages, `MediaStats::{file_format, file_size}`, and clean shutdown.
- `lumina-platform`: MPRIS mappings/metadata, IPC round-trip/conflict/stale-socket handling,
  inhibitor lifecycle, always-on-top outcomes.
- `lumina-ui` (63 unit tests): all 64 keybindings parse/match config and action labels, scoping,
  keymap overrides, bounded chord validation, duplicate-chord conflict detection, i18n catalog
  completeness in English and 简体中文, `Language::resolve_from_env`, all six accent palettes and
  HUD opacity clamping, Mini Player window sizing across aspect ratios, OSD expiry, aspect-ratio
  contain math, artwork decoding, context-menu clamping/size estimation and shortcut hint
  formatting, export time parsing, Media Info plain-text formatting (including local metadata
  file-size fallback), and transcript copy-all filtering, empty-query/all-cue output, no-match
  clipboard guard and multiline cue preservation.

### Manual verification checklist (Linux Wayland, e.g. niri/sway/GNOME)

1. **Video & hardware decoding**: play a 1080p/4K H.264/HEVC file; the title bar badge shows
   `HW NVDEC` (NVIDIA) or `HW VA-API` (Intel/AMD); press `I` and confirm codec, resolution,
   pixel format, active hwdec, FPS, dropped frames and renderer `EGL/OpenGL (FBO + double PBO)`.
2. **Frame orientation & subtitles**: subtitles and video are upright; a matching `.srt` / `.ass`
   file loads automatically (including GBK/UTF-8 Chinese subtitles); `V` / `Shift+V` cycle primary
   and secondary bilingual subtitles; `Z` / `X` adjust delay with OSD feedback.
3. **Memory stability**: play for several minutes, resize the window, toggle fullscreen and the
   sidebar repeatedly; process memory and GPU atlas usage stay flat (no stale `RenderImage`s).
4. **Pause/idle**: pause playback; frames stop updating (no continuous CPU/GPU uploads) and the
   HUD auto-hides 2.5 s after the pointer rests; any key or mouse motion brings it back.
5. **Audio view**: open a tagged FLAC/MP3/M4A with embedded cover art; the album-art view shows
   title/artist/album, artwork and format badges; no black video canvas is rendered.
6. **Playlist & resume**: open files from a folder; siblings are queued; play partway, close the
   app, relaunch and confirm the saved queue is restored and playback resumes (positions inside the
   first 5 s or last 10 s start from 0). Check the History tab shows progress.
7. **MPRIS2**: `busctl --user get-property org.mpris.MediaPlayer2.lumina_player /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player PlaybackStatus`
   and tools such as `playerctl play-pause / next / position` control the player; metadata shows
   title/artist/album.
8. **Single instance**: run `lumina-player <another-video>` in a terminal while the player is open;
   the command exits and the new file loads in the existing window.
9. **Idle inhibition**: play video, verify the desktop's idle inhibitor is held; pause/stop and
   verify it is released (debug logs: `idle inhibitor acquired` / `released`).
10. **AppImage**: run `dist/Lumina_Player-*.AppImage` on Wayland and repeat a quick video playback.
11. **Seek thumbnails**: open a local 1080p/4K video, hover/scrub along the seek bar and confirm
    the preview card shows a decoded thumbnail, timestamp, chapter and nearest bookmark without
    stuttering playback; disable `Seek-bar video thumbnails` in Settings → Playback and confirm it
    switches to the compact timestamp/chapter pill; network streams skip thumbnails cleanly.
12. **Bookmarks**: press `Ctrl+D` at multiple positions, verify amber seek-bar markers and the `K`
    Bookmarks menu; jump, rename and delete bookmarks; restart and confirm SQLite persistence.
13. **Stage context menu**: right-click the video and audio stages (including near a corner),
    confirm the menu clamps inside the window, actions and shortcut hints work, and `Esc`/outside
    click dismisses without pausing or exiting fullscreen.
14. **Playlist DnD & History search**: drag queue rows by the grip handle (verifying the accent
    drop-edge highlight and current-playing highlight after reorder), use up/down fallback, and
    filter History live by title/URI.
15. **Lyrics**: open an audio file with a sidecar `.lrc` (including Chinese UTF-8 or GBK) or an
    embedded `USLT`/`LYRICS` tag; confirm the split album-art + lyrics layout, active-line
    highlighting/auto-scroll, click-a-line seek, `Y` toggle, Show/Hide Lyrics button and manual
    Load Lyrics from the audio stage context menu.
16. **Mini Player**: press `Ctrl+M` on a video (and on an audio track); verify the window resizes to
    the compact video/audio mini dimensions, the overlay/card controls work (pin, expand, close,
    play/pause, prev/next, mute/favorite, clickable seek bar), `Esc`/Expand restore the normal
    window size, sidebar and pin state, edge resize still works, and relaunching after quitting in
    mini mode restores the normal window size. On Wayland entering mini player must not auto-open
    the compositor window menu.
17. **Network & yt-dlp**: in Settings → Network confirm the yt-dlp badge shows `Detected: <path>`
    or `Not found`, change proxy/headers/cache/readahead/quality and verify `config.toml` updates
    and live playback still works (including direct HTTP/HLS URLs with yt-dlp absent); open Open
    URL, pick a quality preset and use Resolve Playlist (yt-dlp) on a playlist URL, confirming
    background resolution, queue titles/durations and OSD feedback.
18. **Language & appearance**: switch Settings → Appearance language between English and 简体中文
    and confirm all UI copy and input placeholders update immediately; test System/Dark/Light theme
    mode, each accent swatch, HUD opacity and auto-hide presets; verify `[appearance]` persists and
    legacy config files without `[appearance]`/`[network]` still load.
19. **Library, favorites & Global Search**: add a folder in the Library sidebar tab and verify
    async recursive scanning, hidden-dir skipping, folder chip counts/removal, Rescan, kind filters
    and search; use `H`/heart buttons to favorite/unfavorite from title bar, audio view, audio mini
    player and context menu; verify Favorites Play All and search; open Global Search (`Ctrl+F`)
    and test category chips, Up/Down selection, Enter play, Shift+Enter enqueue and Esc close; test
    opening an existing v1/v2/v3 `library.db` migrates to v4 without history/bookmark loss.
20. **Advanced A/V, subtitle styling, audio devices, sleep timer & stats**: test video zoom
    (`Ctrl+=` / `Ctrl+-` / `Ctrl+0`), pan (`←`/`↑`/`↓`/`→`/Center), deinterlace (`D`), and HDR tone
    mapping in the Video menu and Settings → Playback; adjust subtitle scale (`Shift+G` / `Shift+F`)
    and vertical position live in the Subtitles menu and customize color swatches, outline size,
    background box opacity, bold and ASS override in Settings → Subtitles; open the Audio menu to
    refresh/switch audio output devices and toggle Loudness Normalization (`Off` / `Dynamic` /
    `EBU R128`) alongside the 10-band EQ; arm Sleep Timer (`Ctrl+T`) with duration presets, `+15m`
    extend, End of File and Pause vs Quit actions and confirm the amber title-bar countdown pill;
    inspect `I` diagnostics for Color/HDR, Deinterlace, Tone Mapping, Output Device, Stream Cache
    and Sleep Timer; open Settings → Stats to verify watch-time/play-count cards, clicking a Top 5
    item plays it, and Reset Watch Stats clears counters after inline confirmation.
21. **Phase 6 — shaders, smart chapter skip, subtitle tools & media info**: in the Video menu toggle
    Debanding (`Shift+D`) and Motion Interpolation; inspect the active shader count badge; import
    `.glsl`/`.hook` files in Settings → Playback (shaders directory path, Import, Rescan), verify
    the discovered checklist, reorder/remove/clear the active stack, save a preset via **Save
    Current…**, apply/delete presets and confirm the Video menu quick preset pills; on the software
    renderer confirm the subtle OSD note when enabling shaders; open a chaptered file (or simulate
    Intro/Ending chapters) and verify the floating **Skip Intro** / **Skip Outro** pill with `G`
    hint and `×` dismiss, `G` seek/advance behavior, and Settings → Playback chapter skip mode
    `Off`/`Prompt`/`Auto-Skip` plus editable Intro/Outro pattern lists (including anti-loop seek-back
    on Auto-Skip); toggle subtitles with `U` and step cues with `Ctrl+Left`/`Ctrl+Right` from the
    Subtitles menu; set preferred audio/subtitle languages (`alang`/`slang`) and reload to verify
    they persist; open Media Info (`Ctrl+I`) and verify General/Video/Audio/Tracks & Structure
    sections, local file-size fallback, and Copy Info clipboard + OSD; use the Playlist toolbar
    (`A–Z`, `Z–A`, `Duration`, `Reverse`, `Deduplicate`) and Library sort pills (`Name`, `Recent`,
    `Duration`) with matched-count badge; inspect Stats overlay Deband/Interpolation/GLSL rows and
    context-menu Media Info/Toggle Subtitles/Skip Chapter entries; check Settings → Shortcuts lists
    all 64 actions with duplicate-chord warning badges and rejects oversized/invalid chords; verify
    a Phase 1–5 `config.toml` still loads with defaults.

## Audiophile Engine: ReplayGain, 10-Band EQ, CUE, Crossfade & Live Online Lyrics

- **ReplayGain & gapless audio**: `ReplayGainMode` (`Off` / `Track` / `Album`), configurable preamp
  (`-12.0..=12.0 dB`) and `GaplessAudioMode` (`Off` / `Weak` default / `On`) are persisted under
  `[audio]`, applied to libmpv (`replaygain`, `replaygain-preamp`, `gapless-audio`) at startup and
  live via `PlaybackCommand::SetReplayGain` / `SetGaplessAudio`, and exposed in the Audio menu,
  Settings → Playback and Media Info.
- **10-band ISO equalizer, custom presets & channel mix**: upgraded equalizer bands
  (`31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000 Hz`) with `Classical` and `Electronic`
  presets plus legacy 5-band config migration; named `CustomEqPreset`s (`[[audio.eq_presets]]`)
  with save/apply/delete in the Audio menu; `AudioChannelMix` (`Auto`, `StereoDownmix`, `Mono`,
  `NightMode`) applied through `@lumina_mix` alongside `@lumina_eq` and `@lumina_norm`.
- **Audio crossfade**: `crossfade_secs` (`0.0..=12.0`, default `0.0`) fades audio-only tracks down
  near track end and back in on the next track using `@lumina_crossfade`, automatically bypassed
  for video, RepeatOne and contiguous CUE sheet tracks.
- **CUE sheet multi-track playback**: `.cue` parser (`crates/lumina-core/src/cue.rs`) decodes UTF-8,
  UTF-16 and GB18030, reads `PERFORMER`/`TITLE`/`FILE`/`TRACK AUDIO`/`INDEX 01 MM:SS:FF` (75 fps),
  resolves sibling audio files safely, expands tracks into the queue with `start_secs`/`end_secs`
  (`PlaylistItem` backward-compatible serde defaults), constrains seeks/restarts to the active
  track range, keeps track progress isolated from full-file resume history, and advances
  automatically at its end boundary; M3U export/import preserves CUE ranges through VLC-compatible
  `#EXTVLCOPT:start-time` / `stop-time` comments, and CUE sheets are also indexed by the library
  scanner. Multi-file CUE albums report the summed duration of all referenced backing files.
- **Live LRC offset & online lyrics**: `Lyrics` tracks `source_path` with `adjust_offset`,
  `reset_offset`, `update_lrc_offset_tag` and atomic `save_lrc_offset`; the audio view toolbar
  (`crates/lumina-ui/src/lyrics_bar.rs`) renders `-0.5s`, click-to-reset offset pill, `+0.5s`,
  **Save** and **Fetch Online Lyrics** controls (with `Alt+[` / `Alt+]` shortcuts). Online lookup
  queries LRCLIB `/api/get` with `/api/search` fallback via pure-Rust `ureq` + rustls with bounded
  timeouts, saving fetched `.lrc` beside the audio file or under
  `$XDG_DATA_HOME/lumina-player/lyrics-cache/`.

## Subtitle Study Tools

- **Searchable Transcript sidebar**: a `Transcript` sidebar tab parses the external `.srt`, `.vtt` and `.ass`/`.ssa` file actually selected in libmpv's `track-list` (`external-filename`; never guessed from sibling discovery) with automatic or manual UTF-8/UTF-16/GB18030/Big5/Shift-JIS/EUC-KR/Windows-1252 decoding; embedded, disabled or secondary-only selections clear the transcript. Cues update with live search, auto-scroll to the active line, click-to-seek and per-line clipboard copy. **Copy all** (`复制全部` in 简体中文) copies every matching cue in subtitle order separated by newlines while preserving internal cue line breaks, shows an OSD count of copied cues, copies all cues for an empty query and leaves the clipboard untouched when there are no results. Press `Alt+R` (`toggle_sentence_repeat`) to loop the active cue's `[start, end]` as an A-B loop.
- **Named segment bookmarks**: save the active A-B loop or current subtitle cue as a named segment bookmark (schema v5 adds `end_secs` and `note` through the idempotent `ensure_bookmark_segment_columns` migration). The Bookmarks menu shows `[start - end]` ranges with one-click Jump and **Load as A-B Loop**.
- **Manual subtitle encoding override & `.srt` delay write-back**: quick encoding options and Settings → Subtitles (`Auto`, `UTF-8`, `GB18030`, `Big5`, `Shift-JIS`, `EUC-KR`, `Windows-1252`) reload the selected external subtitle live via `PlaybackCommand::SetSubtitleCodepage` and reparse the transcript. When the selected external track is an `.srt` with a non-zero delay, **Save Delay to .srt** atomically shifts only SRT timing lines (preserving time-like cue body text) using the configured encoding without lossy fallback, reloads the file and resets `sub-delay` to `0.0`.
- **Independent secondary subtitle styling**: `secondary_color`, `secondary_pos` (default `10`, clamped `0..=100`), `secondary_scale` (`0.5..=2.5`) and `secondary_bold` configure bilingual secondary subtitles in `Settings → Subtitles`; unsupported older libmpv properties warn gracefully.
- **Online subtitle search & download**: `Modal::SubtitleSearch` searches OpenSubtitles REST API v1 with the 64-bit movie hash or filename fallback, displays filename/language/rating/downloads, and downloads the selected subtitle to the video folder (or `$XDG_DATA_HOME/lumina-player/subtitles/`) before loading it immediately. The optional `opensubtitles_api_key` lives under `[subtitles]` and is never logged; HTTP uses pure-Rust `ureq` with rustls and bounded timeouts.

## Playback Profiles & Workflow

- **Playback profiles**: create named profiles with AND-matched conditions (`media_kind`,
  case-insensitive `path_patterns` with `*`/`?` wildcards, `min_height`, `hdr_only`,
  `network_only`) and deterministic specificity scoring (highest active-condition count wins,
  config order breaks ties; empty conditions are manual-only). Starter templates (Anime,
  HDR Cinema, Music) are opt-in from Settings → Playback and are never added to existing configs.
  Overrides layer over the base config without changing saved defaults and restore cleanly when
  cleared (including the pre-profile session equalizer, and backend overrides are cleared when the
  queue resets). Auto-matching runs on media load and on the first stats update carrying height/HDR
  transfer unless manually pinned for the current file. Use the clickable title-bar badge, Video
  menu quick-switch chips, `Ctrl+P` (`cycle_profile`), or **Save Current…** (`Modal::SaveProfile`).
- **Command palette** (`Ctrl+Shift+P`, action `open_command_palette`; also in the title bar and
  stage context menu): fuzzy/substring search over all shortcuts/actions, profiles, shader
  presets, audio/subtitle tracks and settings tabs with live shortcut hints and
  `Up`/`Down`/`Enter`/`Esc` navigation.
- **Hold-to-2x speed** (`hold_space_2x = true`, `hold_speed = 2.0`, clamped `1.25..=4.0`):
  holding `Space` past ~280 ms during playback temporarily boosts speed and shows a top-center
  `2.0x >>` pill; releasing restores the prior speed without toggling pause. Short taps still
  toggle playback; key repeat is ignored and the feature is disabled in modals/inputs.
- **Continue Watching shelf**: the Welcome screen shows up to four clickable resume cards from
  `LibraryDb::recent_in_progress(4)` with title, progress bar and remaining duration.
- **Post-playback system actions**: Sleep Timer gains **Suspend System** and **Lock Screen**
  actions. Linux uses existing `zbus` calls to `org.freedesktop.login1.Manager.Suspend(false)`
  and `org.freedesktop.ScreenSaver.Lock` / `org.freedesktop.login1.Session.Lock`; unavailable
  backends surface a non-fatal OSD message. `config.toml` remains backward-compatible and the
  SQLite schema extends additively to v6.

## Library watching, poster grid, gestures, tray & advanced mpv

- **Automatic library folder watching**: `lumina-platform::watcher` uses pure-Rust `notify` with a
  recursive, debounced (~1.5 s) `LibraryWatcher` that emits `PlatformCommand::LibraryFolderChanged`
  for watched library folders (ignoring hidden media files consistently with the scanner);
  `PlayerView` triggers the existing incremental `scan_library_folder` scan for every overlapping
  folder root automatically. Toggle `library_auto_watch` (default `true`) in Settings → Playback.
- **Poster grid, tags & watched state**: SQLite schema v6 adds an idempotent `media_tags` table
  (`ensure_media_tags_table`, parallel-migration safe) with `add_tag` / `remove_tag` / `list_tags` /
  `tags_for_uri` / `library_items_by_tag`, plus 90%-progress watched-state lookups. The Library tab
  adds a `List / Grid` toggle, tag filter chips and `All / Unwatched / Watched` pills; Grid mode
  renders compact 2-column cards with async disk-cached thumbnails
  (`$XDG_DATA_HOME/lumina-player/thumb-cache/`), a bounded in-memory LRU of `RenderImage`s that
  calls `window.drop_image` on eviction/view switch/shutdown, progress bars, watched checkmarks and
  a quick tag popover.
- **Trackpad & mouse gestures**: horizontal scroll / two-finger swipe seeking with a deadzone and
  OSD feedback, Ctrl+scroll and pinch smooth video zoom with OSD readout, and optional right-button
  drag gestures (left-half vertical brightness, right-half vertical volume, horizontal seek) with a
  10 px threshold so normal right-click still opens the stage context menu. Configure under
  `[input]` (`swipe_seek`, `pinch_zoom`, `right_drag_gestures`) in Settings → Playback.
- **Linux tray & desktop notifications**: `lumina-platform::tray` provides a lightweight
  `StatusNotifierItem` + DBusMenu service over existing `zbus` (Show/Hide, Play/Pause, Next,
  Previous, Quit) that is a graceful no-op without a StatusNotifierWatcher; `close_to_tray` in
  Settings → Appearance hides to the tray on close. `lumina-platform::notify_desktop` sends
  track-change notifications via `org.freedesktop.Notifications` (`desktop_notifications`, default
  `false`).
- **Advanced `mpv` options**: `[advanced] extra_mpv_options` (TOML map) is applied at engine
  startup with a safety blocklist (`vo`, `vid`, `idle`, `keep-open`, `osc`,
  `input-default-bindings`) and non-fatal warnings for rejected/unknown options, editable in
  Settings → Playback.

```toml
library_auto_watch = true    # auto-rescan watched library folders
desktop_notifications = false

[appearance]
close_to_tray = false        # hide to system tray on close

[input]
swipe_seek = true
pinch_zoom = true
right_drag_gestures = true

[advanced.extra_mpv_options]
# volume-max = "180"
```

## License

Apache License 2.0 — see [LICENSE](LICENSE).
