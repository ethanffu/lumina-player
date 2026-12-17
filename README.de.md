# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | Deutsch | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

Ein schneller, nativer plattformübergreifender Mediaplayer, entwickelt mit **Rust**, **GPUI 0.3** und **libmpv**.

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player bietet ein vollständiges Linux-MVP (Wayland + X11) mit Hardware-Dekodierung, einer
modernen Oberfläche im IINA-Stil, MPRIS2-Desktop-Integration und allen vier Linux-Paketformaten,
während die Architektur von Anfang an für Windows, macOS und HarmonyOS NEXT in Schichten aufgebaut ist.

- **App-Name / Binary**: `Lumina Player` / `lumina-player`
- **App-ID**: `io.github.ethanffu.LuminaPlayer`
- **Lizenz**: Apache-2.0 (dynamische Verknüpfung mit LGPL-2.1 `libmpv.so.2` für saubere Lizenzkonformität)

## Funktionshighlights

- **GPU-Videopipeline und Hardware-Dekodierung**: Headless-Rendering mit EGL + OpenGL FBO, asynchrones
  Double-Buffered-PBO-Readback, Software-Fallback und Live-Umschaltung zwischen `auto-safe`, VA-API,
  NVDEC, Vulkan Video und reinen Softwaremodi.
- **Leistungsstarke Untertitel-Werkzeuge**: automatische Erkennung externer Untertitel, Extraktion
  eingebetteter Untertiteltexte, CJK-Codepage-Erkennung, GPU-Rendering von ASS/SSA, Dual-Untertitel,
  Live-Stilanpassung und Wiederholung einzelner Sätze, Volltextsuche in Untertiteln,
  Online-Untertitelsuche, Codierungs-Überschreibungen, verzögertes Zurückschreiben von
  Verzögerungswerten für `.srt`/`.vtt`/`.ass`/`.ssa` mit Schutz des Extraktions-Caches und lokales
  Danmaku-Overlay.
- **Audiophiler Audio-Engine**: Wiedergabe mit variabler Geschwindigkeit bei erhaltener Tonhöhe,
  10-Band-ISO-Equalizer mit Presets, benutzerdefinierte EQ-Presets, ReplayGain, nahtlose Wiedergabe,
  Crossfade, Kanalmischung, Lautheitsnormalisierung, Umschaltung des Ausgabegeräts,
  CUE-Sheet-Wiedergabe, synchronisierte LRC-Texte (lokal und online) und ein Live-Audiovisualizer.
- **Mediathek und Workflow**: SQLite-basierte Mediathek mit Ordnerüberwachung, Poster-Raster, Tags,
  Gesehen-Status, Favoriten, globaler Suche, gespeicherten Wiedergabelisten, Verlauf, Fortsetzen der
  Wiedergabe, Lesezeichen und Wiedergabeprofilen.
- **Wiedergabe- und Videosteuerung**: Vorschaubilder beim Überfahren der Fortschrittsleiste, Kapitel
  und A-B-Schleife, intelligentes Überspringen von Intro/Outro,
  Video-Zuschneiden/Zoomen/Verschieben/Drehen/Spiegeln, Deinterlacing, HDR-Tonemapping,
  GLSL-Shader-Stapel mit Presets, Einzelschritt, Screenshots, Clip-/GIF-/WebP-Export und Kontaktbögen.
- **Desktop-Integration**: MPRIS2-Steuerung, Idle-Inhibition, Single-Instance-IPC, xdg portal-Dialoge,
  System-Tray, Desktop-Benachrichtigungen, X11-Immer-im-Vordergrund, Sleep-Timer und Aktionen nach der
  Wiedergabe.
- **Moderne Oberfläche**: dunkles HUD im IINA-Stil, Mini Player, Befehlspalette, Einstellungsbereich,
  Lokalisierung English / 简体中文, Themes, Akzentfarben und Trackpad-/Mausgesten.

Die vollständige Funktionsreferenz finden Sie in [docs/FEATURES.md](docs/FEATURES.md).

## Dokumentation

| Dokument | Inhalt |
| :--- | :--- |
| [Funktionen](docs/FEATURES.md) | Vollständige Funktionsdetails, audiophiler Audio-Engine, Untertitel-Lernwerkzeuge, Profile, Überwachung der Mediathek |
| [Tastenkürzel und CLI](docs/KEYBINDINGS.md) | Vollständige Tastenkürzel-Tabelle, CLI-Referenz und Umgebungsvariablen |
| [Konfiguration](docs/CONFIGURATION.md) | Vollständige Referenz für `config.toml` und Datenverzeichnisse |
| [Architektur](docs/ARCHITECTURE.md) | Workspace-Layout, Schichtgrenze, Videopipeline, Linux-Desktop-Integration, Roadmap |
| [Packaging](docs/PACKAGING.md) | Vier Linux-Paketformate, Artefaktprüfung, Hinweise zu glibc/CI, Lizenzkonformität |
| [Tests](docs/TESTING.md) | Automatisierte Tests und die manuelle Verifikations-Checkliste für Linux Wayland |

## Repository-Aufbau

```text
crates/
├── lumina-core/          # reiner Rust-Kern: Zustand, Playlist, Speicher, Metadaten, Liedtexte, Konfiguration, Mediathek
├── lumina-backend-mpv/   # libmpv-Engine, EGL/PBO-Renderer, Software-Fallback, Vorschaubilder
├── lumina-platform/      # MPRIS2, Idle-Inhibition, IPC, xdg portal-Dialoge, Tray, Watcher, EWMH
├── lumina-ui/            # GPUI 0.3 + gpui-component: Player-Ansicht, HUD, Modals, Einstellungen
└── lumina-app/           # `lumina-player`-Binary, CLI, Packaging-Metadaten
assets/                   # SVG-Symbol, .desktop-Eintrag, AppStream-Metainformationen
packaging/                # Arch-PKGBUILD, AppImage-Skript, Packaging-Orchestrator, Docker-Helfer
docs/                     # ausführliche Dokumentation zu Funktionen, Tastenkürzeln, Konfiguration, Architektur, Packaging, Tests
.github/workflows/        # CI-Validierung und Release-Matrix für verschiedene Distributionen
```

Informationen zu Schichtgrenzen, Video-Präsentationspipeline und der Multi-Plattform-Roadmap finden Sie in
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Bauen und Ausführen (Linux)

Voraussetzungen: Rust 1.95+ (getestet mit 1.100), `cargo` und die unten aufgeführten
Systembibliotheken.

Systemanforderungen (Arch-Paketnamen): `mpv` (für `libmpv.so.2`), `vulkan-icd-loader`, `wayland`,
`libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `expat`; Build-Tools `rust` (1.95+, getestet mit
1.100), `cargo`, `pkg-config`/`clang` (je nach Bedarf der GPUI-Abhängigkeiten).

```bash
cargo build --release
./target/release/lumina-player [MEDIA...]       # oder cargo run --release -- [MEDIA...]
```

Linux-Voraussetzungen unter Arch / Debian / Fedora:

```bash
# Arch
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig freetype2 expat
# Debian/Ubuntu 24.04+ (Build; erfordert libmpv2 / libmpv.so.2)
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora (Build)
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

## Schnellstart

```bash
# Dateien oder Ordner öffnen
lumina-player ~/Videos/movie.mkv
lumina-player --enqueue ~/Music/album/*.flac
lumina-player --hwdec vaapi video.webm
lumina-player --software-render video.mp4

# Netzwerkstream öffnen
lumina-player "https://example.com/stream.m3u8"
```

Häufige Steuerungen:

| Taste | Aktion |
| :--- | :--- |
| `Space` | Wiedergabe / Pause |
| `Left` / `Right` | 5 s zurück / 5 s vor |
| `Up` / `Down` | Lautstärke +5% / -5% |
| `F` | Vollbild umschalten |
| `V` / `Shift+V` | Primären / sekundären Untertitel wechseln |
| `A` | Audiospur wechseln |
| `L` | Seitenleiste ein-/ausblenden |
| `Ctrl+O` / `Ctrl+U` | Datei öffnen / URL öffnen |
| `Ctrl+,` | Einstellungen öffnen |
| `Ctrl+F` | Globale Suche |
| `Ctrl+M` | Mini Player umschalten |
| `Ctrl+I` | Medieninfo-Inspektor |
| `Ctrl+Shift+P` | Befehlspalette |
| `I` | Diagnose-Overlay |

Alle Tastenkürzel, CLI-Flags und Anpassungsoptionen sind in
[docs/KEYBINDINGS.md](docs/KEYBINDINGS.md) dokumentiert.

```bash
# Formatieren, linten und testen
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## Mitwirken

Beiträge, Fehlerberichte und Funktionswünsche sind willkommen. Lesen Sie vor der Teilnahme
[CONTRIBUTING.md](CONTRIBUTING.md) und [SECURITY.md](SECURITY.md).

## Lizenz

Apache License 2.0 — siehe [LICENSE](LICENSE) und [NOTICE](NOTICE).
