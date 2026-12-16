# Changelog

All notable changes to Lumina Player are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Initial open-source release preparation for Lumina Player 0.1.0.
- Native Linux desktop media player built with Rust, GPUI 0.3 and libmpv, targeting Wayland and X11.
- Headless EGL + OpenGL FBO video pipeline with asynchronous PBO readback and software renderer
  fallback.
- Hardware decoding modes (`auto-safe`, VA-API, NVDEC, Vulkan Video, off) with live switching.
- GPU-rendered ASS/SSA subtitles, automatic external subtitle discovery, CJK codepage detection,
  dual subtitles, live subtitle styling, searchable transcript sidebar, online subtitle search,
  manual encoding override and `.srt`/`.vtt`/`.ass`/`.ssa` delay write-back.
- Audio engine features: pitch-preserving speed, 10-band ISO equalizer and custom presets, custom
  channel mix, ReplayGain, gapless audio, crossfade, loudness normalization, output device
  switching, CUE sheet multi-track playback, synchronized local/online LRC lyrics and live audio
  visualizer.
- Media library with recursive scanning, folder watching, SQLite persistence, poster grid,
  tags, watched state, favorites, global search, history, resume playback, saved playlists and
  M3U/M3U8 import/export.
- Playback workflow tools: seek-bar hover thumbnails, timestamp and segment bookmarks, chapters,
  A-B loop, smart intro/outro skipping, playback profiles, command palette, hold-to-2x speed and
  continue-watching shelf.
- Video controls: zoom, pan, rotation, flip, aspect override, auto/manual crop, deinterlace, HDR
  tone mapping, GLSL shader stack and presets, frame stepping, screenshots, clip/GIF/WebP export,
  contact sheets and local Bilibili XML/JSON danmaku overlay.
- Mini Player, Settings panel, English and Simplified Chinese localization, themes, accent colors,
  HUD opacity/auto-hide presets, trackpad/mouse gestures, sleep timer with post-playback actions.
- Linux desktop integration: MPRIS2, idle inhibition, single-instance IPC, xdg portal dialogs,
  desktop MIME associations, AppStream metadata, StatusNotifierItem tray and desktop notifications.
- Packaging for four Linux formats: `.deb`, `.rpm`, `.pacman` and `.AppImage`, with artifact
  verification helpers and cross-distribution GitHub Actions workflows.
- Automated formatting, linting and workspace tests, plus headless libmpv integration tests.
- Open-source project documentation (`docs/`), contribution and security policies, issue templates
  and pull request template.

### Changed

- App ID standardized to `io.github.ethanffu.LuminaPlayer` and repository references updated to
  `ethanffu/lumina-player`.
- CI split into a `ci.yml` validation workflow and a tag/manual `release-linux.yml` packaging
  workflow.
