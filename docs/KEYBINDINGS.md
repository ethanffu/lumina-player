# Keybindings and CLI

## Command-line interface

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
