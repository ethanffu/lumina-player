# Lumina Player

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | Русский | [Français](README.fr.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [한국어](README.ko.md) | [Português (Brasil)](README.pt-BR.md)

Быстрый нативный кроссплатформенный медиаплеер, созданный на **Rust**, **GPUI 0.3** и **libmpv**.

[![CI](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanffu/lumina-player/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Lumina Player представляет собой полноценный Linux MVP (Wayland + X11) с аппаратным декодированием,
современным интерфейсом в стиле IINA, интеграцией с рабочим столом через MPRIS2 и всеми четырьмя
форматами пакетов Linux, а его архитектура с самого начала разделена на слои для Windows, macOS и
HarmonyOS NEXT.

- **Название приложения / двоичный файл**: `Lumina Player` / `lumina-player`
- **App ID**: `io.github.ethanffu.LuminaPlayer`
- **Лицензия**: Apache-2.0 (динамическая компоновка с LGPL-2.1 `libmpv.so.2` для соблюдения требований лицензий)

## Основные возможности

- **GPU-видеоконвейер и аппаратное декодирование**: headless-рендеринг EGL + OpenGL FBO с
  асинхронным двухбуферным PBO-чтением, программным резервным путём и переключением в реальном
  времени между режимами `auto-safe`, VA-API, NVDEC, Vulkan Video и только программным.
- **Расширенные инструменты для субтитров**: автоматический поиск внешних субтитров, извлечение
  текста встроенных субтитров, определение кодовых страниц CJK, GPU-рендеринг ASS/SSA, двойные
  субтитры, изменение стиля на лету и повтор предложения, поиск по тексту субтитров, онлайн-поиск
  субтитров, переопределение кодировки, отложенная запись задержки для
  `.srt`/`.vtt`/`.ass`/`.ssa` с защитой кэша извлечённых данных и локальное наложение данмаку.
- **Аудиофильский звуковой движок**: изменение скорости с сохранением высоты тона, 10-полосный
  ISO-эквалайзер с пресетами, пользовательские пресеты эквалайзера, ReplayGain, воспроизведение без
  пауз, кроссфейд, сведение каналов, нормализация громкости, переключение устройств вывода,
  воспроизведение CUE-листов, синхронизированные тексты LRC (локальные и онлайн) и визуализатор
  звука в реальном времени.
- **Медиатека и рабочий процесс**: медиатека на базе SQLite с отслеживанием папок, сеткой постеров,
  тегами, статусом просмотра, избранным, глобальным поиском, сохранёнными плейлистами, историей,
  возобновлением воспроизведения, закладками и профилями воспроизведения.
- **Управление воспроизведением и видео**: миниатюры при наведении на полосу перемотки, главы и
  A-B повтор, интеллектуальный пропуск интро/аутро, обрезка/масштабирование/панорамирование/поворот/отражение
  видео, деинтерлейсинг, тональное отображение HDR, стеки шейдеров GLSL с пресетами, покадровое
  перемещение, скриншоты, экспорт клипов/GIF/WebP и контактные листы.
- **Интеграция с рабочим столом**: управление через MPRIS2, подавление простоя, IPC для одного
  экземпляра, диалоги xdg portal, системный трей, уведомления рабочего стола, режим «поверх всех
  окон» в X11, таймер сна и действия после воспроизведения.
- **Современный интерфейс**: тёмный HUD в стиле IINA, мини-плеер, палитра команд, панель настроек,
  локализация English / 简体中文, темы, акцентные цвета и жесты тачпада/мыши.

Полный справочник возможностей см. в [docs/FEATURES.md](docs/FEATURES.md).

## Документация

| Документ | Содержание |
| :--- | :--- |
| [Возможности](docs/FEATURES.md) | Подробное описание функций, аудиофильский движок, инструменты для изучения субтитров, профили, отслеживание медиатеки |
| [Клавиши и CLI](docs/KEYBINDINGS.md) | Полная таблица горячих клавиш, справочник CLI и переменные окружения |
| [Конфигурация](docs/CONFIGURATION.md) | Полный справочник по `config.toml` и каталоги данных |
| [Архитектура](docs/ARCHITECTURE.md) | Структура рабочего пространства, границы слоёв, видеоконвейер, интеграция с рабочим столом Linux, план развития |
| [Упаковка](docs/PACKAGING.md) | Четыре формата пакетов Linux, проверка артефактов, примечания о glibc/CI, соблюдение лицензий |
| [Тестирование](docs/TESTING.md) | Автоматические тесты и контрольный список ручной проверки Linux Wayland |

## Структура репозитория

```text
crates/
├── lumina-core/          # чистое ядро на Rust: состояние, плейлист, хранилище, метаданные, тексты, конфигурация, медиатека
├── lumina-backend-mpv/   # движок libmpv, рендерер EGL/PBO, программный резерв, миниатюры
├── lumina-platform/      # MPRIS2, подавление простоя, IPC, диалоги xdg portal, трей, отслеживание, EWMH
├── lumina-ui/            # GPUI 0.3 + gpui-component: представление плеера, HUD, модальные окна, настройки
└── lumina-app/           # двоичный файл `lumina-player`, CLI, метаданные упаковки
assets/                   # значок SVG, файл .desktop, метаинформация AppStream
packaging/                # Arch PKGBUILD, скрипт AppImage, оркестратор упаковки, вспомогательные средства Docker
docs/                     # подробная документация по функциям, клавишам, конфигурации, архитектуре, упаковке и тестированию
.github/workflows/        # проверка CI и матрица релизов для разных дистрибутивов
```

О границах слоёв, конвейере представления видео и многоплатформенном плане развития см. в
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Сборка и запуск (Linux)

Требования: Rust 1.95+ (проверено на 1.100), `cargo` и перечисленные ниже системные библиотеки.

Системные требования (названия пакетов Arch): `mpv` (для `libmpv.so.2`), `vulkan-icd-loader`, `wayland`,
`libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `expat`; инструменты сборки `rust` (1.95+, проверено
на 1.100), `cargo`, `pkg-config`/`clang` (по необходимости для зависимостей GPUI).

```bash
cargo build --release
./target/release/lumina-player [MEDIA...]       # или cargo run --release -- [MEDIA...]
```

Предварительные зависимости Linux для Arch / Debian / Fedora:

```bash
# Arch
sudo pacman -S --needed mpv vulkan-icd-loader wayland libxcb libxkbcommon fontconfig freetype2 expat
# Debian/Ubuntu 24.04+ (сборка; требуется libmpv2 / libmpv.so.2)
sudo apt-get install libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
  libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev
# Fedora (сборка)
sudo dnf install mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
  fontconfig-devel freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel
```

## Быстрый старт

```bash
# Открыть файлы или папки
lumina-player ~/Videos/movie.mkv
lumina-player --enqueue ~/Music/album/*.flac
lumina-player --hwdec vaapi video.webm
lumina-player --software-render video.mp4

# Открыть сетевой поток
lumina-player "https://example.com/stream.m3u8"
```

Основные элементы управления:

| Клавиша | Действие |
| :--- | :--- |
| `Space` | Воспроизведение / пауза |
| `Left` / `Right` | Перемотка назад на 5 с / вперёд на 5 с |
| `Up` / `Down` | Громкость +5% / -5% |
| `F` | Переключить полноэкранный режим |
| `V` / `Shift+V` | Переключить основные / дополнительные субтитры |
| `A` | Переключить аудиодорожку |
| `L` | Показать/скрыть боковую панель |
| `Ctrl+O` / `Ctrl+U` | Открыть файл / открыть URL |
| `Ctrl+,` | Открыть настройки |
| `Ctrl+F` | Глобальный поиск |
| `Ctrl+M` | Переключить мини-плеер |
| `Ctrl+I` | Инспектор информации о медиа |
| `Ctrl+Shift+P` | Палитра команд |
| `I` | Оверлей диагностики |

Все сочетания клавиш, флаги CLI и параметры настройки описаны в
[docs/KEYBINDINGS.md](docs/KEYBINDINGS.md).

```bash
# Форматирование, линтер и тесты
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## Участие в проекте

Контрибуции, сообщения об ошибках и предложения по функциям приветствуются. Перед участием
ознакомьтесь с [CONTRIBUTING.md](CONTRIBUTING.md) и [SECURITY.md](SECURITY.md).

## Лицензия

Apache License 2.0 — см. [LICENSE](LICENSE) и [NOTICE](NOTICE).
