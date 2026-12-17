# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [Русский](README.ru.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | Español | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

Un reproductor multimedia nativo y rápido para múltiples plataformas, construido con **Rust**, **GPUI 0.3** y **libmpv**.

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player ofrece un MVP completo para Linux (Wayland + X11) con decodificación por hardware, una
interfaz moderna al estilo de IINA, integración de escritorio MPRIS2 y los cuatro formatos de paquetes
de Linux, mientras que su arquitectura está dividida en capas desde el primer día para Windows, macOS
y HarmonyOS NEXT.

- **Nombre de la aplicación / binario**: `Lumina Player` / `lumina-player`
- **ID de la aplicación**: `io.github.ethanffu.LuminaPlayer`
- **Licencia**: Apache-2.0 (enlace dinámico con `libmpv.so.2` bajo LGPL-2.1 para un cumplimiento limpio de las licencias)

## Aspectos destacados

- **Canalización de vídeo GPU y decodificación por hardware**: renderizado headless EGL + OpenGL FBO
  con lectura PBO asíncrona de doble búfer, respaldo por software y cambio en directo entre los modos
  `auto-safe`, VA-API, NVDEC, Vulkan Video y solo software.
- **Herramientas avanzadas de subtítulos**: detección automática de subtítulos externos, extracción de
  texto de subtítulos incrustados, detección de páginas de códigos CJK, renderizado GPU de ASS/SSA,
  subtítulos duales, ajuste de estilos y repetición de frases en directo, búsqueda en el texto de
  subtítulos, búsqueda de subtítulos en línea, anulaciones de codificación, escritura diferida de
  desfases para `.srt`/`.vtt`/`.ass`/`.ssa` con protección de la caché extraída y superposición local
  de danmaku.
- **Motor de audio audiófilo**: cambio de velocidad preservando el tono, ecualizador ISO de 10 bandas
  con preajustes, preajustes de ecualizador personalizados, ReplayGain, reproducción sin pausas,
  crossfade, mezcla de canales, normalización de sonoridad, cambio de dispositivo de salida,
  reproducción de hojas CUE, letras LRC sincronizadas (locales y en línea) y visualizador de audio en
  directo.
- **Biblioteca multimedia y flujo de trabajo**: biblioteca respaldada por SQLite con supervisión de
  carpetas, cuadrícula de pósteres, etiquetas, estado de visualización, favoritos, búsqueda global,
  listas de reproducción guardadas, historial, reanudación de reproducción, marcadores y perfiles de
  reproducción.
- **Controles de reproducción y vídeo**: miniaturas al pasar el cursor por la barra de progreso,
  capítulos y bucle A-B, omisión inteligente de introducción/cierre,
  recorte/zoom/desplazamiento/rotación/volteo de vídeo, desentrelazado, mapeo de tonos HDR, pilas de
  shaders GLSL con preajustes, avance fotograma a fotograma, capturas de pantalla, exportación de
  clips/GIF/WebP y hojas de contacto.
- **Integración con el escritorio**: controles MPRIS2, inhibición de inactividad, IPC de instancia
  única, diálogos de xdg portal, bandeja del sistema, notificaciones de escritorio, siempre encima en
  X11, temporizador de suspensión y acciones posteriores a la reproducción.
- **Interfaz moderna**: HUD oscuro al estilo de IINA, Mini Player, paleta de comandos, panel de
  ajustes, localización English / 简体中文, temas, colores de acento y gestos de panel
  táctil/ratón.

Consulte [docs/FEATURES.md](docs/FEATURES.md) para obtener la referencia completa de funciones.

## Documentación

| Documento | Contenido |
| :--- | :--- |
| [Funciones](docs/FEATURES.md) | Detalles completos de funciones, motor de audio audiófilo, herramientas de estudio de subtítulos, perfiles, supervisión de la biblioteca |
| [Atajos de teclado y CLI](docs/KEYBINDINGS.md) | Tabla completa de atajos de teclado, referencia de CLI y variables de entorno |
| [Configuración](docs/CONFIGURATION.md) | Referencia completa de `config.toml` y directorios de datos |
| [Arquitectura](docs/ARCHITECTURE.md) | Diseño del espacio de trabajo, límite de capas, canalización de vídeo, integración de escritorio en Linux, hoja de ruta |
| [Empaquetado](docs/PACKAGING.md) | Cuatro formatos de paquetes de Linux, verificación de artefactos, notas sobre glibc/CI, cumplimiento de licencias |
| [Pruebas](docs/TESTING.md) | Pruebas automatizadas y lista de verificación de validación manual en Linux Wayland |

## Estructura del repositorio

```text
crates/
├── lumina-core/          # núcleo Rust puro: estado, lista de reproducción, almacenamiento, metadatos, letras, configuración, biblioteca
├── lumina-backend-mpv/   # motor libmpv, renderizador EGL/PBO, respaldo por software, miniaturas
├── lumina-platform/      # MPRIS2, inhibición de inactividad, IPC, diálogos de xdg portal, bandeja, vigilante, EWMH
├── lumina-ui/            # vista del reproductor GPUI 0.3 + gpui-component, HUD, modales, ajustes
└── lumina-app/           # binario `lumina-player`, CLI, metadatos de empaquetado
assets/                   # icono SVG, entrada .desktop, metainformación AppStream
packaging/                # PKGBUILD de Arch, script de AppImage, orquestador de empaquetado, utilidades Docker
docs/                     # documentación detallada de funciones, atajos de teclado, configuración, arquitectura, empaquetado y pruebas
.github/workflows/        # validación de CI y matriz de publicación entre distribuciones
```

Consulte [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) para conocer el límite de capas, la canalización
de presentación de vídeo y la hoja de ruta multiplataforma.

## Compilación y ejecución (Linux)

Requisitos: Rust 1.95+ (probado con 1.100), `cargo` y las bibliotecas del sistema indicadas a
continuación.

Requisitos del sistema (nombres de paquetes de Arch): `mpv` (para `libmpv.so.2`),
`vulkan-icd-loader`, `wayland`, `libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `expat`;
herramientas de compilación `rust` (1.95+, probado con 1.100), `cargo`, `pkg-config`/`clang` según lo
requieran las dependencias de GPUI.

```bash
cargo build --release
./target/release/lumina-player [MEDIA...]       # o cargo run --release -- [MEDIA...]
```

Requisitos previos de Linux en Arch / Debian / Fedora:

```bash
# Arch
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig freetype2 expat
# Debian/Ubuntu 24.04+ (compilación; requiere libmpv2 / libmpv.so.2)
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora (compilación)
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

## Uso rápido

```bash
# Abrir archivos o carpetas
lumina-player ~/Videos/movie.mkv
lumina-player --enqueue ~/Music/album/*.flac
lumina-player --hwdec vaapi video.webm
lumina-player --software-render video.mp4

# Abrir un flujo de red
lumina-player "https://example.com/stream.m3u8"
```

Controles comunes:

| Tecla | Acción |
| :--- | :--- |
| `Space` | Reproducir / pausar |
| `Left` / `Right` | Retroceder 5 s / avanzar 5 s |
| `Up` / `Down` | Volumen +5% / -5% |
| `F` | Alternar pantalla completa |
| `V` / `Shift+V` | Cambiar subtítulo principal / secundario |
| `A` | Cambiar pista de audio |
| `L` | Mostrar/ocultar barra lateral |
| `Ctrl+O` / `Ctrl+U` | Abrir archivo / abrir URL |
| `Ctrl+,` | Abrir ajustes |
| `Ctrl+F` | Búsqueda global |
| `Ctrl+M` | Alternar Mini Player |
| `Ctrl+I` | Inspector de información multimedia |
| `Ctrl+Shift+P` | Paleta de comandos |
| `I` | Superposición de diagnóstico |

Todos los atajos, opciones de CLI y opciones de personalización están documentados en
[docs/KEYBINDINGS.md](docs/KEYBINDINGS.md).

```bash
# Formatear, lint y probar
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## Contribuir

Las contribuciones, informes de errores y solicitudes de funciones son bienvenidos. Consulte
[CONTRIBUTING.md](CONTRIBUTING.md) y [SECURITY.md](SECURITY.md) antes de participar.

## Licencia

Apache License 2.0 — consulte [LICENSE](LICENSE) y [NOTICE](NOTICE).
