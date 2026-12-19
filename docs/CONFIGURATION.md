# Configuration and data

- Config: `$XDG_CONFIG_HOME/lumina-player/config.toml` (or `$LUMINA_CONFIG_DIR/config.toml`)
  - Saves are atomic (same-directory temp file + rename) and follow symlinks without replacing
    them. On Unix the temporary file is created owner-only (`0600`) before any bytes are written,
    and the saved config is always `0600` (existing group/world-readable modes are hardened), so
    API keys, proxy credentials and Authorization headers have no world-readable window. If the
    existing config is invalid or unreadable, the app runs with in-memory defaults and never
    overwrites that file on autosave or exit.
  - Secrets are stored locally in plain text in `config.toml`: the OpenSubtitles API key
    (`[subtitles] opensubtitles_api_key`), proxy URLs/credentials (`[network] proxy`), custom HTTP
    headers (`[network.headers]`) and extra libmpv options (`[advanced.extra_mpv_options]`, which
    can embed headers or proxy options). These values are never logged. Settings masks the API key
    and proxy URL by default with a reveal/hide toggle; custom HTTP headers and extra libmpv
    options are edited as multiline textareas. On Unix the saved `config.toml` is owner-only
    (`0600`).
  - Credentials passed to yt-dlp (proxy, User-Agent, Referer and custom HTTP headers) are written to
    a private temporary config file referenced with `--config-locations` instead of appearing on
    the yt-dlp command line or in `ytdl-raw-options`, and are never logged.
- Data directory: `$XDG_DATA_HOME/lumina-player/` (or `$LUMINA_DATA_DIR/`)
  - `library.db` — SQLite library, history, playlists, bookmarks, tags, favorites and app state
  - `artwork-cache/` — cached embedded album artwork for MPRIS2 (`mpris:artUrl`, 64 most recent)
  - `thumb-cache/` — disk-cached library poster/cover thumbnails
  - `lyrics-cache/` — fetched online `.lrc` lyrics when no sidecar is present
  - `subtitles/` — downloaded OpenSubtitles subtitle files
  - `exports/` — fallback clip/contact-sheet export directory when no Videos directory is available
  - `screenshots/` — fallback screenshot directory when no Pictures directory is available

```toml
hwdec = "auto-safe"         # auto-safe | vaapi | nvdec | vulkan | videotoolbox | d3d11va | off
volume = 100.0
speed = 1.0
resume_playback = true
seek_thumbnails = true      # decoded preview thumbnails when hovering the seek bar
default_repeat_mode = "off" # off | repeat_one | repeat_all | shuffle
window_width = 1280         # last non-fullscreen logical size (optional)
window_height = 760
auto_profiles_enabled = true
hold_space_2x = true        # hold Space during playback for temporary speed-up
hold_speed = 2.0            # temporary speed while Space is held, clamped 1.25..=4.0
library_auto_watch = true   # auto-rescan watched library folders
desktop_notifications = false

# Profiles can also be created, reordered, duplicated and edited from
# Settings → Playback. The inline editor edits both match conditions and
# overrides; fields left on Inherit (or empty speed/subtitle scale) use the
# base setting, and overrides not changed by the editor are preserved.
# Profile names must be non-empty and unique case-insensitively (Unicode-aware,
# including non-ASCII case variants) for new edits/saves; duplicates are rejected
# with a validation error instead of being silently dropped. Existing legacy
# files with blank or duplicate names are normalized on load by dropping blank
# names and later duplicate names with a warning while keeping the first profile
# for each name. Profile order is preserved because the earliest profile wins
# specificity ties.
[[profiles]]
name = "Anime"

[profiles.conditions]
media_kind = "video"           # video | audio
path_patterns = ["*/Anime/*"]  # case-insensitive *, ? wildcards
min_height = 720               # optional minimum video height
hdr_only = false
network_only = false

[profiles.overrides]
# hwdec = "nvdec"                # optional; omitted fields inherit base config
# deinterlace = "auto"           # off | auto | on
# tone_mapping = "spline"        # auto | clip | hable | reinhard | bt2390 | spline
# deband = true
# interpolation = true
# shaders = ["/path/to/shader.glsl"]
# audio_normalization = "ebu_r128" # off | dynamic | ebu_r128
# eq_preset = "vocal"            # flat | bass_boost | vocal | treble | cinema | rock | classical | electronic | custom
# speed = 1.25
# chapter_skip_mode = "auto_skip" # off | prompt | auto_skip
# subtitle_scale = 1.2
# preferred_audio_langs = "ja,zh"
# preferred_subtitle_langs = "zh,en"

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
override_ass = false        # apply configured style to ASS/SSA in player and export; false preserves authored style
preferred_languages = ""    # slang preference, e.g. "zh,chs,chi,sc,en"
secondary_color = "#FFFFFF" # bilingual secondary subtitle color (player and export burn-in)
secondary_pos = 10          # secondary vertical position 0..=100
secondary_scale = 1.0       # clamped 0.5..=2.5
secondary_bold = false      # secondary subtitle bold weight
# opensubtitles_api_key = "your-api-key"  # optional; never logged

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
replaygain_mode = "off"     # off | track | album
replaygain_preamp_db = 0.0  # clamped -12.0..=12.0
gapless_audio_mode = "weak" # off | weak | on
channel_mix = "auto"        # auto | stereo_downmix | mono | night_mode
crossfade_secs = 0.0        # clamped 0.0..=12.0

[[audio.eq_presets]]
name = "Warm"
bands = [2.0, 1.5, 1.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.5, 2.0]  # 10 ISO bands (31 Hz..16 kHz)

[chapter_skip]
mode = "prompt"             # off | prompt | auto_skip
intro_patterns = ["op", "opening", "intro", "prologue", "片头", "片头曲", "主题曲"]
outro_patterns = ["ed", "ending", "outro", "credits", "preview", "next episode", "片尾", "片尾曲", "下集预告"]

[screenshots]
format = "png"              # png | jpeg
# directory = "/path/to/screenshots"  # optional; default ~/Pictures/Lumina Player

[export]
# directory = "/path/to/exports"      # optional; default ~/Videos/Lumina Player
# ffmpeg_path = "/usr/bin/ffmpeg"     # optional; auto-detected on PATH and standard macOS locations (exports and video probes)
contact_sheet_grid = "3x3"            # 3x3 | 4x4 | 5x5
# Re-encoded clip exports can burn in the active subtitle. Subtitle burn-in maps the active
# delay and the [subtitles] styling (font, scale, pos, colors, border, bg_opacity, bold) and
# codepage (as ffmpeg `charenc` when not auto) into the ffmpeg subtitles filter; embedded text
# tracks are extracted to an owned temporary file first.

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
visualizer_mode = "spectrum_bars"  # off | spectrum_bars | waveform
dynamic_audio_backdrop = true      # derive audio backdrop gradient from cover art
close_to_tray = false              # hide to system tray on window close
show_remaining_time = false        # HUD seek bar shows remaining time instead of total duration

[network]
ytdl_enabled = true
# ytdl_path = "/usr/bin/yt-dlp"   # optional; auto-detected on PATH and standard macOS locations
ytdl_quality = "best"       # best | max1080p | max720p | max480p | audio_only; changing it reloads an active URI stream in place
# proxy = "http://127.0.0.1:8080"
# user_agent = "Lumina Player"
# referrer = "https://example.com"
cache_max_mib = 64          # clamped 16..=1024
readahead_secs = 30         # clamped 5..=600

[network.headers]
# Authorization = "Bearer ..."

[input]
swipe_seek = true           # horizontal / two-finger swipe seeking
pinch_zoom = true           # Ctrl+scroll and pinch-to-zoom video zoom
right_drag_gestures = true  # right-button drag brightness/volume/seek gestures

[advanced.extra_mpv_options]
# volume-max = "180"        # extra libmpv options (managed/blocklisted keys rejected)

# In the Settings editor, `[network.headers]` and
# `[advanced.extra_mpv_options]` are edited in multiline text areas using one
# `Name: Value` / `key = value` entry per line, so multiple entries round-trip
# on Save. Legacy semicolon-separated input is still accepted when the next
# entry is unambiguous: header names followed by `:` or mpv options shaped like
# `name = value` outside quotes. Semicolons inside header values, quoted mpv
# values, and (non-entry) unquoted mpv values are preserved.

[keybindings]
play_pause = "space"
open_url = "ctrl-u"
open_settings = "ctrl-,"
# ... any action from the keybindings table
```

Existing configuration files without the newer top-level fields (`auto_profiles_enabled`,
`[[profiles]]`, `hold_space_2x`, `hold_speed`, `library_auto_watch`, `desktop_notifications`),
`[input]`, `[advanced.extra_mpv_options]`, `seek_thumbnails`, `default_repeat_mode`,
`window_width`, `window_height`, `[video]` (including `deband`, `interpolation`,
`active_shaders`, `[[video.shader_presets]]`), `[audio]` (including `preferred_languages`,
ReplayGain, gapless, channel mix, crossfade and `[[audio.eq_presets]]`), `[screenshots]`,
`[export]`, `[danmaku]`, `[appearance]` (including visualizer, backdrop/tray and remaining-time options),
`[network]`, `[chapter_skip]` or extended `[subtitles]` fields (including secondary styling,
`preferred_languages` and `opensubtitles_api_key`) load with defaults, and out-of-range numeric
values are clamped on load. All 64 default keybindings are merged with user overrides. User GLSL
shaders live in `$XDG_CONFIG_HOME/lumina-player/shaders` (`.glsl` / `.hook`, discovered
deterministically). Screenshots default to `~/Pictures/Lumina Player` via the platform Pictures
directory, falling back to `$XDG_DATA_HOME/lumina-player/screenshots`; filenames are sanitized
and collision-free (`<title>-<timestamp>.<ext>`). Embedded audio artwork is cached under
`$XDG_DATA_HOME/lumina-player/artwork-cache/` (64 most recent files) for MPRIS2 `mpris:artUrl`.

`library.db` (schema v12) stores `playback_history` (resume position, preferred tracks, play
count, watched state and accumulated `total_watch_secs`), `playlists` / `playlist_items` (saved
queue and user playlists with CUE range boundaries), `bookmarks` (per-media timestamp bookmarks
with optional segment ranges/notes), `library_folders` (`id`, `path` unique, `added_at`,
`last_scanned_at`), `library_items` (`folder_id`, `uri` unique, title/artist/album, `media_kind`,
duration, nullable `video_width`/`video_height`, file size/modified fingerprints, `scanned_at`,
first-seen `added_at`, indexed by folder and `(media_kind, title)`), `library_folder_items`
(many-to-many memberships for nested/overlapping roots, idempotently backfilled from older
databases), `media_tags`, `favorites` (`uri` primary key, title, `media_kind`, `added_at`, indexed
newest-first), `custom_smart_playlists`, `custom_smart_playlist_folders` and app state.
`custom_smart_playlists` (added in v10 by the idempotent
`ensure_custom_smart_playlists_table` migration, extended in v11 by
`ensure_custom_smart_playlist_rule_columns`, and extended in v12 by
`ensure_custom_smart_playlist_scope_columns`) stores user-defined dynamic smart playlist rules:
unique `name`, `media_kind` (`any`/`video`/`audio`), `search_query` matched case-insensitively
against title/artist/album/URI with `%` and `_` escaped as literals, `watched`
(`any`/`unwatched`/`watched` using the same 90%-progress predicate as the Library), nullable
`min_play_count`, allowlisted `sort` (`recently_added`/`most_played`/`title`/`duration`),
`item_limit` (`1..=500`, default `50`), `tag` (comma-separated required tags, normalized with
`#` stripped and duplicates removed, matched case-insensitively against `media_tags`),
`require_all_tags` (boolean, default true; require every required tag instead of any),
`excluded_tags` (comma-separated tags; any matching tag excludes the item case-insensitively),
nullable `min_duration_secs`/`max_duration_secs`, nullable `added_within_days` (relative window
over `COALESCE(added_at, scanned_at)`), `resume` (`any`/`in_progress`/`not_in_progress` using the
same resume predicate as History), `folder_scope` (`any`/`all` over selected library folders),
and `created_at` / `updated_at` timestamps. The v12
`custom_smart_playlist_folders` join table (created idempotently by
`ensure_custom_smart_playlist_folders_table`) stores `(playlist_id, folder_id)` selections with
`ON DELETE CASCADE` only from playlist deletion; `folder_id` is intentionally not constrained to
`library_folders` so deleting a folder keeps a scoped rule scoped (matching no stale items via
`library_folder_items` membership rather than becoming unrestricted). Existing v1–v11 databases
migrate automatically to v12 without data loss; the v10 → v11 and v11 → v12 migrations are purely
additive and idempotent, with defaults preserving existing rules (no exclusions, require-all with
the existing single tag semantics, no folder selection).
