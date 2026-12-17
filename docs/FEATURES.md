# Features

Detailed feature reference for Lumina Player. For a quick overview, see the [README](../README.md).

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
- **In-app Settings & shortcuts**: dark modal Settings panel (`Ctrl+,` or the title-bar gear) with
  Playback, Video, Audio, Subtitles, Network, Appearance, Shortcuts and Stats tabs, live key-chord
  validation, immediate keybinding hot-reload and draft normalization (empty/`auto` audio output
  device and optional export paths). Runtime changes to volume, hardware decoding, repeat/shuffle
  mode and non-fullscreen window size persist to `config.toml`; ad-hoc speed changes never
  overwrite the configured default speed.
- **Saved playlists & M3U/M3U8**: a **Saved** sidebar tab for creating/renaming/deleting named
  playlists, saving the queue, adding the current item, loading/removing entries, plus `.m3u` /
  `.m3u8` import (dialog and drag-and-drop) and export with `#EXTM3U` / `#EXTINF` metadata.
- **Dynamic smart playlists**: a collapsible **Smart Playlists** section at the top of the Saved
  sidebar tab with SQLite-backed built-in **Recently Added** (newest 50), **Most Played** (top 50
  by play count), **Unwatched Videos** (newest 100), and **In Progress** (resumable items)
  playlists, live item counts, expandable item lists, localized labels/empty states, and one-click
  **Play All** / **Enqueue** actions. Users can also create, edit, duplicate and delete custom
  dynamic smart playlists from the Saved tab (`custom_smart_playlists`, SQLite schema v12) with a
  localized create/edit modal: unique name, media-kind (`Any`/`Video`/`Audio`), case-insensitive
  search over title/artist/album/URI with literal `%`/`_`, comma-separated required tags matched
  case-insensitively against `media_tags` (with `#` normalized, duplicates removed and a
  **Require all tags** / **Match any tag** mode), comma-separated excluded tags (items carrying
  any excluded tag are omitted, case-insensitively), optional multi-select library-folder scope
  with **Any selected folder** / **All selected folders** modes joined through
  `library_folder_items` (empty selection leaves the playlist unrestricted), watched state
  (`Any`/`Watched`/`Unwatched`), resume state (`Any`/`In progress`/`Not in progress` using the
  same predicate as History and the built-in In Progress playlist), optional minimum play count,
  optional duration range (`min`/`max` seconds), relative date-added window (added within the last
  N days using `COALESCE(added_at, scanned_at)`), allowlisted sort (`Recently Added`/`Most Played`/
  `Title`/`Duration`) and item limit (`1..=500`, default `50`). Deleting a selected library folder
  retains the rule's scope selection so it matches no stale folder items rather than widening to
  every library item. The editor can preview matching items before saving; the Saved-tab duplicate
  action suggests a localized unique copy name. Custom rows show counts, expandable items,
  **Play All** / **Enqueue** (empty rules surface a localized OSD) plus edit/duplicate/delete
  actions.
- **Network streams**: **Open URL** modal (`Ctrl+U`, Welcome screen and Playlist sidebar) with
  Play Now and Enqueue, mpv stream cache defaults, and a centered buffering pill driven by libmpv
  `paused-for-cache` / `cache-buffering-state`. Live metadata from libmpv's `metadata` property
  (container tags plus `icy-title` / `icy-name`, `artist` / `album_artist`, `album`) updates the
  stream title and artist/album in the window, HUD summary, audio view, mini player, desktop
  notifications, MPRIS metadata signals (including same-track tag changes) and the localized tray
  tooltip; cleared or unavailable metadata removes stale tags. The Video menu exposes a localized
  **Stream Quality** selector, and Settings saves that change `network.ytdl_quality`, persist the
  quality, apply `ytdl-format`, and reload an active URI stream at its current position, keeping
  paused state, CUE track title/range and clearing stale metadata.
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
  diagnostics. HUD tooltips show the resolved active keybinding, and clicking the seek-bar total
  time toggles remaining-time display (`appearance.show_remaining_time`, default off).
- **Seek-bar hover preview & thumbnails**: hovering the seek bar shows a floating preview card
  with timestamp, active chapter and nearest bookmark; for local videos a lazy isolated headless
  `libmpv` software worker decodes compact `200×112` BGRA thumbnails with request coalescing and a
  64-entry per-file LRU cache. Network streams and audio show the timestamp/chapter pill; toggle
  `seek_thumbnails` in Settings → Playback.
- **Timestamp bookmarks**: SQLite-persisted per-media bookmarks (current schema v12, migrated additively from v1), amber
  markers on the seek bar, `Ctrl+D` quick add (auto-labelled from the active chapter), a `K`
  Bookmarks menu with jump/rename/delete and scrollable list, plus a label-rename modal.
  Bookmarks export to Anki TSV (`Front` / `Back` / `Tags`, with `#separator`, `#html` and `#columns`
  directives; cells HTML-escape `&`, `<` and `>` before `<br>` line breaks, and data rows whose
  first cell starts with `#` are protected with `&#35;` so Anki does not treat them as directives),
  RFC 4180 CSV and Markdown from the
  Bookmarks menu and command palette with atomic temp-file replacement and localized native
  dialog titles/filters plus OSD feedback.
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
  cache), and stale fetch results are rejected before saving after a track switch. Empty timed
  LRC lines act as instrumental-break clear markers without discarding same-timestamp lyrics or
  translations; when LRCLIB only provides plain lyrics they load in memory as **Unsynced** without
  replacing existing synced lyrics or writing a `.lrc` beside the audio, while CUE tracks keep
  their per-track lyric cache. Offset controls (`Alt+[` / `Alt+]` and command-palette actions) only
  apply to synced lyrics; unsynced lyrics ignore them and show the **Unsynced** OSD message.
  Unsynced lyrics can be explicitly saved/pinned from the lyrics toolbar into
  `$XDG_DATA_HOME/lumina-player/lyrics-cache/plain/` as `.txt` files keyed by the media path
  (or per-track query key for streams/CUE ranges), reloaded on the next open, and cleared again;
  this cache never touches `.lrc` sidecars, and synced sidecar, cached online, or embedded lyrics
  always take precedence over cached plain lyrics.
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
  duration and active Sleep Timer status. SQLite schema v12 tracks continuous watch time (filtering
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
  `AudioOnly`), proxy URL, User-Agent, Referer, custom HTTP headers (multiline one
  `Key: Value` entry per line; legacy `;`-separated input is still accepted), cache size
  (`32/64/128/256/512 MiB`) and readahead (`15/30/60/120s`) presets. Changes
  are validated, saved to `config.toml` and applied live to libmpv. Proxy URLs are masked by
  default with a reveal/hide toggle. A localized notice explains that API keys, proxy
  URLs/credentials, custom HTTP headers and extra libmpv options are stored locally in plain text
  in `config.toml` (owner-only `0600` on Unix), are never logged, and that yt-dlp credentials are
  passed through a private config file instead of argv. Open URL modal adds a quality
  selector and an async **Resolve Playlist (yt-dlp)** button (background executor, bounded timeout,
  flat-playlist resolution into titled/duration queue items with OSD feedback). Direct
  HTTP/HTTPS/HLS/RTSP/RTMP URLs continue to work without yt-dlp installed. Proxy URLs, User-Agent,
  Referer and custom HTTP headers are passed to yt-dlp through an owner-only temporary config file
  (`--config-locations`) for both playback and playlist resolution, never on the yt-dlp command
  line or in `ytdl-raw-options`, and are never logged.
- **Internationalization & appearance**: English / 简体中文 (`Follow System` checks `LC_ALL`,
  `LC_MESSAGES`, `LANG` for `zh*`), immediate language switching including refreshed input
  placeholders, System/Dark/Light theme mode, six accent colours (`Sky`, `Violet`, `Emerald`,
  `Amber`, `Rose`, `Coral`), HUD opacity presets (`60/75/85/95%`), HUD auto-hide presets
  (`1.5/2.5/4.0/6.0s`) and Mini Player always-on-top switch. A compile-time-checked typed catalog
  (`lumina-ui::i18n`) covers title bar, welcome, HUD, all eight popup menus, context menu,
  diagnostics, buffering, Mini Player, native dialog titles/filters, tray labels/notifications,
  all six sidebar tabs (Playlist, Library, Favorites, Saved, History and Transcript), all modals
  and all 64 shortcut action labels. Core emits locale-neutral `lumina_core::OsdMessage` values;
  the UI formats them with `i18n::format_osd`, including stream-quality changes, empty smart
  playlists and subtitle delay write-back outcomes (saved format/cue count with singular/plural
  copy, zero cues, missing/unsupported selection, extracted-cache refusal and failures). Core
  exposes locale-neutral track/chapter label data so UI fallbacks (`Track N`, `(external)`,
  `Chapter N`) are localized in English and 简体中文; CUE fallback titles stay locale-neutral
  (`01 - Album`).
- **Local media library, favorites & global search**: SQLite schema v12 provides `library_folders`,
  `library_items` and `favorites` (introduced in schema v3) with automatic v1–v11 → v12 migrations. Library tab (sidebar
  widened to `344px`) adds folders via the portal picker, scans recursively asynchronously
  (max depth 16, hidden files and directories skipped, canonical symlink-cycle protection,
  dangling symbolic links logged and skipped without failing the scan, incremental audio
  fingerprints skipping unchanged `lofty` parsing, and atomic failure reporting so partial
  directory/traversal/real-file metadata errors never prune indexed items), rescans with a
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
  `[export].ffmpeg_path`), exports stream ffmpeg `-progress pipe:1` updates into a live percentage
  progress bar and run on GPUI's background executor with bounded timeout, cooperative cancel and
  OSD completion/error feedback, writing sanitized collision-free paths under
  `[export].directory`. Re-encoded formats can burn in the active subtitle, whether an external
  subtitle file or an embedded text subtitle track (extracted to an owned temporary file with
  cancellation and cleanup), honoring the active subtitle delay as a timed filter offset plus
  configured font, size/scale, colors, outline, bold, position, background opacity and explicit
  codepage/encoding where ffmpeg/libass supports them. A localized **Also burn secondary subtitle
  (bilingual)** toggle renders both the active primary and secondary subtitle tracks in one export
  with independent primary/secondary styles and separate two-`subtitles`-filter inputs; ASS/SSA
  authored styles are preserved unless `override_ass = true`, matching player `sub-ass-override`
  behavior, and embedded ASS/SSA tracks are extracted as `.ass` to keep those styles. Stream-copy
  and audio-only exports ignore burn-in. Clips and
  contact sheets reserve empty placeholders atomically through `ExportReservation`
  (`reserve_export_file_path` / `reserve_contact_sheet_file_path` paired with the reserved
  runners) and write through temporary files without replacing existing destinations; the removed
  `export_file_path` / `contact_sheet_file_path` helpers and their migration are documented in
  `docs/ARCHITECTURE.md`. Contact sheets (`3x3`, `4x4`, `5x5`) sample
  evenly spaced frames with ffmpeg and composite a PNG with header info and per-tile timestamps
  via the `image` crate.
- **Local danmaku overlay**: parses Bilibili XML (`<d p="time,mode,size,color,...">text</d>`)
  and simple JSON arrays/objects with UTF-8/GB18030 decoding and XML entity unescaping; auto-loads
  sidecar `<video-stem>.xml` when enabled, supports a manual picker and drag-and-drop `.xml`, and
  renders smooth GPUI text with deterministic anti-overlap lane assignment for right-to-left
  scrolling and top/bottom fixed comments. Persisted `[danmaku]` settings cover opacity
  (`0.2..=1.0`), font scale, screen region (`TopThird`/`Half`/`Full`), scroll duration and a
  case-insensitive keyword blocklist; controls live in Settings → Subtitles, the Subtitles/Video
  menus and `Shift+N` (`toggle_danmaku`). Disabled, empty or paused overlays do zero work.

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
  (`PlaylistItem` backward-compatible serde defaults; untitled tracks fall back to a locale-neutral
  `NN - <file stem>` title), constrains seeks/restarts to the active
  track range, keeps track progress isolated from full-file resume history, and advances
  automatically at its end boundary; M3U export/import preserves CUE ranges through VLC-compatible
  `#EXTVLCOPT:start-time` / `stop-time` comments, and CUE sheets are also indexed by the library
  scanner. Multi-file CUE albums report the summed duration of all referenced backing files.
- **True gapless CUE switching & track-relative timeline**: same-source CUE tracks advance seamlessly
  without reloading the backing file, while the HUD, Mini Player, synchronized audio lyrics and MPRIS
  expose track-relative position/duration and map relative seeks back to absolute file time; backend
  seeks, video thumbnails, subtitles and bookmarks keep absolute file coordinates.
  Online lyrics for CUE tracks are cached separately for each track, leaving the album sidecar intact.
- **Live LRC offset & online lyrics**: `Lyrics` tracks `source_path` with `adjust_offset`,
  `reset_offset`, `update_lrc_offset_tag` and atomic `save_lrc_offset`; the audio view toolbar
  (`crates/lumina-ui/src/lyrics_bar.rs`) renders `-0.5s`, click-to-reset offset pill, `+0.5s`,
  **Save** and **Fetch Online Lyrics** controls (with `Alt+[` / `Alt+]` shortcuts). Offset and
  save actions are hidden and refused (including keyboard/command-palette shortcuts) for unsynced
  lyrics, which instead show the **Unsynced** badge plus **Save Plain Lyrics** / **Clear Cached
  Plain Lyrics** controls backed by the separate plain-text cache. Online lookup
  queries LRCLIB `/api/get` with `/api/search` fallback via pure-Rust `ureq` + rustls with bounded
  timeouts, saving fetched synchronized `.lrc` beside the audio file or under
  `$XDG_DATA_HOME/lumina-player/lyrics-cache/`, and explicit plain-text saves under
  `$XDG_DATA_HOME/lumina-player/lyrics-cache/plain/`.

## Subtitle Study Tools

- **Searchable Transcript sidebar**: a `Transcript` sidebar tab parses the external `.srt`, `.vtt` and `.ass`/`.ssa` file actually selected in libmpv's `track-list` (`external-filename`; never guessed from sibling discovery) with automatic or manual UTF-8/UTF-16/GB18030/Big5/Shift-JIS/EUC-KR/Windows-1252 decoding; disabled or secondary-only selections clear the transcript, while selected embedded tracks use a separate read-only extracted document. Cues update with live search, auto-scroll to the active line, click-to-seek and per-line clipboard copy. **Copy all** (`复制全部` in 简体中文) copies every matching cue in subtitle order separated by newlines while preserving internal cue line breaks, shows an OSD count of copied cues, copies all cues for an empty query and leaves the clipboard untouched when there are no results. Press `Alt+R` (`toggle_sentence_repeat`) to loop the active cue's `[start, end]` as an A-B loop, applying the subtitle delay once (also for live mpv cues); transcript seek targets likewise include the delay once. A monotonic document revision invalidates cached transcript matches on every effective install, replacement or clear for both external and embedded documents (including same-size replacements and external transitions) while unchanged track syncs keep the revision stable.
- **Embedded subtitle transcript extraction**: selecting a local embedded text subtitle track (SubRip, ASS/SSA, WebVTT or MOV text) and opening the Transcript tab auto-extracts the track's zero-based embedded subtitle stream ordinal (excluding external tracks) in the background with `ffmpeg`, using a deterministic cache key from the canonical media path, size, mtime and ordinal under `$XDG_DATA_HOME/lumina-player/subtitles/extracted/` with atomic publication, bounded process lifetime, cooperative cancellation and stale-request discard bound to the media generation so a result from a previous media item cannot attach even when the new item reuses the same track ID. The panel shows the **Extract embedded transcript** / retry action plus localized extracting, bitmap/unsupported-format and missing-`ffmpeg` states; embedded documents remain separate from writable external paths, never expose a writable subtitle path (delay write-back refuses extracted cache files), and support search, click-to-seek, copy-all and sentence repeat.
- **Named segment bookmarks**: save the active A-B loop or current subtitle cue as a named segment bookmark (SQLite stores `end_secs` and `note`, added in v5 through the idempotent `ensure_bookmark_segment_columns` migration). The Bookmarks menu shows `[start - end]` ranges with one-click Jump and **Load as A-B Loop**. Each bookmark row's edit action opens the bookmark modal to update both its label (required) and note (optional, can be cleared); changes are persisted to SQLite, refresh the live snapshot and flow into Anki/CSV/Markdown exports.
- **Manual subtitle encoding override & `.srt`/`.vtt`/`.ass`/`.ssa` delay write-back**: quick encoding options and Settings → Subtitles (`Auto`, `UTF-8`, `GB18030`, `Big5`, `Shift-JIS`, `EUC-KR`, `Windows-1252`) reload the selected external subtitle live via `PlaybackCommand::SetSubtitleCodepage` and reparse the transcript. When the selected writable user-selected external track is an `.srt`, `.vtt`, `.ass` or `.ssa` file with a non-zero delay, **Write Delay to Subtitle File** atomically shifts its cue timestamps using the configured encoding without lossy fallback (never extracted cache files), reloads the file and resets `sub-delay` to `0.0`. SRT shifts only timing lines (preserving time-like cue body text); WebVTT preserves the `WEBVTT` header, `NOTE`/`STYLE`/`REGION` blocks and cue settings while shifting both `HH:MM:SS.mmm` and `MM:SS.mmm` timestamps (clamping negative results to `00:00.000`); ASS/SSA preserves `[Script Info]`, styles, comments, override tags and line endings while shifting `Start`/`End` columns according to the active `Format:` order at centisecond `H:MM:SS.cc` precision (clamping negative results to `0:00:00.00`).
- **Independent secondary subtitle styling**: `secondary_color`, `secondary_pos` (default `10`, clamped `0..=100`), `secondary_scale` (`0.5..=2.5`) and `secondary_bold` configure bilingual secondary subtitles in `Settings → Subtitles`; unsupported older libmpv properties warn gracefully.
- **Online subtitle search & download**: `Modal::SubtitleSearch` searches OpenSubtitles REST API v1 with the 64-bit movie hash or filename fallback, displays filename/language/rating/downloads, and downloads the selected subtitle to the video folder (or `$XDG_DATA_HOME/lumina-player/subtitles/`) before loading it immediately. The optional `opensubtitles_api_key` lives under `[subtitles]` in plain text in `config.toml`, is masked by default in Settings → Subtitles with a reveal/hide toggle, and is never logged; HTTP uses pure-Rust `ureq` with rustls and bounded timeouts. Subtitle file downloads pin locally validated DNS addresses and follow at most five destination-validated redirects without automatic redirect handling; they share the metadata agent's environment proxy policy (including `NO_PROXY`, via `ureq` `Proxy::is_no_proxy`) and fail closed with an actionable error instead of silently connecting directly when an applicable proxy would be bypassed by the pinned direct connection, while direct downloads succeed when no proxy applies.

## Playback Profiles & Workflow

- **Playback profiles**: create named profiles with AND-matched conditions (`media_kind`,
  case-insensitive `path_patterns` with `*`/`?` wildcards, `min_height`, `hdr_only`,
  `network_only`) and deterministic specificity scoring (highest active-condition count wins,
  config order breaks ties; empty conditions are manual-only). Settings → Playback includes an
  inline profile editor to create, rename, delete and edit both match conditions (media type,
  path patterns, minimum height, HDR/network-only) and playback overrides (hardware decoding,
  deinterlace, tone mapping, deband, interpolation, shaders, normalization, EQ preset, speed,
  chapter skip mode, subtitle scale and preferred audio/subtitle languages) without hand-editing
  `config.toml`. Override fields left on Inherit use the base configuration; empty speed and
  subtitle scale fields inherit too, while shaders and language preferences can explicitly
  override with an empty value. Existing/advanced overrides round-trip through the editor, values
  are validated and clamped with the same rules as `config.toml` (invalid numbers are rejected),
  and changes apply immediately. The editor also offers Move Up/Move Down to change config order
  (earliest profile still wins specificity ties) and Duplicate, which copies a profile's
  conditions and overrides under a unique case-insensitive Unicode-aware name (`… Copy`,
  `… Copy 2`, ...); duplicate names and invalid minimum heights are rejected. Starter templates
  (Anime, HDR Cinema, Music) are opt-in from Settings → Playback and are never added to existing
  configs.
  Overrides layer over the base config without changing saved defaults and restore cleanly when
  cleared (including the pre-profile session equalizer, and backend overrides are cleared when the
  queue resets). Auto-matching runs on media load and on the first stats update carrying height/HDR
  transfer unless manually pinned for the current file. Use the clickable title-bar badge, Video
  menu quick-switch chips, `Ctrl+P` (`cycle_profile`), **Save Current…**
  (`Modal::SaveProfile`) to capture the active playback settings, or the profile editor for
  fine-grained override changes.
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
  SQLite schema extends additively through v12.

## Library watching, poster grid, gestures, tray & advanced mpv

- **Automatic library folder watching**: `lumina-platform::watcher` uses pure-Rust `notify` with a
  recursive, debounced (~1.5 s) `LibraryWatcher` that emits `PlatformCommand::LibraryFolderChanged`
  for watched library folders (ignoring hidden media files consistently with the scanner);
  `PlayerView` triggers the existing incremental `scan_library_folder` scan for every overlapping
  folder root automatically. Toggle `library_auto_watch` (default `true`) in Settings → Playback.
- **Poster grid, tags & watched state**: SQLite schema v12 includes an idempotent `media_tags` table
  (added in v6 through `ensure_media_tags_table`, parallel-migration safe) with `add_tag` / `remove_tag` / `list_tags` /
  `tags_for_uri` / `library_items_by_tag`, plus 90%-progress watched-state lookups. Schema v12
  includes nullable `video_width`/`video_height` columns (v9), the `custom_smart_playlists` table
  (v10), its tag/duration/date-added/resume rule columns (v11), and its tag-exclusion,
  require-all-tags and folder-scope columns plus the `custom_smart_playlist_folders` selection
  table (v12), live playback metadata backfill for local library videos, and missing-metadata
  candidate queries. The Library tab
  adds a `List / Grid` toggle, tag filter chips and `All / Unwatched / Watched` pills; Grid mode
  renders compact 2-column cards through a virtualized `uniform_list` whose visible-row window is
  tracked with a two-row prefetch margin (bounded to 24 thumbnail requests), with async disk-cached
  thumbnails (`$XDG_DATA_HOME/lumina-player/thumb-cache/`), a bounded 24-entry in-memory LRU of
  `RenderImage`s that calls `window.drop_image` on eviction/view switch/shutdown, generation
  invalidation on filter changes and multi-row viewport jumps (stale worker results are dropped),
  progress bars, watched checkmarks and a quick tag popover. Library list rows enrich titles with
  watched checkmarks, compact resolution badges (`8K`, `4K`, `1080p`, ...), favorite state and up to
  three inline tag pills plus `+N` overflow.
- **Background video metadata probing**: `lumina-backend-mpv::video_probe` runs a cancellable
  worker that probes local library videos missing duration/dimensions with a metadata-only
  `ffmpeg -i` pass (using `[export].ffmpeg_path` / `PATH`) and falls back to a paused headless
  libmpv instance (`vo=null`, `ao=null`, `hwdec=no`). Each probe has a 15 s timeout and observes
  cooperative cancellation on shutdown. `lumina-core` traverses candidates with a bounded keyset
  cursor (missing durations first, then by scan time/id), so a full page of corrupt or unsupported
  files never starves later rows; retries resume after library changes while partial completions
  stay deduplicated. `lumina-ui` applies results in batches of 8, refreshes visible library rows,
  and rejects stale results from replaced files (`modified_at` freshness checks) or pre-refresh
  probes while preserving probed metadata across rescans.
- **Trackpad & mouse gestures**: horizontal scroll / two-finger swipe seeking with a deadzone and
  OSD feedback, Ctrl+scroll and pinch smooth video zoom with OSD readout, and optional right-button
  drag gestures (left-half vertical brightness, right-half vertical volume, horizontal seek) with a
  10 px threshold so normal right-click still opens the stage context menu. Configure under
  `[input]` (`swipe_seek`, `pinch_zoom`, `right_drag_gestures`) in Settings → Playback.
- **Linux tray & desktop notifications**: `lumina-platform::tray` provides a lightweight
  `StatusNotifierItem` + DBusMenu service over existing `zbus` (Show/Hide, Play/Pause, Next,
  Previous, Quit) that is a graceful no-op without a StatusNotifierWatcher; registration is
  tracked so tray availability stays false until the watcher accepts the item (resetting on
  shutdown or owner replacement), the item title stays stable while tooltips update separately,
  and menu layout revision signals follow visibility/playback/label changes. `close_to_tray` in
  Settings → Appearance hides to the tray on close only when a registered tray can restore the
  window. On Niri the player moves to an unused workspace on the same monitor and returns when
  shown from the tray; a successful move is treated as parked even if Niri's follow-up window
  query lags behind. The tray icon is embedded for hosts without the installed icon theme.
  `lumina-platform::notify_desktop` sends track-change notifications via
  `org.freedesktop.Notifications` (`desktop_notifications`, default `false`).
- **Advanced `mpv` options**: `[advanced] extra_mpv_options` (TOML map) is applied at engine
  startup with a safety blocklist (`vo`, `vid`, `idle`, `keep-open`, `osc`,
  `input-default-bindings`) and non-fatal warnings for rejected/unknown options, editable as a
  multiline one `key = value` per line field in Settings → Playback; changes take effect after
  restarting Lumina Player (playback engine startup).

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
