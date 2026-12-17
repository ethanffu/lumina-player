# Lumina Player

English | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

A fast, native cross-platform media player built with **Rust**, **GPUI 0.3** and **libmpv**.

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player delivers a complete Linux MVP (Wayland + X11) with hardware decoding, a modern
IINA-style interface, MPRIS2 desktop integration and all four Linux package formats, while the
architecture is layered from day one for Windows, macOS and HarmonyOS NEXT.

- **App name / binary**: `Lumina Player` / `lumina-player`
- **App ID**: `io.github.ethanffu.LuminaPlayer`
- **License**: Apache-2.0 (dynamically linking LGPL-2.1 `libmpv.so.2` for clean license compliance)

## Feature highlights

- **GPU video pipeline & hardware decoding**: headless EGL + OpenGL FBO rendering with
  asynchronous double-buffered PBO readback, software fallback, and live switching between
  `auto-safe`, VA-API, NVDEC, Vulkan Video and software-only modes.
- **Subtitle power tools**: automatic external subtitle discovery, embedded subtitle transcript
  extraction, CJK codepage detection, GPU ASS/SSA rendering, dual subtitles, live styling and cue
  sentence repeat, transcript search, online subtitle search, encoding overrides,
  `.srt`/`.vtt`/`.ass`/`.ssa` delay write-back with extracted-cache protection and a local danmaku
  overlay.
- **Audiophile audio engine**: pitch-preserving speed, 10-band ISO equalizer with presets, custom
  EQ presets, ReplayGain, gapless audio, crossfade, channel mix, loudness normalization, output
  device switching, CUE sheet playback, synchronized LRC lyrics (local and online) and a live
  audio visualizer.
- **Media library & workflow**: SQLite-backed library with folder watching, poster grid, tags,
  watched state, favorites, global search, saved playlists, history, resume playback, bookmarks
  and playback profiles.
- **Playback & video controls**: seek-bar hover thumbnails, chapters and A-B loop, smart
  intro/outro skipping, video crop/zoom/pan/rotate/flip, deinterlace, HDR tone mapping, GLSL
  shader stacks with presets, frame stepping, screenshots, clip/GIF/WebP export and contact
  sheets.
- **Desktop integration**: MPRIS2 controls, idle inhibition, single-instance IPC, xdg portal
  dialogs, system tray, desktop notifications, X11 always-on-top, sleep timer and post-playback
  actions.
- **Modern interface**: dark IINA-style HUD, Mini Player, command palette, Settings panel,
  English / 简体中文 localization, themes, accent colors and trackpad/mouse gestures.

See [docs/FEATURES.md](docs/FEATURES.md) for the complete feature reference.

## Documentation

| Document | Contents |
| :--- | :--- |
| [Features](docs/FEATURES.md) | Full feature details, audiophile engine, subtitle study tools, profiles, library watching |
| [Keybindings & CLI](docs/KEYBINDINGS.md) | Complete keybindings table, CLI reference and environment variables |
| [Configuration](docs/CONFIGURATION.md) | Full `config.toml` reference and data directories |
| [Architecture](docs/ARCHITECTURE.md) | Workspace layout, layering boundary, video pipeline, Linux desktop integration, roadmap |
| [Packaging](docs/PACKAGING.md) | Four Linux package formats, artifact verification, glibc/CI notes, license compliance |
| [Testing](docs/TESTING.md) | Automated tests and the manual Linux Wayland verification checklist |

## Repository layout

```text
crates/
├── lumina-core/          # Pure-Rust core: state, playlist, storage, metadata, lyrics, config, library
├── lumina-backend-mpv/   # libmpv engine, EGL/PBO renderer, software fallback, thumbnails
├── lumina-platform/      # MPRIS2, idle inhibit, IPC, portal dialogs, tray, watcher, EWMH
├── lumina-ui/            # GPUI 0.3 + gpui-component player view, HUD, modals, settings
└── lumina-app/           # `lumina-player` binary, CLI, packaging metadata
assets/                   # SVG icon, .desktop entry, AppStream metainfo
packaging/                # Arch PKGBUILD, AppImage script, packaging orchestrator, Docker helpers
docs/                     # Detailed feature, keybinding, configuration, architecture, packaging, testing docs
.github/workflows/        # CI validation and cross-distribution release matrix
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the layering boundary, video presentation
pipeline and multi-platform roadmap.

## Building and running (Linux)

Requirements: Rust 1.95+ (tested with 1.100), `cargo`, and the system libraries below.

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
# Debian/Ubuntu 24.04+ (build; requires libmpv2 / libmpv.so.2)
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora (build)
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

## Quick usage

```bash
# Open files or folders
lumina-player ~/Videos/movie.mkv
lumina-player --enqueue ~/Music/album/*.flac
lumina-player --hwdec vaapi video.webm
lumina-player --software-render video.mp4

# Open a network stream
lumina-player "https://example.com/stream.m3u8"
```

Common controls:

| Key | Action |
| :--- | :--- |
| `Space` | Play / pause |
| `Left` / `Right` | Seek -5 s / +5 s |
| `Up` / `Down` | Volume +5% / -5% |
| `F` | Toggle fullscreen |
| `V` / `Shift+V` | Cycle primary / secondary subtitle |
| `A` | Cycle audio track |
| `L` | Toggle sidebar |
| `Ctrl+O` / `Ctrl+U` | Open file / open URL |
| `Ctrl+,` | Open Settings |
| `Ctrl+F` | Global search |
| `Ctrl+M` | Toggle Mini Player |
| `Ctrl+I` | Media Info inspector |
| `Ctrl+Shift+P` | Command palette |
| `I` | Diagnostics overlay |

All shortcuts, CLI flags and customization options are documented in
[docs/KEYBINDINGS.md](docs/KEYBINDINGS.md).

```bash
# Format, lint and test
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## Contributing

Contributions, bug reports and feature requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md)
and [SECURITY.md](SECURITY.md) before participating.

## License

Apache License 2.0 — see [LICENSE](LICENSE) and [NOTICE](NOTICE).
