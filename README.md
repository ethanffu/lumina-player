# Lumina Player

English | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player (`lumina-player`, app ID `io.github.ethanffu.LuminaPlayer`) is a fast, native
cross-platform media player built with **Rust**, **GPUI 0.3** and **libmpv**.

## Platform status

- **Linux** — ready desktop target (MVP; Wayland + X11): hardware decoding, MPRIS2 desktop integration, system tray, notifications and four package formats ([packaging](docs/PACKAGING.md)).
- **Windows** — in progress: workspace compile check runs in CI; platform modules and bridge wiring are progressing, while packaging and device validation are still pending ([docs/WINDOWS.md](docs/WINDOWS.md)).
- **macOS** — in progress: workspace compile check and headless software-renderer tests run in CI; platform modules and bridge wiring are progressing, while device validation, packaging and signing are still planned ([docs/MACOS.md](docs/MACOS.md)).
- **HarmonyOS NEXT** — in progress: ArkUI Stage shell and AVPlayer/bridge crates with an OHOS compile check in CI; HAP packaging is deferred ([ohos/README.md](ohos/README.md)).

## Highlights

- **Video & playback**: GPU EGL/OpenGL pipeline with software fallback, live switching between VA-API, NVDEC, Vulkan Video and software decoding, seek-bar hover thumbnails, HDR tone mapping, GLSL shaders, frame stepping, screenshots and clip/GIF/WebP export.
- **Subtitles & study tools**: automatic external subtitle discovery, embedded subtitle extraction, dual subtitles, live styling, delay write-back, searchable transcripts, sentence repeat, online subtitle search and local danmaku.
- **Audiophile audio**: pitch-preserving speed, 10-band ISO equalizer, ReplayGain/loudness normalization, gapless playback, crossfade, output device switching, CUE sheets, synchronized LRC lyrics and a live visualizer.
- **Library & desktop**: SQLite library with folder watching, tags, favorites, history, resume, bookmarks and playback profiles; MPRIS2, tray, notifications, single-instance IPC, Mini Player, command palette and English / 简体中文 UI.

See [docs/FEATURES.md](docs/FEATURES.md) for the complete feature reference, [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md) for shortcuts and CLI flags, and [docs/CONFIGURATION.md](docs/CONFIGURATION.md) for `config.toml` and data directories.

## Build & run (Linux)

Requires Rust 1.100+ (MSRV 1.100; edition 2024), `cargo`, and Linux system libraries for GPUI, libmpv and desktop integration (full Arch/Debian/Fedora package lists in [CONTRIBUTING.md](CONTRIBUTING.md#system-dependencies)).

```bash
cargo build --release --locked
./target/release/lumina-player [MEDIA...]   # or: cargo run --release --locked -- [MEDIA...]
```

Use `lumina-player --help` for CLI options, `LUMINA_RENDERER=sw` or `--software-render` to force the software renderer, and `cargo test --workspace --locked` to run tests. See [docs/PACKAGING.md](docs/PACKAGING.md), [docs/TESTING.md](docs/TESTING.md) and the platform docs for packaging, verification and platform setup.

## Documentation

| Document | Contents |
| :--- | :--- |
| [Architecture](docs/ARCHITECTURE.md) | Workspace layout, layering boundary, video pipeline, platform contracts, roadmap |
| [Features](docs/FEATURES.md) | Complete feature reference, audio engine, subtitle tools, library, settings |
| [Configuration](docs/CONFIGURATION.md) | `config.toml` reference and data directories |
| [Keybindings & CLI](docs/KEYBINDINGS.md) | All shortcuts, CLI options and environment variables |
| [Testing](docs/TESTING.md) | Automated tests and manual Linux Wayland checklist |
| [Ownership](docs/OWNERSHIP.md) | Path ownership and cross-platform interface contracts |
| [Packaging](docs/PACKAGING.md) | Linux package formats, artifact verification, glibc/CI notes, license compliance |
| [Windows](docs/WINDOWS.md) · [macOS](docs/MACOS.md) · [HarmonyOS](ohos/README.md) | Platform status, contracts and plans |
| [Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [Security](SECURITY.md) | Contribution workflow, release history and vulnerability reporting |

## Contributing & license

Contributions, bug reports and feature requests are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md)
and [SECURITY.md](SECURITY.md) before participating.

Apache License 2.0 — see [LICENSE](LICENSE) and [NOTICE](NOTICE). Lumina Player dynamically links
LGPL-2.1-or-later `libmpv.so.2`; see [license compliance](docs/PACKAGING.md#license-compliance).
