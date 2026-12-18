# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | Español | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player (`lumina-player`, ID de la aplicación `io.github.ethanffu.LuminaPlayer`) es un
reproductor multimedia nativo y rápido para múltiples plataformas, construido con **Rust**,
**GPUI 0.3** y **libmpv**.

## Estado de las plataformas

- **Linux** — objetivo de escritorio listo (MVP; Wayland + X11): decodificación por hardware, integración de escritorio MPRIS2, bandeja del sistema, notificaciones y cuatro formatos de paquete ([empaquetado](docs/PACKAGING.md)).
- **Windows** — en desarrollo: la comprobación de compilación del espacio de trabajo se ejecuta en CI; los módulos de plataforma y la integración en el puente avanzan, mientras que el empaquetado y la validación en dispositivos siguen pendientes ([docs/WINDOWS.md](docs/WINDOWS.md)).
- **macOS** — en desarrollo: la comprobación de compilación del espacio de trabajo y las pruebas headless del renderizador por software se ejecutan en CI; los módulos de plataforma y la integración en el puente avanzan, mientras que la validación en dispositivos, el empaquetado y la firma siguen planificados ([docs/MACOS.md](docs/MACOS.md)).
- **HarmonyOS NEXT** — en desarrollo: shell ArkUI Stage y crates AVPlayer/bridge con una comprobación de compilación OHOS en CI; el empaquetado HAP está aplazado ([ohos/README.md](ohos/README.md)).

## Aspectos destacados

- **Vídeo y reproducción**: canalización GPU EGL/OpenGL con respaldo por software, cambio en vivo entre VA-API, NVDEC, Vulkan Video y decodificación por software, miniaturas al pasar el cursor por la barra de búsqueda, mapeo de tonos HDR, shaders GLSL, avance fotograma a fotograma, capturas de pantalla y exportación de clips/GIF/WebP.
- **Subtítulos y herramientas de estudio**: detección automática de subtítulos externos, extracción de subtítulos integrados, subtítulos duales, estilos en vivo, escritura de retardos, transcripciones con búsqueda, repetición de frases, búsqueda de subtítulos en línea y danmaku local.
- **Audio para audiófilos**: velocidad que preserva el tono, ecualizador ISO de 10 bandas, ReplayGain/normalización de sonoridad, reproducción sin cortes, fundido cruzado, cambio de dispositivo de salida, hojas CUE, letras LRC sincronizadas y visualizador en vivo.
- **Biblioteca y escritorio**: biblioteca SQLite con vigilancia de carpetas, etiquetas, favoritos, historial, reanudación, marcadores y perfiles de reproducción; MPRIS2, bandeja, notificaciones, IPC de instancia única, Mini Player, paleta de comandos e interfaz en English / 简体中文.

Consulte [docs/FEATURES.md](docs/FEATURES.md) para la referencia completa de funciones, [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md) para atajos y opciones de CLI, y [docs/CONFIGURATION.md](docs/CONFIGURATION.md) para `config.toml` y los directorios de datos.

## Compilación y ejecución (Linux)

Requiere Rust 1.100+ (MSRV 1.100; edición 2024), `cargo` y bibliotecas del sistema Linux para GPUI, libmpv e integración de escritorio (listas completas de paquetes para Arch/Debian/Fedora en [CONTRIBUTING.md](CONTRIBUTING.md#system-dependencies)).

```bash
cargo build --release --locked
./target/release/lumina-player [MEDIA...]   # o: cargo run --release --locked -- [MEDIA...]
```

Use `lumina-player --help` para ver las opciones de CLI, `LUMINA_RENDERER=sw` o `--software-render` para forzar el renderizador por software, y `cargo test --workspace --locked` para ejecutar las pruebas. Consulte [docs/PACKAGING.md](docs/PACKAGING.md), [docs/TESTING.md](docs/TESTING.md) y la documentación de plataformas para empaquetado, verificación y configuración de plataformas.

## Documentación

| Documento | Contenido |
| :--- | :--- |
| [Arquitectura](docs/ARCHITECTURE.md) | Estructura del espacio de trabajo, límite de capas, canalización de vídeo, contratos de plataforma, hoja de ruta |
| [Funciones](docs/FEATURES.md) | Referencia completa de funciones, motor de audio, herramientas de subtítulos, biblioteca, ajustes |
| [Configuración](docs/CONFIGURATION.md) | Referencia de `config.toml` y directorios de datos |
| [Atajos y CLI](docs/KEYBINDINGS.md) | Todos los atajos, opciones de CLI y variables de entorno |
| [Pruebas](docs/TESTING.md) | Pruebas automatizadas y lista de verificación manual de Linux Wayland |
| [Propiedad](docs/OWNERSHIP.md) | Propiedad de rutas y contratos de interfaz multiplataforma |
| [Empaquetado](docs/PACKAGING.md) | Formatos de paquete Linux, verificación de artefactos, notas de glibc/CI, cumplimiento de licencias |
| [Windows](docs/WINDOWS.md) · [macOS](docs/MACOS.md) · [HarmonyOS](ohos/README.md) | Estado de las plataformas, contratos y planes |
| [Contribuir](CONTRIBUTING.md) · [Cambios](CHANGELOG.md) · [Seguridad](SECURITY.md) | Flujo de contribución, historial de versiones y reporte de vulnerabilidades |

## Contribución y licencia

Las contribuciones, informes de errores y solicitudes de funciones son bienvenidos; consulte
[CONTRIBUTING.md](CONTRIBUTING.md) y [SECURITY.md](SECURITY.md) antes de participar.

Apache License 2.0 — consulte [LICENSE](LICENSE) y [NOTICE](NOTICE). Lumina Player enlaza
dinámicamente `libmpv.so.2` bajo LGPL-2.1-or-later; consulte el [cumplimiento de licencias](docs/PACKAGING.md#license-compliance).
