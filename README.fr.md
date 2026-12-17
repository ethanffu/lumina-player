# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | Français | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

Un lecteur multimédia natif et rapide, multiplateforme, construit avec **Rust**, **GPUI 0.3** et **libmpv**.

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player fournit un MVP Linux complet (Wayland + X11) avec décodage matériel, une interface
moderne de style IINA, une intégration au bureau via MPRIS2 et les quatre formats de paquets Linux,
tandis que son architecture est pensée en couches dès le départ pour Windows, macOS et HarmonyOS NEXT.

- **Nom de l'application / binaire** : `Lumina Player` / `lumina-player`
- **ID de l'application** : `io.github.ethanffu.LuminaPlayer`
- **Licence** : Apache-2.0 (liaison dynamique avec `libmpv.so.2` sous LGPL-2.1 pour une conformité de licence irréprochable)

## Points forts

- **Pipeline vidéo GPU et décodage matériel** : rendu headless EGL + OpenGL FBO avec lecture PBO
  asynchrone en double tampon, repli logiciel et bascule en direct entre les modes `auto-safe`,
  VA-API, NVDEC, Vulkan Video et le mode entièrement logiciel.
- **Outils avancés pour les sous-titres** : découverte automatique des sous-titres externes, extraction
  du texte des sous-titres intégrés, détection des pages de code CJK, rendu GPU ASS/SSA, sous-titres
  doubles, réglage des styles et répétition de phrase en direct, recherche dans le texte des
  sous-titres, recherche en ligne de sous-titres, remplacement du codage, écriture différée des
  décalages pour `.srt`/`.vtt`/`.ass`/`.ssa` avec protection du cache extrait et superposition locale
  de danmaku.
- **Moteur audio audiophile** : variation de vitesse sans perte de hauteur, égaliseur ISO 10 bandes
  avec préréglages, préréglages d'égaliseur personnalisés, ReplayGain, lecture sans coupure, fondu
  enchaîné, mixage des canaux, normalisation de la sonorité, changement de périphérique de sortie,
  lecture de feuilles CUE, paroles LRC synchronisées (locales et en ligne) et visualiseur audio en
  direct.
- **Bibliothèque multimédia et organisation** : bibliothèque SQLite avec surveillance des dossiers,
  grille d'affiches, étiquettes, état de visionnage, favoris, recherche globale, listes de lecture
  enregistrées, historique, reprise de lecture, signets et profils de lecture.
- **Contrôles de lecture et vidéo** : vignettes au survol de la barre de progression, chapitres et
  boucle A-B, saut intelligent des introductions/génériques de fin, recadrage/zoom/panoramique/rotation/retournement
  vidéo, désentrelacement, mappage tonal HDR, piles de shaders GLSL avec préréglages, avance image par
  image, captures d'écran, export de clips/GIF/WebP et planches de contact.
- **Intégration au bureau** : contrôles MPRIS2, inhibition de la veille, IPC mono-instance, boîtes de
  dialogue xdg portal, zone de notification, notifications du bureau, fenêtre toujours au premier plan
  sous X11, minuteur de sommeil et actions après lecture.
- **Interface moderne** : HUD sombre de style IINA, mini-lecteur, palette de commandes, panneau de
  paramètres, localisation English / 简体中文, thèmes, couleurs d'accent et gestes du pavé
  tactile/de la souris.

Consultez [docs/FEATURES.md](docs/FEATURES.md) pour la référence complète des fonctionnalités.

## Documentation

| Document | Contenu |
| :--- | :--- |
| [Fonctionnalités](docs/FEATURES.md) | Détails complets des fonctionnalités, moteur audio, outils d'étude des sous-titres, profils, surveillance de la bibliothèque |
| [Raccourcis clavier et CLI](docs/KEYBINDINGS.md) | Table complète des raccourcis clavier, référence CLI et variables d'environnement |
| [Configuration](docs/CONFIGURATION.md) | Référence complète de `config.toml` et répertoires de données |
| [Architecture](docs/ARCHITECTURE.md) | Organisation de l'espace de travail, frontières des couches, pipeline vidéo, intégration au bureau Linux, feuille de route |
| [Empaquetage](docs/PACKAGING.md) | Quatre formats de paquets Linux, vérification des artefacts, notes sur glibc/CI, conformité des licences |
| [Tests](docs/TESTING.md) | Tests automatisés et liste de contrôle de vérification manuelle sous Linux Wayland |

## Organisation du dépôt

```text
crates/
├── lumina-core/          # cœur Rust pur : état, playlist, stockage, métadonnées, paroles, configuration, bibliothèque
├── lumina-backend-mpv/   # moteur libmpv, moteur de rendu EGL/PBO, repli logiciel, vignettes
├── lumina-platform/      # MPRIS2, inhibition de veille, IPC, boîtes de dialogue xdg portal, zone de notification, surveillance, EWMH
├── lumina-ui/            # vue du lecteur GPUI 0.3 + gpui-component, HUD, fenêtres modales, paramètres
└── lumina-app/           # binaire `lumina-player`, CLI, métadonnées d'empaquetage
assets/                   # icône SVG, entrée .desktop, métadonnées AppStream
packaging/                # PKGBUILD Arch, script AppImage, orchestrateur d'empaquetage, utilitaires Docker
docs/                     # documentation détaillée sur les fonctionnalités, raccourcis, configuration, architecture, empaquetage et tests
.github/workflows/        # validation CI et matrice de publication pour les distributions
```

Consultez [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) pour les frontières des couches, le pipeline de
présentation vidéo et la feuille de route multiplateforme.

## Compilation et exécution (Linux)

Prérequis : Rust 1.95+ (testé avec 1.100), `cargo` et les bibliothèques système ci-dessous.

Besoins système (noms des paquets Arch) : `mpv` (pour `libmpv.so.2`), `vulkan-icd-loader`, `wayland`,
`libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `expat` ; outils de compilation `rust` (1.95+,
testé avec 1.100), `cargo`, `pkg-config`/`clang` selon les besoins des dépendances de GPUI.

```bash
cargo build --release
./target/release/lumina-player [MEDIA...]       # ou cargo run --release -- [MEDIA...]
```

Prérequis Linux sur Arch / Debian / Fedora :

```bash
# Arch
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig freetype2 expat
# Debian/Ubuntu 24.04+ (compilation ; requiert libmpv2 / libmpv.so.2)
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora (compilation)
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

## Utilisation rapide

```bash
# Ouvrir des fichiers ou des dossiers
lumina-player ~/Videos/movie.mkv
lumina-player --enqueue ~/Music/album/*.flac
lumina-player --hwdec vaapi video.webm
lumina-player --software-render video.mp4

# Ouvrir un flux réseau
lumina-player "https://example.com/stream.m3u8"
```

Commandes courantes :

| Touche | Action |
| :--- | :--- |
| `Space` | Lecture / pause |
| `Left` / `Right` | Reculer de 5 s / avancer de 5 s |
| `Up` / `Down` | Volume +5% / -5% |
| `F` | Basculer en plein écran |
| `V` / `Shift+V` | Passer au sous-titre principal / secondaire |
| `A` | Changer de piste audio |
| `L` | Afficher/masquer la barre latérale |
| `Ctrl+O` / `Ctrl+U` | Ouvrir un fichier / ouvrir une URL |
| `Ctrl+,` | Ouvrir les paramètres |
| `Ctrl+F` | Recherche globale |
| `Ctrl+M` | Basculer le Mini Player |
| `Ctrl+I` | Inspecteur d'informations multimédias |
| `Ctrl+Shift+P` | Palette de commandes |
| `I` | Superposition de diagnostic |

Tous les raccourcis, drapeaux CLI et options de personnalisation sont documentés dans
[docs/KEYBINDINGS.md](docs/KEYBINDINGS.md).

```bash
# Formatage, lint et tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## Contribution

Les contributions, rapports de bogues et demandes de fonctionnalités sont bienvenus. Consultez
[CONTRIBUTING.md](CONTRIBUTING.md) et [SECURITY.md](SECURITY.md) avant de participer.

## Licence

Apache License 2.0 — voir [LICENSE](LICENSE) et [NOTICE](NOTICE).
