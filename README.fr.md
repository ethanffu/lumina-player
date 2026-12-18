# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | Français | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player (`lumina-player`, ID d'application `io.github.ethanffu.LuminaPlayer`) est un lecteur
multimédia natif et rapide, multiplateforme, construit avec **Rust**, **GPUI 0.3** et **libmpv**.

## État des plateformes

- **Linux** — cible de bureau prête (MVP ; Wayland + X11) : décodage matériel, intégration au bureau MPRIS2, zone de notification, notifications et quatre formats de paquets ([empaquetage](docs/PACKAGING.md)).
- **Windows** — en cours : la vérification de compilation de l'espace de travail s'exécute en CI ; les modules de plateforme et l'intégration au pont progressent, tandis que l'empaquetage et la validation sur appareil sont encore en attente ([docs/WINDOWS.md](docs/WINDOWS.md)).
- **macOS** — en cours : la vérification de compilation de l'espace de travail et les tests headless du rendu logiciel s'exécutent en CI ; les modules de plateforme et l'intégration au pont progressent, tandis que la validation sur appareil, l'empaquetage et la signature restent planifiés ([docs/MACOS.md](docs/MACOS.md)).
- **HarmonyOS NEXT** — en cours : shell ArkUI Stage et crates AVPlayer/bridge avec une vérification de compilation OHOS en CI ; l'empaquetage HAP est différé ([ohos/README.md](ohos/README.md)).

## Points forts

- **Vidéo et lecture** : pipeline GPU EGL/OpenGL avec repli logiciel, bascule en direct entre VA-API, NVDEC, Vulkan Video et décodage logiciel, miniatures au survol de la barre de progression, mappage tonal HDR, shaders GLSL, avance image par image, captures d'écran et export clip/GIF/WebP.
- **Sous-titres et outils d'étude** : découverte automatique des sous-titres externes, extraction des sous-titres intégrés, sous-titres doubles, styles en direct, écriture des décalages, transcriptions consultables, répétition de phrases, recherche de sous-titres en ligne et danmaku local.
- **Audio audiophile** : vitesse préservant la hauteur, égaliseur ISO 10 bandes, ReplayGain/normalisation de sonie, lecture sans interruption, fondu enchaîné, changement de périphérique de sortie, feuilles CUE, paroles LRC synchronisées et visualiseur en direct.
- **Bibliothèque et bureau** : bibliothèque SQLite avec surveillance des dossiers, tags, favoris, historique, reprise, signets et profils de lecture ; MPRIS2, zone de notification, notifications, IPC mono-instance, Mini Player, palette de commandes et interface en English / 简体中文.

Consultez [docs/FEATURES.md](docs/FEATURES.md) pour la référence complète des fonctionnalités, [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md) pour les raccourcis et options CLI, et [docs/CONFIGURATION.md](docs/CONFIGURATION.md) pour `config.toml` et les répertoires de données.

## Compilation et exécution (Linux)

Nécessite Rust 1.100+ (MSRV 1.100 ; édition 2024), `cargo` et les bibliothèques système Linux pour GPUI, libmpv et l'intégration au bureau (listes complètes des paquets pour Arch/Debian/Fedora dans [CONTRIBUTING.md](CONTRIBUTING.md#system-dependencies)).

```bash
cargo build --release --locked
./target/release/lumina-player [MEDIA...]   # ou : cargo run --release --locked -- [MEDIA...]
```

Utilisez `lumina-player --help` pour les options CLI, `LUMINA_RENDERER=sw` ou `--software-render` pour forcer le rendu logiciel, et `cargo test --workspace --locked` pour lancer les tests. Voir [docs/PACKAGING.md](docs/PACKAGING.md), [docs/TESTING.md](docs/TESTING.md) et la documentation des plateformes pour l'empaquetage, la vérification et la configuration des plateformes.

## Documentation

| Document | Contenu |
| :--- | :--- |
| [Architecture](docs/ARCHITECTURE.md) | Organisation de l'espace de travail, frontière des couches, pipeline vidéo, contrats de plateforme, feuille de route |
| [Fonctionnalités](docs/FEATURES.md) | Référence complète des fonctionnalités, moteur audio, outils de sous-titres, bibliothèque, réglages |
| [Configuration](docs/CONFIGURATION.md) | Référence de `config.toml` et répertoires de données |
| [Raccourcis et CLI](docs/KEYBINDINGS.md) | Tous les raccourcis, options CLI et variables d'environnement |
| [Tests](docs/TESTING.md) | Tests automatisés et liste de vérification manuelle Linux Wayland |
| [Propriété](docs/OWNERSHIP.md) | Propriété des chemins et contrats d'interface multiplateforme |
| [Empaquetage](docs/PACKAGING.md) | Formats de paquets Linux, vérification des artefacts, notes glibc/CI, conformité des licences |
| [Windows](docs/WINDOWS.md) · [macOS](docs/MACOS.md) · [HarmonyOS](ohos/README.md) | État des plateformes, contrats et plans |
| [Contribuer](CONTRIBUTING.md) · [Changements](CHANGELOG.md) · [Sécurité](SECURITY.md) | Workflow de contribution, historique des versions et signalement des vulnérabilités |

## Contribution et licence

Les contributions, rapports de bugs et demandes de fonctionnalités sont bienvenus ; consultez
[CONTRIBUTING.md](CONTRIBUTING.md) et [SECURITY.md](SECURITY.md) avant de participer.

Apache License 2.0 — voir [LICENSE](LICENSE) et [NOTICE](NOTICE). Lumina Player lie dynamiquement
`libmpv.so.2` sous LGPL-2.1-or-later ; voir la [conformité des licences](docs/PACKAGING.md#license-compliance).
