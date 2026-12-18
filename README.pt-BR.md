# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | Português (Brasil)

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

O Lumina Player (`lumina-player`, ID do aplicativo `io.github.ethanffu.LuminaPlayer`) é um player de
mídia nativo e rápido, multiplataforma, criado com **Rust**, **GPUI 0.3** e **libmpv**.

## Status das plataformas

- **Linux** — alvo de desktop pronto (MVP; Wayland + X11): decodificação por hardware, integração de desktop MPRIS2, bandeja do sistema, notificações e quatro formatos de pacote ([empacotamento](docs/PACKAGING.md)).
- **Windows** — em andamento: a verificação de compilação do workspace roda na CI; os módulos de plataforma e a conexão à ponte estão avançando, enquanto o empacotamento e a validação em dispositivos ainda estão pendentes ([docs/WINDOWS.md](docs/WINDOWS.md)).
- **macOS** — em andamento: a verificação de compilação do workspace e os testes headless do renderizador por software rodam na CI; os módulos de plataforma e a conexão à ponte estão avançando, enquanto a validação em dispositivos, o empacotamento e a assinatura ainda estão planejados ([docs/MACOS.md](docs/MACOS.md)).
- **HarmonyOS NEXT** — em andamento: shell ArkUI Stage e crates AVPlayer/bridge com verificação de compilação OHOS na CI; o empacotamento HAP está adiado ([ohos/README.md](ohos/README.md)).

## Destaques

- **Vídeo e reprodução**: pipeline GPU EGL/OpenGL com fallback por software, troca ao vivo entre VA-API, NVDEC, Vulkan Video e decodificação por software, miniaturas ao passar o mouse na barra de busca, mapeamento de tons HDR, shaders GLSL, avanço quadro a quadro, capturas de tela e exportação de clipes/GIF/WebP.
- **Legendas e ferramentas de estudo**: descoberta automática de legendas externas, extração de legendas incorporadas, legendas duplas, estilos ao vivo, gravação de atrasos, transcrições pesquisáveis, repetição de frases, busca de legendas online e danmaku local.
- **Áudio para audiófilos**: velocidade preservando o tom, equalizador ISO de 10 bandas, ReplayGain/normalização de loudness, reprodução sem lacunas, crossfade, troca de dispositivo de saída, folhas CUE, letras LRC sincronizadas e visualizador ao vivo.
- **Biblioteca e desktop**: biblioteca SQLite com monitoramento de pastas, tags, favoritos, histórico, retomada, marcadores e perfis de reprodução; MPRIS2, bandeja, notificações, IPC de instância única, Mini Player, paleta de comandos e interface em English / 简体中文.

Consulte [docs/FEATURES.md](docs/FEATURES.md) para a referência completa de recursos, [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md) para atalhos e opções de CLI, e [docs/CONFIGURATION.md](docs/CONFIGURATION.md) para `config.toml` e diretórios de dados.

## Compilação e execução (Linux)

Requer Rust 1.100+ (MSRV 1.100; edição 2024), `cargo` e bibliotecas do sistema Linux para GPUI, libmpv e integração com o desktop (listas completas de pacotes para Arch/Debian/Fedora em [CONTRIBUTING.md](CONTRIBUTING.md#system-dependencies)).

```bash
cargo build --release --locked
./target/release/lumina-player [MEDIA...]   # ou: cargo run --release --locked -- [MEDIA...]
```

Use `lumina-player --help` para as opções de CLI, `LUMINA_RENDERER=sw` ou `--software-render` para forçar o renderizador por software, e `cargo test --workspace --locked` para rodar os testes. Consulte [docs/PACKAGING.md](docs/PACKAGING.md), [docs/TESTING.md](docs/TESTING.md) e a documentação das plataformas para empacotamento, verificação e configuração das plataformas.

## Documentação

| Documento | Conteúdo |
| :--- | :--- |
| [Arquitetura](docs/ARCHITECTURE.md) | Estrutura do workspace, limite de camadas, pipeline de vídeo, contratos de plataforma, roteiro |
| [Recursos](docs/FEATURES.md) | Referência completa de recursos, motor de áudio, ferramentas de legendas, biblioteca, configurações |
| [Configuração](docs/CONFIGURATION.md) | Referência de `config.toml` e diretórios de dados |
| [Atalhos e CLI](docs/KEYBINDINGS.md) | Todos os atalhos, opções de CLI e variáveis de ambiente |
| [Testes](docs/TESTING.md) | Testes automatizados e checklist manual de Linux Wayland |
| [Propriedade](docs/OWNERSHIP.md) | Propriedade de caminhos e contratos de interface multiplataforma |
| [Empacotamento](docs/PACKAGING.md) | Formatos de pacote Linux, verificação de artefatos, notas de glibc/CI, conformidade de licenças |
| [Windows](docs/WINDOWS.md) · [macOS](docs/MACOS.md) · [HarmonyOS](ohos/README.md) | Status das plataformas, contratos e planos |
| [Contribuição](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [Segurança](SECURITY.md) | Fluxo de contribuição, histórico de versões e relato de vulnerabilidades |

## Contribuição e licença

Contribuições, relatos de bugs e pedidos de recursos são bem-vindos; consulte
[CONTRIBUTING.md](CONTRIBUTING.md) e [SECURITY.md](SECURITY.md) antes de participar.

Apache License 2.0 — consulte [LICENSE](LICENSE) e [NOTICE](NOTICE). O Lumina Player vincula
dinamicamente `libmpv.so.2` sob LGPL-2.1-or-later; veja a [conformidade de licenças](docs/PACKAGING.md#license-compliance).
