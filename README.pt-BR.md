# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | Português (Brasil)

Um player de mídia nativo e rápido, multiplataforma, criado com **Rust**, **GPUI 0.3** e **libmpv**.

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

O Lumina Player oferece um MVP completo para Linux (Wayland + X11), com decodificação por hardware,
interface moderna no estilo IINA, integração com a área de trabalho via MPRIS2 e todos os quatro
formatos de pacote do Linux, enquanto sua arquitetura é organizada em camadas desde o início para
Windows, macOS e HarmonyOS NEXT.

- **Nome do aplicativo / binário**: `Lumina Player` / `lumina-player`
- **ID do aplicativo**: `io.github.ethanffu.LuminaPlayer`
- **Licença**: Apache-2.0 (linkagem dinâmica com `libmpv.so.2` sob LGPL-2.1 para conformidade limpa de licenças)

## Destaques de recursos

- **Pipeline de vídeo GPU e decodificação por hardware**: renderização headless EGL + OpenGL FBO com
  leitura assíncrona de PBO em double buffer, fallback em software e alternância ao vivo entre os
  modos `auto-safe`, VA-API, NVDEC, Vulkan Video e somente software.
- **Ferramentas avançadas de legenda**: descoberta automática de legendas externas, extração do texto
  de legendas incorporadas, detecção de página de código CJK, renderização GPU de ASS/SSA, legendas
  duplas, ajuste de estilo e repetição de frases ao vivo, busca no texto das legendas, busca de
  legendas on-line, substituição de codificação, gravação diferida de deslocamentos para
  `.srt`/`.vtt`/`.ass`/`.ssa` com proteção do cache extraído e sobreposição local de danmaku.
- **Motor de áudio audiófilo**: alteração de velocidade preservando o tom, equalizador ISO de 10
  bandas com predefinições, predefinições de equalizador personalizadas, ReplayGain, reprodução sem
  interrupções, crossfade, mixagem de canais, normalização de volume, troca de dispositivo de saída,
  reprodução de folhas CUE, letras LRC sincronizadas (locais e on-line) e visualizador de áudio ao
  vivo.
- **Biblioteca de mídia e fluxo de trabalho**: biblioteca baseada em SQLite com monitoramento de
  pastas, grade de pôsteres, tags, estado de visualização, favoritos, busca global, playlists salvas,
  histórico, retomada de reprodução, marcadores e perfis de reprodução.
- **Controles de reprodução e vídeo**: miniaturas ao passar o mouse na barra de progresso, capítulos
  e loop A-B, pulo inteligente de intro/outro,
  corte/zoom/panorâmica/rotação/espelhamento de vídeo, desentrelaçamento, mapeamento de tons HDR,
  pilhas de shaders GLSL com predefinições, avanço quadro a quadro, capturas de tela, exportação de
  clipes/GIF/WebP e folhas de contato.
- **Integração com a área de trabalho**: controles MPRIS2, inibição de ociosidade, IPC de instância
  única, diálogos do xdg portal, bandeja do sistema, notificações da área de trabalho, sempre no topo
  no X11, temporizador de sono e ações pós-reprodução.
- **Interface moderna**: HUD escuro no estilo IINA, Mini Player, paleta de comandos, painel de
  configurações, localização English / 简体中文, temas, cores de destaque e gestos de
  trackpad/mouse.

Consulte [docs/FEATURES.md](docs/FEATURES.md) para a referência completa de recursos.

## Documentação

| Documento | Conteúdo |
| :--- | :--- |
| [Recursos](docs/FEATURES.md) | Detalhes completos de recursos, motor de áudio audiófilo, ferramentas de estudo de legendas, perfis, monitoramento da biblioteca |
| [Atalhos de teclado e CLI](docs/KEYBINDINGS.md) | Tabela completa de atalhos de teclado, referência da CLI e variáveis de ambiente |
| [Configuração](docs/CONFIGURATION.md) | Referência completa de `config.toml` e diretórios de dados |
| [Arquitetura](docs/ARCHITECTURE.md) | Layout do workspace, limite de camadas, pipeline de vídeo, integração com a área de trabalho Linux, roteiro |
| [Empacotamento](docs/PACKAGING.md) | Quatro formatos de pacote do Linux, verificação de artefatos, notas sobre glibc/CI, conformidade de licenças |
| [Testes](docs/TESTING.md) | Testes automatizados e lista de verificação de validação manual no Linux Wayland |

## Estrutura do repositório

```text
crates/
├── lumina-core/          # núcleo Rust puro: estado, playlist, armazenamento, metadados, letras, configuração, biblioteca
├── lumina-backend-mpv/   # motor libmpv, renderizador EGL/PBO, fallback em software, miniaturas
├── lumina-platform/      # MPRIS2, inibição de ociosidade, IPC, diálogos do xdg portal, bandeja, observador, EWMH
├── lumina-ui/            # visualização do player GPUI 0.3 + gpui-component, HUD, modais, configurações
└── lumina-app/           # binário `lumina-player`, CLI, metadados de empacotamento
assets/                   # ícone SVG, entrada .desktop, metainformações AppStream
packaging/                # PKGBUILD do Arch, script do AppImage, orquestrador de empacotamento, utilitários Docker
docs/                     # documentação detalhada de recursos, atalhos de teclado, configuração, arquitetura, empacotamento e testes
.github/workflows/        # validação de CI e matriz de lançamento entre distribuições
```

Consulte [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) para o limite de camadas, o pipeline de
apresentação de vídeo e o roteiro multiplataforma.

## Compilação e execução (Linux)

Requisitos: Rust 1.95+ (testado com 1.100), `cargo` e as bibliotecas do sistema abaixo.

Requisitos do sistema (nomes dos pacotes Arch): `mpv` (para `libmpv.so.2`), `vulkan-icd-loader`,
`wayland`, `libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `expat`; ferramentas de compilação
`rust` (1.95+, testado com 1.100), `cargo`, `pkg-config`/`clang` conforme necessário pelas
dependências do GPUI.

```bash
cargo build --release
./target/release/lumina-player [MEDIA...]       # ou cargo run --release -- [MEDIA...]
```

Pré-requisitos no Linux para Arch / Debian / Fedora:

```bash
# Arch
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig freetype2 expat
# Debian/Ubuntu 24.04+ (compilação; requer libmpv2 / libmpv.so.2)
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora (compilação)
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

## Uso rápido

```bash
# Abrir arquivos ou pastas
lumina-player ~/Videos/movie.mkv
lumina-player --enqueue ~/Music/album/*.flac
lumina-player --hwdec vaapi video.webm
lumina-player --software-render video.mp4

# Abrir um stream de rede
lumina-player "https://example.com/stream.m3u8"
```

Controles comuns:

| Tecla | Ação |
| :--- | :--- |
| `Space` | Reproduzir / pausar |
| `Left` / `Right` | Retroceder 5 s / avançar 5 s |
| `Up` / `Down` | Volume +5% / -5% |
| `F` | Alternar tela cheia |
| `V` / `Shift+V` | Alternar legenda principal / secundária |
| `A` | Alternar faixa de áudio |
| `L` | Alternar barra lateral |
| `Ctrl+O` / `Ctrl+U` | Abrir arquivo / abrir URL |
| `Ctrl+,` | Abrir configurações |
| `Ctrl+F` | Busca global |
| `Ctrl+M` | Alternar Mini Player |
| `Ctrl+I` | Inspetor de informações de mídia |
| `Ctrl+Shift+P` | Paleta de comandos |
| `I` | Sobreposição de diagnóstico |

Todos os atalhos, sinalizadores da CLI e opções de personalização estão documentados em
[docs/KEYBINDINGS.md](docs/KEYBINDINGS.md).

```bash
# Formatar, lint e testar
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## Contribuição

Contribuições, relatórios de bugs e solicitações de recursos são bem-vindos. Consulte
[CONTRIBUTING.md](CONTRIBUTING.md) e [SECURITY.md](SECURITY.md) antes de participar.

## Licença

Apache License 2.0 — consulte [LICENSE](LICENSE) e [NOTICE](NOTICE).
