# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | Deutsch | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player (`lumina-player`, App-ID `io.github.ethanffu.LuminaPlayer`) ist ein schneller, nativer
plattformübergreifender Mediaplayer, entwickelt mit **Rust**, **GPUI 0.3** und **libmpv**.

## Plattformstatus

- **Linux** — fertiges Desktop-Ziel (MVP; Wayland + X11): Hardware-Dekodierung, MPRIS2-Desktop-Integration, System-Tray, Benachrichtigungen und vier Paketformate ([Packaging](docs/PACKAGING.md)).
- **Windows** — in Arbeit: Workspace-Kompilierprüfung läuft in der CI; Plattformmodule und Bridge-Anbindung schreiten voran, während Packaging und Gerätevalidierung noch ausstehen ([docs/WINDOWS.md](docs/WINDOWS.md)).
- **macOS** — in Arbeit: Workspace-Kompilierprüfung und Headless-Tests des Software-Renderers laufen in der CI; Plattformmodule und Bridge-Anbindung schreiten voran, während Gerätevalidierung, Packaging sowie Signierung noch geplant sind ([docs/MACOS.md](docs/MACOS.md)).
- **HarmonyOS NEXT** — in Arbeit: ArkUI-Stage-Shell sowie AVPlayer-/Bridge-Crates mit OHOS-Kompilierprüfung in der CI; HAP-Packaging ist zurückgestellt ([ohos/README.md](ohos/README.md)).

## Highlights

- **Video & Wiedergabe**: GPU-Pipeline mit EGL/OpenGL und Software-Fallback, Live-Umschaltung zwischen VA-API, NVDEC, Vulkan Video und Software-Dekodierung, Vorschaubilder beim Überfahren der Fortschrittsleiste, HDR-Tonemapping, GLSL-Shader, Einzelschritt, Screenshots und Clip-/GIF-/WebP-Export.
- **Untertitel & Lernwerkzeuge**: automatische Erkennung externer Untertitel, Extraktion eingebetteter Untertitel, Dual-Untertitel, Live-Stilanpassung, Zurückschreiben von Verzögerungen, durchsuchbare Transkripte, Satzwiederholung, Online-Untertitelsuche und lokales Danmaku.
- **Audiophile Audio-Engine**: Wiedergabe mit variabler Geschwindigkeit bei erhaltener Tonhöhe, 10-Band-ISO-Equalizer, ReplayGain/Lautheitsnormalisierung, nahtlose Wiedergabe, Crossfade, Umschaltung des Ausgabegeräts, CUE-Sheets, synchronisierte LRC-Texte und Live-Visualizer.
- **Mediathek & Desktop**: SQLite-Mediathek mit Ordnerüberwachung, Tags, Favoriten, Verlauf, Fortsetzen, Lesezeichen und Wiedergabeprofilen; MPRIS2, Tray, Benachrichtigungen, Single-Instance-IPC, Mini Player, Befehlspalette und Oberfläche auf English / 简体中文.

Die vollständige Funktionsreferenz finden Sie in [docs/FEATURES.md](docs/FEATURES.md), alle Tastenkürzel und CLI-Parameter in [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md) sowie `config.toml` und Datenverzeichnisse in [docs/CONFIGURATION.md](docs/CONFIGURATION.md).

## Bauen & Ausführen (Linux)

Erfordert Rust 1.100+ (MSRV 1.100; Edition 2024), `cargo` und Linux-Systembibliotheken für GPUI, libmpv und Desktop-Integration (vollständige Paketlisten für Arch/Debian/Fedora in [CONTRIBUTING.md](CONTRIBUTING.md#system-dependencies)).

```bash
cargo build --release --locked
./target/release/lumina-player [MEDIA...]   # oder: cargo run --release --locked -- [MEDIA...]
```

`lumina-player --help` zeigt die CLI-Optionen; `LUMINA_RENDERER=sw` oder `--software-render` erzwingt den Software-Renderer, und `cargo test --workspace --locked` führt die Tests aus. Informationen zu Packaging, Verifikation und Plattform-Einrichtung finden Sie in [docs/PACKAGING.md](docs/PACKAGING.md), [docs/TESTING.md](docs/TESTING.md) und den Plattformdokumenten.

## Dokumentation

| Dokument | Inhalt |
| :--- | :--- |
| [Architektur](docs/ARCHITECTURE.md) | Workspace-Layout, Schichtgrenze, Videopipeline, Plattformverträge, Roadmap |
| [Funktionen](docs/FEATURES.md) | Vollständige Funktionsreferenz, Audio-Engine, Untertitelwerkzeuge, Mediathek, Einstellungen |
| [Konfiguration](docs/CONFIGURATION.md) | Referenz für `config.toml` und Datenverzeichnisse |
| [Tastenkürzel & CLI](docs/KEYBINDINGS.md) | Alle Tastenkürzel, CLI-Optionen und Umgebungsvariablen |
| [Tests](docs/TESTING.md) | Automatisierte Tests und manuelle Checkliste für Linux Wayland |
| [Ownership](docs/OWNERSHIP.md) | Pfadzuständigkeiten und plattformübergreifende Schnittstellenverträge |
| [Packaging](docs/PACKAGING.md) | Linux-Paketformate, Artefaktprüfung, glibc/CI-Hinweise, Lizenzkonformität |
| [Windows](docs/WINDOWS.md) · [macOS](docs/MACOS.md) · [HarmonyOS](ohos/README.md) | Plattformstatus, Verträge und Pläne |
| [Mitwirken](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [Sicherheit](SECURITY.md) | Beitragsablauf, Versionshistorie und Meldung von Sicherheitslücken |

## Mitwirken & Lizenz

Beiträge, Fehlerberichte und Funktionswünsche sind willkommen; lesen Sie vor der Teilnahme
[CONTRIBUTING.md](CONTRIBUTING.md) und [SECURITY.md](SECURITY.md).

Apache License 2.0 — siehe [LICENSE](LICENSE) und [NOTICE](NOTICE). Lumina Player bindet
LGPL-2.1-or-later `libmpv.so.2` dynamisch ein; siehe [Lizenzkonformität](docs/PACKAGING.md#license-compliance).
