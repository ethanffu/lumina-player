# Keybindings and CLI

## Command-line interface

```text
lumina-player [OPTIONS] [MEDIA]...

Arguments:
  [MEDIA]...              Media files, folders or URLs to open

Options:
      --enqueue           Append media to the existing queue instead of replacing it
      --hwdec <MODE>      Hardware decoding mode: auto-safe, vaapi, nvdec, vulkan, videotoolbox, d3d11va, off
      --software-render   Force the software video renderer (same as LUMINA_RENDERER=sw)
  -h, --help              Print help
  -V, --version           Print version
```

`d3d11va` (alias `d3d11va-copy`; mpv value `d3d11va-copy`) is the Windows Direct3D 11 VA
copy-back mode added to the shared `HwDecMode` contract in #140. It is accepted by CLI/config
parsing, and an unsupported persisted/requested mode is normalized to `auto-safe` against the
active backend's advertised capabilities; the Windows `MpvBackend` hwdec capability wiring is a
follow-up and currently advertises only `auto-safe`/`off` (see `docs/CONFIGURATION.md`).

Environment variables:

| Variable | Purpose |
| :--- | :--- |
| `LUMINA_RENDERER=sw` | Force the libmpv software renderer instead of headless EGL/OpenGL |
| `LUMINA_CONFIG_DIR` / `LUMINA_DATA_DIR` | Override config / data directories (portable or test runs) |
| `LUMINA_SOCKET` | Override the single-instance IPC socket path |
| `LUMINA_NO_IPC=1` | Disable single-instance forwarding (debug / tests) |
| `RUST_LOG` | `tracing` filter (default: `warn` + info for Lumina crates) |

## Keybindings

Each row lists the corresponding `[keybindings]` TOML action key. Combined rows map left/right or
paired actions to their individual config keys, separated by `/`.

| Key | Action | Config Action |
| :--- | :--- | :--- |
| `Space` | Play / pause | `play_pause` |
| `Left` / `Right` | Seek -5 s / +5 s | `seek_backward` / `seek_forward` |
| `Shift+Left` / `Shift+Right` | Seek -30 s / +30 s | `seek_backward_large` / `seek_forward_large` |
| `Up` / `Down`, mouse wheel | Volume +5% / -5% | `volume_up` / `volume_down` |
| `M` | Mute / unmute | `mute` |
| `F` or double-click video | Toggle fullscreen | `fullscreen` |
| `Esc` | Exit fullscreen (or close menu / sidebar / stats) | `exit_fullscreen` |
| `[` / `]` | Speed -0.25x / +0.25x (0.25x–4.0x) | `speed_down` / `speed_up` |
| `Backspace` | Reset speed to 1.0x | `speed_reset` |
| `V` | Cycle primary subtitle (Off → tracks) | `cycle_subtitle` |
| `Shift+V` | Cycle secondary (bilingual) subtitle | `cycle_secondary_subtitle` |
| `A` | Cycle audio track | `cycle_audio` |
| `Z` / `X` | Subtitle delay -0.1 s / +0.1 s | `subtitle_delay_down` / `subtitle_delay_up` |
| `I` | Toggle media / hardware diagnostics overlay | `stats` |
| `L` | Toggle playlist / library / favorites / saved / history / transcript sidebar | `toggle_sidebar` |
| `Ctrl+O` | Open file dialog | `open_file` |
| `Ctrl+U` | Open URL / network stream | `open_url` |
| `Ctrl+,` | Open Settings panel | `open_settings` |
| `N` / `P` | Next / previous item | `next` / `previous` |
| `PageUp` / `PageDown` | Previous / next chapter | `chapter_prev` / `chapter_next` |
| `B` / `Shift+B` | Cycle A-B loop (`A → A–B → Clear`) / clear A-B loop | `ab_loop` / `ab_loop_clear` |
| `S` / `Shift+S` | Screenshot with subtitles / video-only screenshot | `screenshot` / `screenshot_video` |
| `.` / `,` | Step one frame forward / backward (when paused on video) | `frame_step_forward` / `frame_step_backward` |
| `Shift+Z` / `Shift+X` | Audio delay -0.05 s / +0.05 s | `audio_delay_down` / `audio_delay_up` |
| `R` | Rotate video 90° | `rotate_video` |
| `T` | Toggle always-on-top (X11; opens compositor menu on Wayland) | `toggle_always_on_top` |
| `Ctrl+D` | Add timestamp bookmark at current position | `add_bookmark` |
| `K` | Toggle bookmarks menu | `toggle_bookmarks` |
| `Y` | Toggle synchronized lyrics in the audio view | `toggle_lyrics` |
| `Alt+[` / `Alt+]` | Lyrics offset -0.5 s / +0.5 s | `lyrics_offset_down` / `lyrics_offset_up` |
| `Alt+R` | Toggle sentence repeat for the active subtitle/transcript cue | `toggle_sentence_repeat` |
| `Ctrl+M` | Toggle Mini Player (`Esc` exits when no menu/modal is open) | `toggle_mini_player` |
| `Ctrl+F` | Open Global Search (queue / library / favorites / history / saved playlists) | `global_search` |
| `H` | Toggle favorite for the currently loaded media | `toggle_favorite` |
| `Ctrl+=` / `Ctrl+-` | Video zoom in / out | `zoom_in` / `zoom_out` |
| `Ctrl+0` | Reset video zoom to 100% | `zoom_reset` |
| `D` | Cycle deinterlace mode (`Off` → `Auto` → `On`) | `cycle_deinterlace` |
| `Shift+G` / `Shift+F` | Subtitle scale up / down | `subtitle_scale_up` / `subtitle_scale_down` |
| `Ctrl+T` | Toggle Sleep Timer menu | `toggle_sleep_timer` |
| `U` | Toggle subtitle visibility (`sub-visibility`) | `toggle_sub_visibility` |
| `Ctrl+Left` / `Ctrl+Right` | Previous / next subtitle cue (`sub-seek`) | `sub_seek_prev` / `sub_seek_next` |
| `Shift+D` | Toggle debanding | `toggle_deband` |
| `Ctrl+I` | Open Media Info inspector | `open_media_info` |
| `G` | Skip active intro/outro chapter (or explicit current match) | `skip_chapter` |
| `Shift+C` | Cycle video crop (`Off` → `Auto` → `2.35:1` → `16:9` → `4:3`) | `cycle_video_crop` |
| `Shift+N` | Toggle local danmaku overlay | `toggle_danmaku` |
| `Ctrl+P` | Cycle playback profile | `cycle_profile` |
| `Ctrl+Shift+P` | Open command palette | `open_command_palette` |
| `Ctrl+Q` | Quit | `quit` |

Single left-click on the video/audio stage toggles playback and double-click toggles fullscreen
without toggling playback; right-click opens the stage context menu. Hovering the seek bar previews the timestamp, chapter,
nearest bookmark and a decoded thumbnail for local videos; lyrics lines are clickable to seek.
Playlist rows reorder by dragging the grip handle. The sidebar has six tabs: Playlist, Library,
Favorites, Saved, History and Transcript. All shortcuts can be overridden under
`[keybindings]` in the configuration file.
